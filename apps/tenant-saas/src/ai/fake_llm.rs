//! Deterministic, offline LLM provider for local development and CI tests
//! (Phase 6, ADR-009 R2).

use async_trait::async_trait;
use tokio::sync::mpsc;

use super::llm::{
    LlmCompletion, LlmError, LlmProvider, LlmRequest, LlmStreamEvent, LlmTokenStream, LlmUsage,
    ReceiverStream,
};

pub struct FakeLlm {
    model: String,
}

impl FakeLlm {
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
        }
    }

    fn extract_tag<'a>(prompt: &'a str, tag: &str) -> Option<&'a str> {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let start = prompt.find(&open)? + open.len();
        let rest = &prompt[start..];
        let end = rest.find(&close)?;
        Some(rest[..end].trim())
    }

    fn build_answer(req: &LlmRequest) -> (String, LlmUsage) {
        let text = if let Some(follow_up) =
            Self::extract_tag(&req.user_prompt, "follow_up_question")
        {
            let last_user_turn = Self::extract_tag(&req.user_prompt, "conversation_history")
                .and_then(|hist| {
                    hist.rsplit("<turn role=\"user\">")
                        .next()
                        .and_then(|part| part.split("</turn>").next())
                        .map(str::trim)
                })
                .filter(|s| !s.is_empty());
            match last_user_turn {
                Some(prev) => format!("{follow_up} {prev}"),
                None => follow_up.to_owned(),
            }
        } else if let Some(newly_evicted) =
            Self::extract_tag(&req.user_prompt, "newly_evicted_messages")
        {
            let prev_summary = Self::extract_tag(&req.user_prompt, "previous_summary")
                .unwrap_or("None")
                .trim();
            let cleaned = newly_evicted
                .replace("<turn role=\"user\">", "User: ")
                .replace("<turn role=\"assistant\">", "Assistant: ")
                .replace("</turn>", " ");
            let condensed_evicted: Vec<&str> = cleaned
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .take(8)
                .collect();
            format!(
                "1. Entities & Documents Referenced: Preserved from prior summary ({prev_summary}); new turns: {}\n\
                 2. User Requirements & Constraints: Retained from conversation history.\n\
                 3. Decisions & Conclusions Made: {}\n\
                 4. Key Numerical Details & Dates: Preserved verbatim.\n\
                 5. Unresolved Questions: None.\n\
                 6. Earlier Topics & References: {}",
                condensed_evicted.join(" | "),
                condensed_evicted.join(" | "),
                prev_summary
            )
        } else {
            let has_s1 = req.user_prompt.contains(r#"<source id="S1""#);
            let has_s2 = req.user_prompt.contains(r#"<source id="S2""#);
            match (has_s1, has_s2) {
                (true, true) => {
                    "Based on the authorized documents, the relevant details are supported by [S1] and [S2]."
                        .to_owned()
                }
                (true, false) => {
                    "Based on the authorized documents, the relevant details are supported by [S1]."
                        .to_owned()
                }
                _ => "No supporting sources were provided to answer this question.".to_owned(),
            }
        };

        let input_tokens = (req.system_prompt.split_whitespace().count()
            + req.user_prompt.split_whitespace().count())
        .max(1) as u64;
        let output_tokens = text.split_whitespace().count().max(1) as u64;
        (
            text,
            LlmUsage {
                input_tokens,
                output_tokens,
            },
        )
    }
}

#[async_trait]
impl LlmProvider for FakeLlm {
    fn provider_name(&self) -> &'static str {
        "fake"
    }

    fn model(&self) -> &str {
        &self.model
    }

    async fn complete(&self, req: &LlmRequest) -> Result<LlmCompletion, LlmError> {
        let (text, usage) = Self::build_answer(req);
        Ok(LlmCompletion {
            text,
            finish_reason: "stop".into(),
            usage: Some(usage),
        })
    }

    async fn stream(&self, req: &LlmRequest) -> Result<LlmTokenStream, LlmError> {
        let (text, usage) = Self::build_answer(req);
        let (tx, rx) = mpsc::channel(16);
        tokio::spawn(async move {
            let words: Vec<&str> = text.split_inclusive(' ').collect();
            for piece in words {
                if tx
                    .send(Ok(LlmStreamEvent::Delta(piece.to_owned())))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            if tx.send(Ok(LlmStreamEvent::Usage(usage))).await.is_err() {
                return;
            }
            let _ = tx
                .send(Ok(LlmStreamEvent::Done {
                    finish_reason: "stop".into(),
                }))
                .await;
        });
        Ok(Box::pin(ReceiverStream(rx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    #[tokio::test]
    async fn fake_llm_cites_present_sources_and_streams_identical_text() {
        let llm = FakeLlm::new("gpt-4o-mini");
        let req = LlmRequest {
            system_prompt: "sys".into(),
            user_prompt: r#"<sources><source id="S1" title="A">hi</source></sources>"#.into(),
            max_output_tokens: 100,
            temperature: Some(0.1),
        };
        let done = llm.complete(&req).await.unwrap();
        assert!(done.text.contains("[S1]"));
        assert!(!done.text.contains("[S2]"));

        let mut stream = llm.stream(&req).await.unwrap();
        let mut collected = String::new();
        let mut saw_done = false;
        while let Some(ev) = stream.next().await {
            match ev.unwrap() {
                LlmStreamEvent::Delta(t) => collected.push_str(&t),
                LlmStreamEvent::Done { finish_reason } => {
                    assert_eq!(finish_reason, "stop");
                    saw_done = true;
                }
                LlmStreamEvent::Usage(u) => assert!(u.output_tokens > 0),
            }
        }
        assert!(saw_done);
        assert_eq!(collected, done.text);
    }

    #[tokio::test]
    async fn fake_llm_handles_rewrite_and_cumulative_summary_prompts() {
        let llm = FakeLlm::new("gpt-4o-mini");

        let rw_req = LlmRequest {
            system_prompt: "rewrite".into(),
            user_prompt: "<conversation_history><turn role=\"user\">Annual leave policy</turn></conversation_history><follow_up_question>What about contractors?</follow_up_question>".into(),
            max_output_tokens: 100,
            temperature: Some(0.1),
        };
        let rw = llm.complete(&rw_req).await.unwrap();
        assert!(rw.text.contains("What about contractors?"));
        assert!(rw.text.contains("Annual leave policy"));

        let sum_req = LlmRequest {
            system_prompt: "summarize".into(),
            user_prompt: "<previous_summary>Base cost 485,000 BDT</previous_summary><newly_evicted_messages><turn role=\"user\">Maintenance is 8,000</turn></newly_evicted_messages>".into(),
            max_output_tokens: 200,
            temperature: Some(0.1),
        };
        let sum = llm.complete(&sum_req).await.unwrap();
        assert!(sum.text.contains("Base cost 485,000 BDT"));
        assert!(sum.text.contains("Maintenance is 8,000"));
    }
}
