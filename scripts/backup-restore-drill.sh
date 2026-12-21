#!/usr/bin/env bash
# Automated PostgreSQL Backup & Restore Drill (Phase 7, design §20.6, ADR-010 H9).
#
# Runs against either a local PostgreSQL host (set PGHOST/PGPORT/PGPASSWORD,
# e.g. in GitHub Actions CI) or the Docker Compose container `infra-postgres-1`.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
ROLES_SQL="${REPO_ROOT}/infra/postgres/init/00_roles.sql"
MIGRATIONS_DIR="${REPO_ROOT}/apps/tenant-saas/migrations"

SRC_DB="tenant_saas_drill_src"
DST_DB="tenant_saas_drill_dst"
DUMP_FILE="/tmp/tenant_saas_drill.dump"

PGHOST="${PGHOST:-localhost}"
PGPORT="${PGPORT:-5432}"
export PGPASSWORD="${PGPASSWORD:-postgres_password}"

cleanup() {
  echo "[6/6] Cleaning up temporary drill databases and dump file..."
  PGPASSWORD="${PGPASSWORD}" psql -h "$PGHOST" -p "$PGPORT" -U postgres -d postgres \
    -c "DROP DATABASE IF EXISTS ${SRC_DB} WITH (FORCE); DROP DATABASE IF EXISTS ${DST_DB} WITH (FORCE);" >/dev/null 2>&1 || true
  rm -f "$DUMP_FILE"
}
trap cleanup EXIT

echo "=== Phase 7 PostgreSQL Backup & Restore Drill (Linux/CI) ==="
psql -h "$PGHOST" -p "$PGPORT" -U postgres -d postgres -v ON_ERROR_STOP=1 \
  -c "DROP DATABASE IF EXISTS ${SRC_DB} WITH (FORCE); DROP DATABASE IF EXISTS ${DST_DB} WITH (FORCE);"

echo "[1/6] Bootstrapping ${SRC_DB} and applying migrations..."
psql -h "$PGHOST" -p "$PGPORT" -U postgres -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE ${SRC_DB};"
psql -h "$PGHOST" -p "$PGPORT" -U postgres -d "${SRC_DB}" -v ON_ERROR_STOP=1 -f "$ROLES_SQL" >/dev/null

