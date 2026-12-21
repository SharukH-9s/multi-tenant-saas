//! Pure domain vocabulary and allowlisted metadata builders for `audit_logs`
//! (Phase 7, design §8.11, ADR-010 H4).
//!
//! Nothing here touches Axum or SQLx. Using closed enums for `AuditAction` and
//! `AuditResourceType` plus typed constructor functions on [`AuditMetadata`]
//! structurally prevents secrets, passwords, tokens, emails, raw filenames,
//! prompts, object keys, or chunk text from ever entering `audit_logs.metadata`.

use std::str::FromStr;

use common_errors::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// Closed vocabulary of auditable tenant events (plan H4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AuditAction {
    #[serde(rename = "tenant.created")]
    TenantCreated,
    #[serde(rename = "tenant.updated")]
    TenantUpdated,
    #[serde(rename = "member.invited")]
    MemberInvited,
    #[serde(rename = "member.joined")]
    MemberJoined,
    #[serde(rename = "member.role_changed")]
    MemberRoleChanged,
    #[serde(rename = "member.removed")]
    MemberRemoved,
    #[serde(rename = "document.uploaded")]
    DocumentUploaded,
    #[serde(rename = "document.deleted")]
    DocumentDeleted,
    #[serde(rename = "document.retried")]
    DocumentRetried,
    #[serde(rename = "quota.exceeded")]
    QuotaExceeded,
    #[serde(rename = "tenant.promoted")]
    TenantPromoted,
    #[serde(rename = "tenant.promotion_rolled_back")]
    TenantPromotionRolledBack,
}

impl AuditAction {
    pub const ALL: [AuditAction; 12] = [
        Self::TenantCreated,
        Self::TenantUpdated,
        Self::MemberInvited,
        Self::MemberJoined,
        Self::MemberRoleChanged,
        Self::MemberRemoved,
        Self::DocumentUploaded,
        Self::DocumentDeleted,
        Self::DocumentRetried,
        Self::QuotaExceeded,
        Self::TenantPromoted,
        Self::TenantPromotionRolledBack,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TenantCreated => "tenant.created",
            Self::TenantUpdated => "tenant.updated",
            Self::MemberInvited => "member.invited",
            Self::MemberJoined => "member.joined",
            Self::MemberRoleChanged => "member.role_changed",
            Self::MemberRemoved => "member.removed",
            Self::DocumentUploaded => "document.uploaded",
            Self::DocumentDeleted => "document.deleted",
            Self::DocumentRetried => "document.retried",
            Self::QuotaExceeded => "quota.exceeded",
            Self::TenantPromoted => "tenant.promoted",
            Self::TenantPromotionRolledBack => "tenant.promotion_rolled_back",
        }
    }
}

impl FromStr for AuditAction {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "tenant.created" => Ok(Self::TenantCreated),
            "tenant.updated" => Ok(Self::TenantUpdated),
            "member.invited" => Ok(Self::MemberInvited),
            "member.joined" => Ok(Self::MemberJoined),
            "member.role_changed" => Ok(Self::MemberRoleChanged),
            "member.removed" => Ok(Self::MemberRemoved),
            "document.uploaded" => Ok(Self::DocumentUploaded),
            "document.deleted" => Ok(Self::DocumentDeleted),
            "document.retried" => Ok(Self::DocumentRetried),
            "quota.exceeded" => Ok(Self::QuotaExceeded),
            "tenant.promoted" => Ok(Self::TenantPromoted),
            "tenant.promotion_rolled_back" => Ok(Self::TenantPromotionRolledBack),
            other => Err(AppError::Validation(format!(
                "unknown audit action filter '{other}'"
            ))),
        }
    }
}

/// Closed vocabulary of audited resource types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditResourceType {
    Tenant,
    Membership,
    Document,
    Quota,
}

impl AuditResourceType {
    pub const ALL: [AuditResourceType; 4] =
        [Self::Tenant, Self::Membership, Self::Document, Self::Quota];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tenant => "tenant",
            Self::Membership => "membership",
            Self::Document => "document",
            Self::Quota => "quota",
        }
    }
}

impl FromStr for AuditResourceType {
    type Err = AppError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "tenant" => Ok(Self::Tenant),
            "membership" => Ok(Self::Membership),
            "document" => Ok(Self::Document),
            "quota" => Ok(Self::Quota),
            other => Err(AppError::Validation(format!(
                "unknown audit resource_type filter '{other}'"
            ))),
        }
    }
}

/// Strictly allowlisted JSON object for `audit_logs.metadata`.
///
/// Only typed builders on this struct can construct an `AuditMetadata`,
/// guaranteeing that raw filenames, emails, passwords, tokens, object keys,
/// prompts, or chunk content never enter the audit log.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuditMetadata(Map<String, Value>);

impl AuditMetadata {
    pub fn empty() -> Self {
        Self(Map::new())
    }

    pub fn tenant_created(plan: &str) -> Self {
        let mut m = Map::new();
        m.insert("plan".into(), Value::String(plan.to_owned()));
        Self(m)
    }

