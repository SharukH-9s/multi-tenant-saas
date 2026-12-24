-- Migration: 018_conversations.sql
-- Purpose: Multi-turn RAG conversations & bounded cumulative memory (with dual
--          tenant_id + user_id RLS isolation) and extended usage_records
--          operation enum ('rag_rewrite', 'rag_summarize').
-- Runs as db_owner. Forward-only (no down migration).

-- 1. Widen usage_records.operation CHECK for condensation & summarization accounting.
ALTER TABLE public.usage_records
    DROP CONSTRAINT usage_records_operation_check,
    ADD CONSTRAINT usage_records_operation_check
        CHECK (operation IN (
            'rag_ask', 'rag_stream',
            'rag_rewrite', 'rag_summarize',
            'ingestion_embed', 'ingestion_vision'
        ));

-- 2. Conversations table (strictly scoped per tenant_id + user_id via RLS).
CREATE TABLE public.conversations (
    id                uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         uuid        NOT NULL REFERENCES public.tenants(id) ON DELETE CASCADE,
    user_id           uuid        NOT NULL REFERENCES public.users(id) ON DELETE CASCADE,
    title             text        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    summary           text        CHECK (summary IS NULL OR char_length(summary) <= 16000),
    summary_up_to_seq integer     NOT NULL DEFAULT 0 CHECK (summary_up_to_seq >= 0),
    next_seq          integer     NOT NULL DEFAULT 0 CHECK (next_seq >= 0),
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX conversations_tenant_user_updated_idx
    ON public.conversations (tenant_id, user_id, updated_at DESC, id DESC);

-- 3. Conversation messages (ordered by monotonic seq; stores exact CoreBPE token_count).
CREATE TABLE public.conversation_messages (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    conversation_id uuid        NOT NULL REFERENCES public.conversations(id) ON DELETE CASCADE,
    tenant_id       uuid        NOT NULL REFERENCES public.tenants(id) ON DELETE CASCADE,
    user_id         uuid        NOT NULL REFERENCES public.users(id) ON DELETE CASCADE,
    seq             integer     NOT NULL CHECK (seq > 0),
    role            text        NOT NULL CHECK (role IN ('user', 'assistant')),
    content         text        NOT NULL CHECK (char_length(content) BETWEEN 1 AND 32000),
    token_count     integer     NOT NULL DEFAULT 0 CHECK (token_count >= 0),
    citations       jsonb       NOT NULL DEFAULT '[]'::jsonb
                                CHECK (jsonb_typeof(citations) = 'array'),
    retrieval_mode  text        CHECK (retrieval_mode IS NULL OR retrieval_mode IN ('hybrid', 'lexical_only')),
    model           text        CHECK (model IS NULL OR char_length(model) BETWEEN 1 AND 200),
    finish_reason   text        CHECK (finish_reason IS NULL OR finish_reason IN ('stop', 'length', 'no_context', 'error', 'shutdown', 'cancelled')),
    usage           jsonb       CHECK (usage IS NULL OR jsonb_typeof(usage) = 'object'),
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (conversation_id, seq)
);

CREATE INDEX conversation_messages_conv_seq_idx
    ON public.conversation_messages (conversation_id, seq ASC);

-- Grants for app_runtime.
REVOKE ALL ON public.conversations FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON public.conversations TO app_runtime;

REVOKE ALL ON public.conversation_messages FROM PUBLIC;
GRANT SELECT, INSERT, DELETE ON public.conversation_messages TO app_runtime;

-- Row-Level Security (ENABLE without FORCE, matching 011/012).
ALTER TABLE public.conversations ENABLE ROW LEVEL SECURITY;
CREATE POLICY conversations_isolation ON public.conversations
    USING (
        tenant_id = (SELECT app_tenant_id())
        AND user_id = (SELECT app_user_id())
    )
    WITH CHECK (
        tenant_id = (SELECT app_tenant_id())
        AND user_id = (SELECT app_user_id())
    );

ALTER TABLE public.conversation_messages ENABLE ROW LEVEL SECURITY;
CREATE POLICY conversation_messages_isolation ON public.conversation_messages
    USING (
        tenant_id = (SELECT app_tenant_id())
        AND user_id = (SELECT app_user_id())
    )
    WITH CHECK (
        tenant_id = (SELECT app_tenant_id())
        AND user_id = (SELECT app_user_id())
    );
