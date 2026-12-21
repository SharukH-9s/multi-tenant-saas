//! Per-tenant concurrent SSE stream cap (Phase 7, ADR-010 H2).
//!
//! Acquired **before** the node-global `RAG_MAX_CONCURRENT_STREAMS` semaphore
//! so a single noisy tenant cannot exhaust all streaming slots on an API node.
//! Permits release automatically via RAII [`Drop`] — including on client
//! disconnect, timeout, or task panic — and empty tenant entries are evicted
//! immediately so memory stays `O(active_streaming_tenants)`.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use uuid::Uuid;

use crate::domain::quota::TenantPlan;

/// Tracks active SSE streams per tenant. Cheap to clone (`Arc`-backed).
#[derive(Clone)]
pub struct TenantStreamSlots {
    inner: Arc<Mutex<HashMap<Uuid, usize>>>,
    base_per_tenant: usize,
    global_cap: usize,
}

impl TenantStreamSlots {
    pub fn new(base_per_tenant: usize, global_cap: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            base_per_tenant: base_per_tenant.max(1),
            global_cap: global_cap.max(1),
        }
    }

    /// Maximum concurrent streams permitted for `plan` on this node.
    pub fn limit_for(&self, plan: TenantPlan) -> usize {
        plan.stream_limit(self.base_per_tenant, self.global_cap)
    }

    /// Attempts to claim one concurrent stream slot for `tenant_id`.
    /// Returns `None` if the tenant is already at its plan-scaled cap.
    pub fn try_acquire(&self, tenant_id: Uuid, plan: TenantPlan) -> Option<TenantStreamPermit> {
        let limit = self.limit_for(plan);
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let current = guard.get(&tenant_id).copied().unwrap_or(0);
        if current >= limit {
            return None;
        }
        guard.insert(tenant_id, current + 1);
        Some(TenantStreamPermit {
            inner: Arc::clone(&self.inner),
            tenant_id,
        })
    }

    /// Current active stream count for one tenant.
    pub fn active_for(&self, tenant_id: Uuid) -> usize {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(&tenant_id).copied().unwrap_or(0)
    }

    /// Total active streams across all tenants on this node.
    pub fn total_active(&self) -> usize {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.values().sum()
    }
}

/// RAII guard holding one per-tenant SSE stream slot.
pub struct TenantStreamPermit {
    inner: Arc<Mutex<HashMap<Uuid, usize>>>,
    tenant_id: Uuid,
}

impl Drop for TenantStreamPermit {
    fn drop(&mut self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = guard.get_mut(&self.tenant_id) {
            if *count <= 1 {
                guard.remove(&self.tenant_id);
            } else {
                *count -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_per_tenant_cap_without_starving_other_tenants() {
        let slots = TenantStreamSlots::new(2, 64);
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let p1 = slots.try_acquire(tenant_a, TenantPlan::Free);
        let p2 = slots.try_acquire(tenant_a, TenantPlan::Free);
        assert!(p1.is_some());
        assert!(p2.is_some());
        // Third concurrent stream for tenant A is denied.
        assert!(slots.try_acquire(tenant_a, TenantPlan::Free).is_none());

        // Tenant B is unaffected and can still acquire its own slots.
        let pb = slots.try_acquire(tenant_b, TenantPlan::Free);
        assert!(pb.is_some());
        assert_eq!(slots.active_for(tenant_a), 2);
        assert_eq!(slots.active_for(tenant_b), 1);
        assert_eq!(slots.total_active(), 3);

        // Dropping releases the slot and cleans up the map entry once count reaches 0.
        drop(p1);
        assert_eq!(slots.active_for(tenant_a), 1);
        assert!(slots.try_acquire(tenant_a, TenantPlan::Free).is_some());
        drop(p2);
        drop(pb);
        assert_eq!(slots.total_active(), 0);
        assert!(slots.inner.lock().unwrap().is_empty());
    }

    #[test]
    fn pro_and_enterprise_plans_get_scaled_caps() {
        let slots = TenantStreamSlots::new(2, 64);
        let tenant = Uuid::new_v4();

        assert_eq!(slots.limit_for(TenantPlan::Free), 2);
        assert_eq!(slots.limit_for(TenantPlan::Pro), 4);
        assert_eq!(slots.limit_for(TenantPlan::Enterprise), 8);

        let mut permits = Vec::new();
        for _ in 0..4 {
            permits.push(
                slots
                    .try_acquire(tenant, TenantPlan::Pro)
                    .expect("within pro cap"),
            );
        }
        assert!(slots.try_acquire(tenant, TenantPlan::Pro).is_none());
        drop(permits);
        assert_eq!(slots.active_for(tenant), 0);
    }
}
