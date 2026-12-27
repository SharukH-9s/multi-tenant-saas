//! Pure tenant plan & quota evaluation rules (Phase 7, ADR-010 H1–H3).
//!
//! Nothing here touches Axum or SQLx — every rule is deterministic and unit-tested
//! without a database.

use chrono::{DateTime, Datelike, Utc};
use common_config::QuotaConfig;
use common_errors::AppError;
use serde::{Deserialize, Serialize};

/// Commercial tier stored on `tenants.plan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TenantPlan {
    #[default]
    Free,
    Pro,
    Enterprise,
}

impl TenantPlan {
    /// Parses a value read from `tenants.plan`. Unknown legacy values degrade
    /// conservatively to `Free` so unexpected DB strings never grant elevated limits.
    pub fn from_db(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pro" => Self::Pro,
            "enterprise" => Self::Enterprise,
            _ => Self::Free,
        }
    }

    /// Strict parser for operator/API input. Rejects unknown plan names with `400`.
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "free" => Ok(Self::Free),
            "pro" => Ok(Self::Pro),
            "enterprise" => Ok(Self::Enterprise),
            other => Err(AppError::Validation(format!(
                "invalid tenant plan '{other}'; expected one of: free, pro, enterprise"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Pro => "pro",
            Self::Enterprise => "enterprise",
        }
    }

    /// Rate-limit RPM multiplier for this plan.
    pub fn rate_limit_multiplier(self, pro_mult: u32, enterprise_mult: u32) -> u32 {
        match self {
            Self::Free => 1,
            Self::Pro => pro_mult.max(1),
            Self::Enterprise => enterprise_mult.max(1),
        }
    }

    /// Per-tenant concurrent SSE stream multiplier (`1×`, `2×`, `4×`), clamped to
    /// the node-global concurrent stream cap.
    pub fn stream_limit(self, base_per_tenant: usize, global_cap: usize) -> usize {
        let mult = match self {
            Self::Free => 1usize,
            Self::Pro => 2usize,
            Self::Enterprise => 4usize,
        };
        let scaled = base_per_tenant.max(1).saturating_mul(mult);
        scaled.min(global_cap.max(1))
    }

    /// Resolves the hard storage and monthly AI quota ceilings for this plan.
    pub fn limits(self, cfg: &QuotaConfig) -> PlanLimits {
        match self {
            Self::Free => PlanLimits {
                max_documents: cfg.free_max_documents,
                max_storage_bytes: cfg.free_max_storage_bytes,
                max_monthly_tokens: cfg.free_max_monthly_tokens,
                max_monthly_usd: cfg.free_max_monthly_usd,
            },
            Self::Pro => PlanLimits {
                max_documents: cfg.pro_max_documents,
                max_storage_bytes: cfg.pro_max_storage_bytes,
                max_monthly_tokens: cfg.pro_max_monthly_tokens,
                max_monthly_usd: cfg.pro_max_monthly_usd,
            },
            Self::Enterprise => PlanLimits {
                max_documents: cfg.enterprise_max_documents,
                max_storage_bytes: cfg.enterprise_max_storage_bytes,
                max_monthly_tokens: cfg.enterprise_max_monthly_tokens,
                max_monthly_usd: cfg.enterprise_max_monthly_usd,
            },
        }
    }
}

/// Hard resource ceilings for a single tenant plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanLimits {
    pub max_documents: u64,
    pub max_storage_bytes: u64,
    pub max_monthly_tokens: u64,
    /// Optional monthly USD spend cap (`0.0` disables USD gating).
    pub max_monthly_usd: f64,
}

/// Current live document usage for a tenant (`deleted_at IS NULL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageUsage {
    pub document_count: u64,
    pub total_bytes: u64,
}

/// Current UTC calendar-month AI usage from `usage_records`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MonthlyAiUsage {
    pub total_tokens: u64,
    pub total_cost_usd: f64,
}

/// Which quota resource caused a rejection (low-cardinality metric / audit value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaKind {
    Documents,
    StorageBytes,
    MonthlyTokens,
    MonthlyUsd,
}

