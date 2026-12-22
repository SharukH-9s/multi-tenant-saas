-- Migration: 017_vision_usage_operation.sql
-- Purpose: Widen usage_records.operation CHECK to include 'ingestion_vision'
--          for selective vision captioning token and cost accounting.
-- Runs as db_owner. Forward-only (no down migration).

ALTER TABLE public.usage_records
    DROP CONSTRAINT usage_records_operation_check,
    ADD CONSTRAINT usage_records_operation_check
        CHECK (operation IN ('rag_ask', 'rag_stream', 'ingestion_embed', 'ingestion_vision'));
