# Automated PostgreSQL Backup & Restore Drill (Phase 7, design §20.6, ADR-010 H9).
#
# Runs end-to-end against the local Docker Compose PostgreSQL container (`infra-postgres-1`):
#   1. Creates a clean source DB (`tenant_saas_drill_src`), applies 00_roles.sql + migrations 001..012.
#   2. Seeds shared-schema Tenant A (`public.document_chunks`), Option B.1 dedicated-schema
#      Tenant B (`tenant_drill_b.document_chunks` + HNSW/GIN indexes), `usage_records`, and `audit_logs`.
#   3. Dumps the entire database (all schemas, roles/grants, RLS, HNSW/GIN indexes) with `pg_dump --format=custom`.
#   4. Restores into a brand-new database (`tenant_saas_drill_dst`) with `pg_restore --exit-on-error`.
#   5. Verifies row-count parity, non-superuser role invariants, RLS isolation (no-GUC, Tenant A, Tenant B),
#      `app_runtime` privilege denials (`UPDATE`/`DELETE` on `audit_logs` & `usage_records`, `password_hash`),
#      valid HNSW/GIN indexes on both `public` and `tenant_drill_b`, and live hybrid search queries.
#   6. Cleans up both temporary databases and the dump artifact.

param(
    [string]$ContainerName = "infra-postgres-1"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$RolesSql = Join-Path $RepoRoot "infra\postgres\init\00_roles.sql"
$MigrationsDir = Join-Path $RepoRoot "apps\tenant-saas\migrations"
$SrcDb = "tenant_saas_drill_src"
$DstDb = "tenant_saas_drill_dst"
$DumpPath = "/tmp/tenant_saas_drill.dump"

function Invoke-PgExec {
    param(
        [string]$User,
        [string]$Database,
        [string]$Sql,
        [switch]$AllowFailure
    )
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $output = $Sql | docker exec -i $ContainerName psql -v ON_ERROR_STOP=1 -U $User -d $Database -Atq 2>&1
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prev
    if (-not $AllowFailure -and $code -ne 0) {
        throw "psql failed (user=$User db=$Database): $($output -join "`n")"
    }
    return ,@($code, ($output -join "`n"))
}

function Invoke-PgFile {
    param(
        [string]$User,
        [string]$Database,
        [string]$FilePath
    )
    $content = Get-Content -Raw $FilePath
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $output = $content | docker exec -i $ContainerName psql -v ON_ERROR_STOP=1 -U $User -d $Database 2>&1
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prev
    if ($code -ne 0) {
        throw "psql file '$FilePath' failed: $($output -join "`n")"
    }
}

$sw = [System.Diagnostics.Stopwatch]::StartNew()
Write-Host "=== Phase 7 PostgreSQL Backup & Restore Drill ==="
Write-Host "Container: $ContainerName"

try {
    # 0. Clean any stale drill DBs
    $null = Invoke-PgExec -User postgres -Database postgres -Sql "DROP DATABASE IF EXISTS $SrcDb WITH (FORCE); DROP DATABASE IF EXISTS $DstDb WITH (FORCE);"

    # 1. Create source DB, bootstrap roles/extensions, apply all migrations as db_owner
    Write-Host "[1/6] Bootstrapping $SrcDb and applying migrations..."
    $null = Invoke-PgExec -User postgres -Database postgres -Sql "CREATE DATABASE $SrcDb;"
    Invoke-PgFile -User postgres -Database $SrcDb -FilePath $RolesSql

    $migrations = Get-ChildItem -Path $MigrationsDir -Filter "*.sql" | Sort-Object Name
    foreach ($m in $migrations) {
        Invoke-PgFile -User db_owner -Database $SrcDb -FilePath $m.FullName
    }
    Write-Host "      Applied $($migrations.Count) migrations."

    # 2. Seed Tenant A (shared public.document_chunks) + Tenant B (Option B.1 dedicated schema)
    Write-Host "[2/6] Seeding shared Tenant A and dedicated-schema Tenant B..."
    $seedSql = @'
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

    -- Tenant A (shared schema)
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

    -- Tenant B (Option B.1 dedicated schema)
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
'@
    $null = Invoke-PgExec -User db_owner -Database $SrcDb -Sql $seedSql

    # 3. Logical dump using pg_dump --format=custom (captures public + tenant_drill_b + RLS + grants + HNSW)
    Write-Host "[3/6] Running pg_dump --format=custom..."
    $dumpSw = [System.Diagnostics.Stopwatch]::StartNew()
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $dumpOut = docker exec $ContainerName pg_dump -U postgres -d $SrcDb --format=custom --file=$DumpPath 2>&1
    $dumpCode = $LASTEXITCODE
    $ErrorActionPreference = $prev
    if ($dumpCode -ne 0) {
        throw "pg_dump failed: $($dumpOut -join "`n")"
    }
    $dumpSw.Stop()
    $dumpSize = (docker exec $ContainerName stat -c%s $DumpPath).Trim()
    Write-Host "      Dump complete: $dumpSize bytes in $($dumpSw.ElapsedMilliseconds) ms."

    # 4. Restore into a brand-new database
    Write-Host "[4/6] Creating clean target $DstDb and running pg_restore --exit-on-error..."
    $restoreSw = [System.Diagnostics.Stopwatch]::StartNew()
    $null = Invoke-PgExec -User postgres -Database postgres -Sql "CREATE DATABASE $DstDb;"
    Invoke-PgFile -User postgres -Database $DstDb -FilePath $RolesSql
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $restoreOut = docker exec $ContainerName pg_restore -U postgres -d $DstDb --exit-on-error $DumpPath 2>&1
    $restoreCode = $LASTEXITCODE
    $ErrorActionPreference = $prev
    if ($restoreCode -ne 0) {
        throw "pg_restore failed: $($restoreOut -join "`n")"
    }
    $restoreSw.Stop()
    Write-Host "      Restore complete in $($restoreSw.ElapsedMilliseconds) ms."

    # 5. Automated post-restore verification assertions
    Write-Host "[5/6] Running post-restore verification checklist..."

    # 5a. Row-count parity (owner view across shared + dedicated schemas)
    $countsSql = @"
SELECT
  (SELECT count(*) FROM public.users) || '|' ||
  (SELECT count(*) FROM public.documents) || '|' ||
  (SELECT count(*) FROM public.document_chunks) || '|' ||
  (SELECT count(*) FROM tenant_drill_b.document_chunks) || '|' ||
  (SELECT count(*) FROM public.usage_records) || '|' ||
  (SELECT count(*) FROM public.audit_logs);
"@
    $counts = (Invoke-PgExec -User db_owner -Database $DstDb -Sql $countsSql)[1].Trim()
    if ($counts -ne "2|2|2|2|2|2") {
        throw "Row count parity mismatch after restore! Expected '2|2|2|2|2|2', got '$counts'"
    }
    Write-Host "      [PASS] Row-count parity across public + tenant_drill_b + usage_records + audit_logs ($counts)"

    # 5b. Role security invariants
    $badRoles = (Invoke-PgExec -User postgres -Database $DstDb -Sql "SELECT count(*) FROM pg_roles WHERE rolname IN ('db_owner','app_runtime') AND (rolsuper OR rolbypassrls);")[1].Trim()
    if ($badRoles -ne "0") {
        throw "Role security check failed: db_owner or app_runtime has superuser/bypassrls!"
    }
    Write-Host "      [PASS] Roles db_owner & app_runtime remain NOSUPERUSER NOBYPASSRLS"

    # 5c. RLS enforcement as app_runtime (no-GUC fail-closed + cross-tenant isolation)
    $noGuc = (Invoke-PgExec -User app_runtime -Database $DstDb -Sql "SELECT (SELECT count(*) FROM public.documents) + (SELECT count(*) FROM public.document_chunks) + (SELECT count(*) FROM tenant_drill_b.document_chunks) + (SELECT count(*) FROM public.usage_records) + (SELECT count(*) FROM public.audit_logs);")[1].Trim()
    if ($noGuc -ne "0") {
        throw "RLS no-GUC check failed after restore: expected 0 visible rows, got '$noGuc'"
    }
    Write-Host "      [PASS] app_runtime with no GUC sees 0 rows across all tenant tables (shared + dedicated)"

    $crossCheck = (Invoke-PgExec -User app_runtime -Database $DstDb -Sql @"
BEGIN;
SELECT set_config('app.current_tenant_id', '11111111-1111-4111-8111-111111111111', true);
SELECT (SELECT count(*) FROM public.document_chunks) || '|' || (SELECT count(*) FROM tenant_drill_b.document_chunks) || '|' || (SELECT count(*) FROM public.audit_logs);
COMMIT;
"@)[1].Trim().Split("`n")[-1].Trim()
    if ($crossCheck -ne "2|0|1") {
        throw "Tenant A RLS check failed after restore: expected '2|0|1', got '$crossCheck'"
    }
    Write-Host "      [PASS] Tenant A sees only its own shared chunks (2) & audit log (1), and 0 dedicated Tenant B chunks"

    # 5d. Append-only & column privilege denials as app_runtime
    foreach ($denied in @(
        @{ Label = "UPDATE audit_logs"; Sql = "UPDATE public.audit_logs SET action = 'tampered';" },
        @{ Label = "DELETE audit_logs"; Sql = "DELETE FROM public.audit_logs;" },
        @{ Label = "UPDATE usage_records"; Sql = "UPDATE public.usage_records SET input_tokens = 0;" },
        @{ Label = "DELETE usage_records"; Sql = "DELETE FROM public.usage_records;" },
        @{ Label = "SELECT users.password_hash"; Sql = "SELECT password_hash FROM public.users;" }
    )) {
        $res = Invoke-PgExec -User app_runtime -Database $DstDb -Sql $denied.Sql -AllowFailure
        if ($res[0] -eq 0 -or ($res[1] -notmatch "permission denied")) {
            throw "Privilege denial check FAILED for $($denied.Label): $($res[1])"
        }
    }
    Write-Host "      [PASS] app_runtime privilege denials preserved (audit_logs, usage_records, users.password_hash)"

    # 5e. Valid HNSW & GIN indexes on both public and dedicated schema
    $idxCheck = (Invoke-PgExec -User db_owner -Database $DstDb -Sql @"
SELECT count(*)
  FROM pg_index ix
  JOIN pg_class i ON i.oid = ix.indexrelid
  JOIN pg_class t ON t.oid = ix.indrelid
  JOIN pg_namespace n ON n.oid = t.relnamespace
 WHERE ix.indisvalid = true
   AND t.relname = 'document_chunks'
   AND n.nspname IN ('public', 'tenant_drill_b')
   AND i.relname IN ('document_chunks_embedding_hnsw_idx', 'document_chunks_tsv_idx', 'tenant_drill_b_hnsw_idx');
"@)[1].Trim()
    if ($idxCheck -ne "4") {
        throw "Expected 4 valid HNSW/GIN indexes across public & tenant_drill_b, got '$idxCheck'"
    }
    Write-Host "      [PASS] All 4 HNSW & GIN indexes present and indisvalid = true (public + tenant_drill_b)"

    # 5f. Live hybrid vector + lexical search on BOTH shared and dedicated schemas as app_runtime
    $searchA = (Invoke-PgExec -User app_runtime -Database $DstDb -Sql @"
BEGIN;
SELECT set_config('app.current_tenant_id', '11111111-1111-4111-8111-111111111111', true);
WITH qv AS (SELECT ('[' || array_to_string(array_fill('0.02'::text, ARRAY[1536]), ',') || ']')::vector AS v)
SELECT count(*)
  FROM public.document_chunks c, qv
 WHERE c.tsv_content @@ websearch_to_tsquery('english', 'Aurora disaster recovery')
   AND (c.embedding <=> qv.v) < 0.1;
COMMIT;
"@)[1].Trim().Split("`n")[-1].Trim()
    if ($searchA -ne "1") {
        throw "Live hybrid search on restored public.document_chunks failed: expected 1 hit, got '$searchA'"
    }

    $searchB = (Invoke-PgExec -User app_runtime -Database $DstDb -Sql @"
BEGIN;
SELECT set_config('app.current_tenant_id', '22222222-2222-4222-8222-222222222222', true);
WITH qv AS (SELECT ('[' || array_to_string(array_fill('0.03'::text, ARRAY[1536]), ',') || ']')::vector AS v)
SELECT count(*)
  FROM tenant_drill_b.document_chunks c, qv
 WHERE c.tsv_content @@ websearch_to_tsquery('english', 'Orion dedicated schema')
   AND (c.embedding <=> qv.v) < 0.1;
COMMIT;
"@)[1].Trim().Split("`n")[-1].Trim()
    if ($searchB -ne "1") {
        throw "Live hybrid search on restored tenant_drill_b.document_chunks failed: expected 1 hit, got '$searchB'"
    }
    Write-Host "      [PASS] Live hybrid (pgvector + FTS) queries verified on BOTH public and tenant_drill_b"

    $sw.Stop()
    Write-Host ""
    Write-Host "=== DRILL PASSED (dump=$($dumpSw.ElapsedMilliseconds)ms, restore=$($restoreSw.ElapsedMilliseconds)ms, total=$($sw.ElapsedMilliseconds)ms) ==="
}
finally {
    Write-Host "[6/6] Cleaning up temporary drill databases and dump file..."
    $null = Invoke-PgExec -User postgres -Database postgres -Sql "DROP DATABASE IF EXISTS $SrcDb WITH (FORCE); DROP DATABASE IF EXISTS $DstDb WITH (FORCE);" -AllowFailure
    docker exec $ContainerName rm -f $DumpPath 2>$null
}
