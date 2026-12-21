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

    fn build_answer(req: &LlmRequest) -> (String, LlmUsage) {
        let has_s1 = req.user_prompt.contains(r#"<source id="S1""#);
        let has_s2 = req.user_prompt.contains(r#"<source id="S2""#);
        let text = match (has_s1, has_s2) {
            (true, true) => {
                "Based on the authorized documents, the relevant details are supported by [S1] and [S2]."
                    .to_owned()
            }
            (true, false) => {
                "Based on the authorized documents, the relevant details are supported by [S1]."
                    .to_owned()
            }
            _ => "No supporting sources were provided to answer this question.".to_owned(),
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
}