    pub fn tenant_updated(
        changed_fields: &[&'static str],
        plan: Option<&str>,
        status: Option<&str>,
    ) -> Self {
        let mut m = Map::new();
        m.insert(
            "changed_fields".into(),
            Value::Array(
                changed_fields
                    .iter()
                    .map(|f| Value::String((*f).to_owned()))
                    .collect(),
            ),
        );
        if let Some(p) = plan {
            m.insert("plan".into(), Value::String(p.to_owned()));
        }
        if let Some(s) = status {
            m.insert("status".into(), Value::String(s.to_owned()));
        }
        Self(m)
    }

    pub fn member_invited(role: &str) -> Self {
        let mut m = Map::new();
        m.insert("role".into(), Value::String(role.to_owned()));
        Self(m)
    }

    pub fn member_joined() -> Self {
        Self::empty()
    }

    pub fn member_role_changed(
        old_role: &str,
        new_role: &str,
        old_status: &str,
        new_status: &str,
    ) -> Self {
        let mut m = Map::new();
        m.insert("old_role".into(), Value::String(old_role.to_owned()));
        m.insert("new_role".into(), Value::String(new_role.to_owned()));
        m.insert("old_status".into(), Value::String(old_status.to_owned()));
        m.insert("new_status".into(), Value::String(new_status.to_owned()));
        Self(m)
    }

    pub fn member_removed(self_removed: bool) -> Self {
        let mut m = Map::new();
        m.insert("self_removed".into(), Value::Bool(self_removed));
        Self(m)
    }

    pub fn document_uploaded(mime_type: &str, size_bytes: i64, deduplicated: bool) -> Self {
        let mut m = Map::new();
        m.insert("mime_type".into(), Value::String(mime_type.to_owned()));
        m.insert("size_bytes".into(), Value::from(size_bytes));
        m.insert("deduplicated".into(), Value::Bool(deduplicated));
        Self(m)
    }

    pub fn document_deleted(mime_type: &str, size_bytes: i64) -> Self {
        let mut m = Map::new();
        m.insert("mime_type".into(), Value::String(mime_type.to_owned()));
        m.insert("size_bytes".into(), Value::from(size_bytes));
        Self(m)
    }

    pub fn document_retried() -> Self {
        Self::empty()
    }

    pub fn quota_exceeded(quota: &str, plan: &str) -> Self {
        let mut m = Map::new();
        m.insert("quota".into(), Value::String(quota.to_owned()));
        m.insert("plan".into(), Value::String(plan.to_owned()));
        Self(m)
    }

    pub fn tenant_promoted(schema_name: &str, chunk_count: i64) -> Self {
        let mut m = Map::new();
        m.insert("schema_name".into(), Value::String(schema_name.to_owned()));
        m.insert("chunk_count".into(), Value::from(chunk_count));
        Self(m)
    }

    pub fn tenant_promotion_rolled_back(
        schema_name: Option<&str>,
        restored_rows: u64,
        pruned_rows: u64,
    ) -> Self {
        let mut m = Map::new();
        if let Some(s) = schema_name {
            m.insert("schema_name".into(), Value::String(s.to_owned()));
        }
        m.insert("restored_rows".into(), Value::from(restored_rows));
        m.insert("pruned_rows".into(), Value::from(pruned_rows));
        Self(m)
    }

    pub fn into_value(self) -> Value {
        Value::Object(self.0)
    }

    pub fn as_value(&self) -> Value {
        Value::Object(self.0.clone())
    }
}

/// Optional HTTP request provenance attached to an audit event.
#[derive(Debug, Clone, Default)]
pub struct AuditRequestMeta {
    pub request_id: Option<String>,
    pub source_ip: Option<String>,
}

impl AuditRequestMeta {
    pub fn sanitize(request_id: Option<String>, source_ip: Option<String>) -> Self {
        let request_id = request_id
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && s.len() <= 128);
        let source_ip = source_ip
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && s != "unknown" && s.len() <= 64);
        Self {
            request_id,
            source_ip,
        }
    }
}

/// A validated audit entry ready to be appended to `audit_logs`.
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub tenant_id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub action: AuditAction,
    pub resource_type: AuditResourceType,
    pub resource_id: Option<String>,
    pub request_id: Option<String>,
    pub source_ip: Option<String>,
    pub metadata: AuditMetadata,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_audit_actions_roundtrip_str_and_serde() {
        for action in AuditAction::ALL {
            let s = action.as_str();
            assert_eq!(AuditAction::from_str(s).unwrap(), action);
            let json = serde_json::to_string(&action).unwrap();
            assert_eq!(json, format!("\"{s}\""));
        }
        assert!(AuditAction::from_str("arbitrary.injected").is_err());
    }

    #[test]
    fn all_resource_types_roundtrip() {
        for rt in AuditResourceType::ALL {
            assert_eq!(AuditResourceType::from_str(rt.as_str()).unwrap(), rt);
        }
        assert!(AuditResourceType::from_str("passwords").is_err());
    }

    #[test]
    fn document_uploaded_metadata_contains_no_filename_or_object_key() {
        let val = AuditMetadata::document_uploaded("application/pdf", 2048, false).into_value();
        let obj = val.as_object().unwrap();
        assert_eq!(obj["mime_type"], "application/pdf");
        assert_eq!(obj["size_bytes"], 2048);
        assert_eq!(obj["deduplicated"], false);
        assert!(!obj.contains_key("filename"));
        assert!(!obj.contains_key("original_filename"));
        assert!(!obj.contains_key("object_key"));
    }

    #[test]
    fn sanitize_strips_unknown_ip_and_overlong_values() {
        let meta = AuditRequestMeta::sanitize(Some("req-1".into()), Some("unknown".into()));
        assert_eq!(meta.request_id.as_deref(), Some("req-1"));
        assert_eq!(meta.source_ip, None);

        let over = AuditRequestMeta::sanitize(Some("a".repeat(200)), Some("b".repeat(100)));
        assert_eq!(over.request_id, None);
        assert_eq!(over.source_ip, None);
    }
}
