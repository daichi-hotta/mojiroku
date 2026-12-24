//! Cloud summaries through OpenAI and Anthropic with user API keys and ureq.

use super::{build_prompt, finish_summary, line_starts, SummarizeProvider};
use crate::error::{CoreError, Result};
use crate::lang::Lang;
use crate::schemas::{Summary, SummaryTemplate, Transcript};

// Match system prompts to the content language.
const SYSTEM_PROMPT_JA: &str = "あなたは正確で簡潔な日本語の議事録アシスタントです。";
const SYSTEM_PROMPT_EN: &str = "You are a precise and concise meeting-minutes assistant.";

fn system_prompt(lang: Lang) -> &'static str {
    match lang {
        Lang::Ja => SYSTEM_PROMPT_JA,
        Lang::En => SYSTEM_PROMPT_EN,
    }
}

/// Make HTTP status and transport errors readable.
fn ureq_err(label: &str, e: ureq::Error) -> CoreError {
    match e {
        ureq::Error::Status(code, resp) => {
            let body: String = resp
                .into_string()
                .unwrap_or_default()
                .chars()
                .take(500)
                .collect();
            CoreError::Model(format!("{label} {code}: {body}"))
        }
        other => CoreError::Model(format!("{label} request: {other}")),
    }
}

/// Handle HTTP 200 responses with missing or empty content.
fn require_content(label: &str, content: &str) -> Result<()> {
    if content.trim().is_empty() {
        return Err(CoreError::Model(format!(
            "{label}: 応答が空でした（モデル名やレスポンス形式を確認してください）"
        )));
    }
    Ok(())
}

/// OpenAI Chat Completions
pub struct OpenAiSummarizer {
    pub api_key: String,
    pub model: String,
    /// Use the same output language for the system prompt and build_prompt.
    pub lang: Lang,
}

impl SummarizeProvider for OpenAiSummarizer {
    fn summarize(&self, transcript: &Transcript, template: &SummaryTemplate) -> Result<Summary> {
        let user = build_prompt(transcript, template, self.lang);
        let body = serde_json::json!({
            "model": self.model,
            "messages": [
                {"role": "system", "content": system_prompt(self.lang)},
                {"role": "user", "content": user},
            ],
        });
        let resp = ureq::post("https://api.openai.com/v1/chat/completions")
            .set("Authorization", &format!("Bearer {}", self.api_key))
            .send_json(body)
            .map_err(|e| ureq_err("openai", e))?;
        let v: serde_json::Value = resp
            .into_json()
            .map_err(|e| CoreError::Model(format!("openai json: {e}")))?;
        let content = v["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        require_content("openai", &content)?;
        // The minutes' to-dos also become action items (Issue #222).
        Ok(finish_summary(
            template,
            content,
            &line_starts(transcript, None),
        ))
    }
}

/// Anthropic Messages
pub struct AnthropicSummarizer {
    pub api_key: String,
    pub model: String,
    /// Use the same output language for the system prompt and build_prompt.
    pub lang: Lang,
}

impl SummarizeProvider for AnthropicSummarizer {
    fn summarize(&self, transcript: &Transcript, template: &SummaryTemplate) -> Result<Summary> {
        let user = build_prompt(transcript, template, self.lang);
        let body = serde_json::json!({
            // Allow long minutes. A 1,024-token limit can truncate Japanese output.
            "model": self.model,
            "max_tokens": 4096,
            "system": system_prompt(self.lang),
            "messages": [
                {"role": "user", "content": user},
            ],
        });
        let resp = ureq::post("https://api.anthropic.com/v1/messages")
            .set("x-api-key", &self.api_key)
            .set("anthropic-version", "2023-06-01")
            .send_json(body)
            .map_err(|e| ureq_err("anthropic", e))?;
        let v: serde_json::Value = resp
            .into_json()
            .map_err(|e| CoreError::Model(format!("anthropic json: {e}")))?;
        let content = v["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        require_content("anthropic", &content)?;
        // The minutes' to-dos also become action items (Issue #222).
        Ok(finish_summary(
            template,
            content,
            &line_starts(transcript, None),
        ))
    }
}