for m in "${MIGRATIONS_DIR}"/*.sql; do
  PGPASSWORD="owner_password" psql -h "$PGHOST" -p "$PGPORT" -U db_owner -d "${SRC_DB}" -v ON_ERROR_STOP=1 -f "$m" >/dev/null
done

echo "[2/6] Seeding shared Tenant A and dedicated-schema Tenant B..."
PGPASSWORD="owner_password" psql -h "$PGHOST" -p "$PGPORT" -U db_owner -d "${SRC_DB}" -v ON_ERROR_STOP=1 <<'SQL' >/dev/null
DO $$
DECLARE
    t_a uuid := '11111111-1111-4111-8111-111111111111';
    t_b uuid := '22222222-2222-4222-8222-222222222222';
    u_a uuid := 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
    u_b uuid := 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
    d_a uuid := '33333333-3333-4333-8333-333333333333';
    d_b uuid := '44444444-4444-4444-8444-444444444444';
    v_a vector(1536);
    v_b vector(1536);
BEGIN
    SELECT ('[' || array_to_string(array_fill('0.02'::text, ARRAY[1536]), ',') || ']')::vector INTO v_a;
    SELECT ('[' || array_to_string(array_fill('0.03'::text, ARRAY[1536]), ',') || ']')::vector INTO v_b;

    INSERT INTO public.users (id, email, password_hash) VALUES
        (u_a, 'alice-drill@example.com', '$argon2id$dummy$a'),
        (u_b, 'bob-drill@example.com',   '$argon2id$dummy$b');

    PERFORM set_config('app.current_tenant_id', t_a::text, true);
    PERFORM set_config('app.current_user_id', u_a::text, true);
    INSERT INTO public.tenants (id, name, slug, plan) VALUES (t_a, 'Drill Shared Tenant', 'drill-shared', 'free');
    INSERT INTO public.memberships (tenant_id, user_id, role, status) VALUES (t_a, u_a, 'owner', 'active');
    INSERT INTO public.documents (id, tenant_id, uploaded_by, title, original_filename, content_hash, object_key, mime_type, size_bytes, status, chunk_count)
    VALUES (d_a, t_a, u_a, 'Shared DR Guide', 'shared.txt', repeat('a', 64), 'tenants/a/doc.txt', 'text/plain', 256, 'ready', 2);
    INSERT INTO public.document_chunks (tenant_id, document_id, chunk_index, content, token_count, embedding, embedding_model, embedding_version) VALUES
        (t_a, d_a, 0, 'Aurora disaster recovery policy for shared tenant alpha.', 12, v_a, 'text-embedding-3-small', 'v1'),
        (t_a, d_a, 1, 'Point-in-time recovery target for shared tier is fifteen minutes.', 14, v_a, 'text-embedding-3-small', 'v1');
    INSERT INTO public.usage_records (tenant_id, actor_user_id, request_id, operation, provider, model, prompt_version, outcome, input_tokens, output_tokens, embedding_tokens, estimated_cost_usd, duration_ms)
    VALUES (t_a, u_a, 'drill-req-a', 'rag_ask', 'fake', 'gpt-4o-mini', 'v1', 'succeeded', 100, 40, 12, 0.00010000, 42);
    INSERT INTO public.audit_logs (tenant_id, actor_user_id, action, resource_type, resource_id, metadata)
    VALUES (t_a, u_a, 'tenant.created', 'tenant', t_a::text, '{"plan":"free"}'::jsonb);

    PERFORM set_config('app.current_tenant_id', t_b::text, true);
    PERFORM set_config('app.current_user_id', u_b::text, true);
    INSERT INTO public.tenants (id, name, slug, plan) VALUES (t_b, 'Drill Dedicated Tenant', 'drill-dedicated', 'enterprise');
    INSERT INTO public.memberships (tenant_id, user_id, role, status) VALUES (t_b, u_b, 'owner', 'active');
    PERFORM public.provision_dedicated_schema(t_b, 'tenant_drill_b');
    UPDATE public.tenants SET promotion_fenced = false WHERE id = t_b;
    INSERT INTO public.documents (id, tenant_id, uploaded_by, title, original_filename, content_hash, object_key, mime_type, size_bytes, status, chunk_count)
    VALUES (d_b, t_b, u_b, 'Dedicated DR Guide', 'dedicated.txt', repeat('b', 64), 'tenants/b/doc.txt', 'text/plain', 512, 'ready', 2);
    INSERT INTO tenant_drill_b.document_chunks (tenant_id, document_id, chunk_index, content, token_count, embedding, embedding_model, embedding_version) VALUES
        (t_b, d_b, 0, 'Orion dedicated schema recovery runbook for enterprise tenant beta.', 14, v_b, 'text-embedding-3-small', 'v1'),
        (t_b, d_b, 1, 'Dedicated HNSW index survives pg_dump and pg_restore intact.', 12, v_b, 'text-embedding-3-small', 'v1');
    INSERT INTO public.usage_records (tenant_id, actor_user_id, request_id, operation, provider, model, prompt_version, outcome, input_tokens, output_tokens, embedding_tokens, estimated_cost_usd, duration_ms)
    VALUES (t_b, u_b, 'drill-req-b', 'rag_stream', 'fake', 'gpt-4o-mini', 'v1', 'succeeded', 250, 90, 20, 0.00050000, 88);
    INSERT INTO public.audit_logs (tenant_id, actor_user_id, action, resource_type, resource_id, metadata)
    VALUES (t_b, u_b, 'tenant.promoted', 'tenant', t_b::text, '{"schema_name":"tenant_drill_b","chunk_count":2}'::jsonb);
END $$;
CREATE INDEX tenant_drill_b_hnsw_idx ON tenant_drill_b.document_chunks USING hnsw (embedding vector_cosine_ops) WITH (m = 24, ef_construction = 128);
SQL

echo "[3/6] Running pg_dump --format=custom..."
pg_dump -h "$PGHOST" -p "$PGPORT" -U postgres -d "${SRC_DB}" --format=custom --file="${DUMP_FILE}"

echo "[4/6] Creating clean target ${DST_DB} and running pg_restore --exit-on-error..."
psql -h "$PGHOST" -p "$PGPORT" -U postgres -d postgres -v ON_ERROR_STOP=1 -c "CREATE DATABASE ${DST_DB};"
psql -h "$PGHOST" -p "$PGPORT" -U postgres -d "${DST_DB}" -v ON_ERROR_STOP=1 -f "$ROLES_SQL" >/dev/null
pg_restore -h "$PGHOST" -p "$PGPORT" -U postgres -d "${DST_DB}" --exit-on-error "${DUMP_FILE}"

echo "[5/6] Running post-restore verification checklist..."
counts=$(PGPASSWORD="owner_password" psql -h "$PGHOST" -p "$PGPORT" -U db_owner -d "${DST_DB}" -Atc "
  SELECT (SELECT count(*) FROM public.users) || '|' ||
         (SELECT count(*) FROM public.documents) || '|' ||
         (SELECT count(*) FROM public.document_chunks) || '|' ||
         (SELECT count(*) FROM tenant_drill_b.document_chunks) || '|' ||
         (SELECT count(*) FROM public.usage_records) || '|' ||
         (SELECT count(*) FROM public.audit_logs);")
[ "$counts" = "2|2|2|2|2|2" ] || { echo "Row-count parity mismatch: $counts"; exit 1; }

no_guc=$(PGPASSWORD="runtime_password" psql -h "$PGHOST" -p "$PGPORT" -U app_runtime -d "${DST_DB}" -Atc "
  SELECT (SELECT count(*) FROM public.documents) +
         (SELECT count(*) FROM public.document_chunks) +
         (SELECT count(*) FROM tenant_drill_b.document_chunks) +
         (SELECT count(*) FROM public.usage_records) +
         (SELECT count(*) FROM public.audit_logs);")
[ "$no_guc" = "0" ] || { echo "RLS no-GUC failed: $no_guc"; exit 1; }

for stmt in \
  "UPDATE public.audit_logs SET action = 'tampered';" \
  "DELETE FROM public.audit_logs;" \
  "UPDATE public.usage_records SET input_tokens = 0;" \
  "DELETE FROM public.usage_records;" \
  "SELECT password_hash FROM public.users;"; do
  out=$(PGPASSWORD="runtime_password" psql -h "$PGHOST" -p "$PGPORT" -U app_runtime -d "${DST_DB}" -c "$stmt" 2>&1 || true)
  echo "$out" | grep -q "permission denied" || { echo "Expected permission denied for: $stmt -> $out"; exit 1; }
done

idx_count=$(PGPASSWORD="owner_password" psql -h "$PGHOST" -p "$PGPORT" -U db_owner -d "${DST_DB}" -Atc "
  SELECT count(*)
    FROM pg_index ix
    JOIN pg_class i ON i.oid = ix.indexrelid
    JOIN pg_class t ON t.oid = ix.indrelid
    JOIN pg_namespace n ON n.oid = t.relnamespace
   WHERE ix.indisvalid = true
     AND t.relname = 'document_chunks'
     AND n.nspname IN ('public', 'tenant_drill_b')
     AND i.relname IN ('document_chunks_embedding_hnsw_idx', 'document_chunks_tsv_idx', 'tenant_drill_b_hnsw_idx');")
[ "$idx_count" = "4" ] || { echo "Expected 4 valid HNSW/GIN indexes, got $idx_count"; exit 1; }

hits_b=$(PGPASSWORD="runtime_password" psql -h "$PGHOST" -p "$PGPORT" -U app_runtime -d "${DST_DB}" -Atq <<'SQL' | tail -n 1
BEGIN;
SELECT set_config('app.current_tenant_id', '22222222-2222-4222-8222-222222222222', true);
WITH qv AS (SELECT ('[' || array_to_string(array_fill('0.03'::text, ARRAY[1536]), ',') || ']')::vector AS v)
SELECT count(*)
  FROM tenant_drill_b.document_chunks c, qv
 WHERE c.tsv_content @@ websearch_to_tsquery('english', 'Orion dedicated schema')
   AND (c.embedding <=> qv.v) < 0.1;
COMMIT;
SQL
)
[ "$hits_b" = "1" ] || { echo "Dedicated schema hybrid search failed after restore: $hits_b"; exit 1; }

echo "=== DRILL PASSED ==="