impl QuotaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Documents => "documents",
            Self::StorageBytes => "storage_bytes",
            Self::MonthlyTokens => "monthly_tokens",
            Self::MonthlyUsd => "monthly_usd",
        }
    }
}

/// Outcome of a pure quota check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuotaDecision {
    Allowed,
    Denied { kind: QuotaKind, message: String },
}

impl QuotaDecision {
    pub fn into_result(self) -> Result<(), AppError> {
        match self {
            Self::Allowed => Ok(()),
            Self::Denied { message, .. } => Err(AppError::QuotaExceeded(message)),
        }
    }
}

/// Evaluates whether adding one new document of `incoming_bytes` fits within
/// `limits` for a tenant currently holding `usage`.
pub fn check_storage_quota(
    plan: TenantPlan,
    limits: &PlanLimits,
    usage: StorageUsage,
    incoming_bytes: u64,
) -> QuotaDecision {
    if usage.document_count.saturating_add(1) > limits.max_documents {
        return QuotaDecision::Denied {
            kind: QuotaKind::Documents,
            message: format!(
                "Document count quota exceeded for the '{}' plan (limit: {} documents).",
                plan.as_str(),
                limits.max_documents
            ),
        };
    }

    if usage.total_bytes.saturating_add(incoming_bytes) > limits.max_storage_bytes {
        return QuotaDecision::Denied {
            kind: QuotaKind::StorageBytes,
            message: format!(
                "Storage byte quota exceeded for the '{}' plan (limit: {} bytes).",
                plan.as_str(),
                limits.max_storage_bytes
            ),
        };
    }

    QuotaDecision::Allowed
}

/// Returns the start (`00:00:00Z` on the 1st) of the UTC calendar month
/// containing `now`, used to bound monthly AI token and USD quotas.
pub fn utc_month_start(now: DateTime<Utc>) -> DateTime<Utc> {
    now.date_naive()
        .with_day(1)
        .expect("day 1 is valid for every month")
        .and_hms_opt(0, 0, 0)
        .expect("midnight is valid")
        .and_utc()
}

