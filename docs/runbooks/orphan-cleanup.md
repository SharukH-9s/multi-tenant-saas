# Runbook: Orphan Object Cleanup

**Service**: `tenant-saas-api`  
**Component**: Storage reconciler (`services::storage_reconciler`)  
**Severity**: P2 (cost/hygiene) → escalate to P1 if `still_failing` count is growing

---

## Symptoms

| Symptom | Likely Cause |
|---|---|
| S3 storage costs grow faster than document counts | Orphan objects accumulating — reconciler not running or failing |
| `storage_orphans` table row count trending up over days | Pass 1 retries failing repeatedly (check `attempts` column) |
| Documents visible in DB with `status = 'deleting'` for > 5 minutes | Pass 2 stuck-deletion cleanup not running |
| Reconciler exits non-zero or logs `StorageError` on most items | S3 credentials/endpoint misconfigured, or bucket permissions changed |

---

## Diagnostic Queries

Run these as `db_owner` (or via `DATABASE_MIGRATION_URL`):

```sql
-- How many orphans are due for retry (excluding dead-lettered)?
SELECT count(*), reason, max(attempts)
FROM storage_orphans
WHERE next_attempt_at <= now()
  AND dead_lettered_at IS NULL
GROUP BY reason
ORDER BY count DESC;

-- All active orphans (including those not yet due) and dead-lettered rows
SELECT object_key, reason, attempts, created_at, next_attempt_at, claimed_until, dead_lettered_at
FROM storage_orphans
ORDER BY next_attempt_at;

-- Documents stuck in 'deleting' for more than 1 minute
SELECT id, tenant_id, deleted_at, now() - deleted_at AS stuck_for
FROM documents
WHERE status = 'deleting'
  AND deleted_at < now() - INTERVAL '1 minute'
ORDER BY deleted_at;

-- Reconciler health summary (run after a reconcile pass)
-- Check application logs for the ReconcileReport JSON output.
```

---

## Running the Reconciler

`tenant-saas-worker` automatically runs shallow reconciliation (**Pass 1 + Pass 2**)
every 10 minutes using only the least-privilege `app_runtime` role (`DATABASE_URL`).
No `db_owner` credentials are ever present inside long-running API or worker processes.

For one-shot CLI invocations:

```sh
# Shallow pass only (Pass 1 retry + Pass 2 stuck-deleting via app_runtime DATABASE_URL)
./tenant-saas-api reconcile-orphans

# Full sweep including Pass 3 bucket diff (requires DATABASE_MIGRATION_URL / db_owner)
./tenant-saas-api reconcile-orphans --deep
```

`reconcile-orphans` uses `DATABASE_URL` (`app_runtime`) and `OBJECT_STORAGE_*`. Passing
`--deep` additionally requires `DATABASE_MIGRATION_URL` (`db_owner`, opened as a short-lived
`max_connections = 2` pool only for Pass 3 and closed immediately before exit).

### Typical Log Output

A successful run logs a structured `Reconcile report` event containing all `ReconcileReport` counters:

```json
{
  "retried": 3,
  "deleted": 2,
  "still_failing": 1,
  "dead_lettered": 0,
  "finalized": 1,
  "swept": 420,
  "deep_deleted": 2
}
```

| Field | Meaning |
|---|---|
| `retried` | Orphan keys from Pass 1 claimed with `SKIP LOCKED` and attempted |
| `deleted` | Pass 1 keys removed from S3 (or cleared because `is_object_key_live` confirmed commit) |
| `still_failing` | Pass 1 keys whose delete failed again (deferred with backoff or dead-lettered) |
| `dead_lettered` | Pass 1 rows moved to `dead_lettered_at` after reaching `10` failed attempts |
| `finalized` | Documents stuck in `deleting` finalized to `deleted` via Pass 2 `SECURITY DEFINER` helpers |
| `swept` | Total objects streamed under `tenants/` during Pass 3 (`--deep` only) |
| `deep_deleted` | Aged objects absent from `documents_object_key_uniq` deleted during Pass 3 (`--deep` only) |

Exit code is `0` on success (even if `still_failing > 0`). Non-zero exit means the reconciler itself crashed.

---

## Scheduling

### Cron (Linux/macOS)

```sh
# /etc/cron.d/tenant-saas-reconcile
# Run Pass 3 deep sweep nightly at 02:00, append to rotating log
0 2 * * * deploy /opt/tenant-saas/tenant-saas-api reconcile-orphans --deep \
  >> /var/log/tenant-saas/reconcile.log 2>&1
```

### Kubernetes CronJob

```yaml
apiVersion: batch/v1
kind: CronJob
metadata:
  name: tenant-saas-reconcile-orphans
  namespace: tenant-saas
spec:
  schedule: "0 2 * * *"
  concurrencyPolicy: Forbid          # never run two deep passes at once
  successfulJobsHistoryLimit: 3
  failedJobsHistoryLimit: 5
  jobTemplate:
    spec:
      template:
        spec:
          restartPolicy: OnFailure
          containers:
            - name: reconciler
              image: tenant-saas-api:latest
              command: ["/app/tenant-saas-api", "reconcile-orphans", "--deep"]
              envFrom:
                - secretRef:
                    name: tenant-saas-migration-secrets # DATABASE_URL, DATABASE_MIGRATION_URL, OBJECT_STORAGE_*
```

---

## S3 Lifecycle Rule (Recommended)

Apply this to the `tenant-documents` bucket to abort incomplete multipart uploads
after 24 hours. This protects against `begin_write()` calls that never reached
`finish()` or `abort()` (e.g., API server crash mid-upload).

```json
{
  "Rules": [
    {
      "ID": "abort-incomplete-multipart",
      "Status": "Enabled",
      "Filter": { "Prefix": "" },
      "AbortIncompleteMultipartUpload": {
        "DaysAfterInitiation": 1
      }
    }
  ]
}
```

Apply via AWS CLI:

```sh
aws s3api put-bucket-lifecycle-configuration \
  --bucket tenant-documents \
  --lifecycle-configuration file://lifecycle.json
```

Or via MinIO client (`mcli`):

```sh
mcli ilm import local/tenant-documents < lifecycle.json
```

> **Note**: `STORAGE_ORPHAN_RETENTION_SECS` (default 86400 s = 24 h) must exceed
> your maximum expected upload duration. Lowering it below the lifecycle window
> risks deleting objects that belong to in-flight uploads.

---

## Escalation

Escalate to on-call engineering when any of the following are true:

- `still_failing` is non-zero **and** growing across consecutive nightly runs
- More than 1 000 rows in `storage_orphans` with `attempts >= 5`
- The reconciler itself exits non-zero (crashed, not just soft-failing items)
- Documents stuck in `deleting` for > 30 minutes (potential data integrity issue)
- S3 costs spike > 20% week-over-week without matching document count growth

Provide the on-call engineer with:
1. The `ReconcileReport` JSON from the failing run(s)
2. Output of the diagnostic queries above
3. Recent `tenant-saas-api` logs filtered by `storage_reconciler`