/// Evaluates whether a tenant is still within its current UTC calendar-month AI
/// token and optional USD spend caps before invoking an LLM.
pub fn check_monthly_ai_quota(
    plan: TenantPlan,
    limits: &PlanLimits,
    usage: MonthlyAiUsage,
) -> QuotaDecision {
    if usage.total_tokens >= limits.max_monthly_tokens {
        return QuotaDecision::Denied {
            kind: QuotaKind::MonthlyTokens,
            message: format!(
                "Monthly AI token quota exceeded for the '{}' plan (limit: {} tokens).",
                plan.as_str(),
                limits.max_monthly_tokens
            ),
        };
    }

    if limits.max_monthly_usd > 0.0 && usage.total_cost_usd >= limits.max_monthly_usd {
        return QuotaDecision::Denied {
            kind: QuotaKind::MonthlyUsd,
            message: format!(
                "Monthly AI spend quota exceeded for the '{}' plan (limit: ${:.2} USD).",
                plan.as_str(),
                limits.max_monthly_usd
            ),
        };
    }

    QuotaDecision::Allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_from_db_parses_known_and_defaults_unknown_to_free() {
        assert_eq!(TenantPlan::from_db("free"), TenantPlan::Free);
        assert_eq!(TenantPlan::from_db("PRO"), TenantPlan::Pro);
        assert_eq!(TenantPlan::from_db(" enterprise "), TenantPlan::Enterprise);
        assert_eq!(TenantPlan::from_db("legacy-custom"), TenantPlan::Free);
    }

    #[test]
    fn stream_limit_scales_by_plan_and_clamps_to_global_cap() {
        assert_eq!(TenantPlan::Free.stream_limit(4, 64), 4);
        assert_eq!(TenantPlan::Pro.stream_limit(4, 64), 8);
        assert_eq!(TenantPlan::Enterprise.stream_limit(4, 64), 16);
        assert_eq!(TenantPlan::Enterprise.stream_limit(4, 10), 10);
        assert_eq!(TenantPlan::Free.stream_limit(4, 1), 1);
    }

    #[test]
    fn storage_quota_enforces_exact_document_and_byte_boundaries() {
        let limits = PlanLimits {
            max_documents: 2,
            max_storage_bytes: 1000,
            max_monthly_tokens: 10_000,
            max_monthly_usd: 0.0,
        };

        // 1 + 1 = 2 <= 2 and 500 + 500 = 1000 <= 1000 -> Allowed
        assert_eq!(
            check_storage_quota(
                TenantPlan::Free,
                &limits,
                StorageUsage {
                    document_count: 1,
                    total_bytes: 500,
                },
                500,
            ),
            QuotaDecision::Allowed
        );

        // 2 + 1 = 3 > 2 -> Denied (documents)
        assert!(matches!(
            check_storage_quota(
                TenantPlan::Free,
                &limits,
                StorageUsage {
                    document_count: 2,
                    total_bytes: 500,
                },
                10,
            ),
            QuotaDecision::Denied {
                kind: QuotaKind::Documents,
                ..
            }
        ));

        // 1 + 1 = 2 <= 2, but 500 + 501 = 1001 > 1000 -> Denied (storage_bytes)
        assert!(matches!(
            check_storage_quota(
                TenantPlan::Free,
                &limits,
                StorageUsage {
                    document_count: 1,
                    total_bytes: 500,
                },
                501,
            ),
            QuotaDecision::Denied {
                kind: QuotaKind::StorageBytes,
                ..
            }
        ));
    }

    #[test]
    fn monthly_ai_quota_enforces_tokens_and_optional_usd_cap() {
        let limits = PlanLimits {
            max_documents: 50,
            max_storage_bytes: 100_000,
            max_monthly_tokens: 1_000,
            max_monthly_usd: 5.0,
        };

        assert_eq!(
            check_monthly_ai_quota(
                TenantPlan::Free,
                &limits,
                MonthlyAiUsage {
                    total_tokens: 999,
                    total_cost_usd: 4.99,
                },
            ),
            QuotaDecision::Allowed
        );

        assert!(matches!(
            check_monthly_ai_quota(
                TenantPlan::Free,
                &limits,
                MonthlyAiUsage {
                    total_tokens: 1_000,
                    total_cost_usd: 0.10,
                },
            ),
            QuotaDecision::Denied {
                kind: QuotaKind::MonthlyTokens,
                ..
            }
        ));

        assert!(matches!(
            check_monthly_ai_quota(
                TenantPlan::Free,
                &limits,
                MonthlyAiUsage {
                    total_tokens: 100,
                    total_cost_usd: 5.0,
                },
            ),
            QuotaDecision::Denied {
                kind: QuotaKind::MonthlyUsd,
                ..
            }
        ));

        // USD cap 0.0 disables USD enforcement.
        let no_usd_cap = PlanLimits {
            max_monthly_usd: 0.0,
            ..limits
        };
        assert_eq!(
            check_monthly_ai_quota(
                TenantPlan::Free,
                &no_usd_cap,
                MonthlyAiUsage {
                    total_tokens: 100,
                    total_cost_usd: 999.0,
                },
            ),
            QuotaDecision::Allowed
        );
    }

    #[test]
    fn plan_limits_map_from_quota_config() {
        let cfg = QuotaConfig::default();
        assert_eq!(TenantPlan::Free.limits(&cfg).max_documents, 50);
        assert_eq!(TenantPlan::Pro.limits(&cfg).max_documents, 2_000);
        assert_eq!(TenantPlan::Enterprise.limits(&cfg).max_documents, 50_000);
    }

    #[test]
    fn utc_month_start_truncates_to_first_day_midnight() {
        let ts = DateTime::parse_from_rfc3339("2026-12-15T17:54:21Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            utc_month_start(ts).to_rfc3339(),
            "2026-12-01T00:00:00+00:00"
        );
    }
}
