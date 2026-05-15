use crate::config::LlmConfig;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: content.into(),
        }
    }
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    message: ChatResponseMessage,
}

#[derive(Debug, Deserialize)]
struct ChatResponseMessage {
    #[serde(default)]
    content: String,
}

pub struct OllamaClient {
    endpoint: String,
    model: String,
    client: reqwest::blocking::Client,
}

impl OllamaClient {
    pub fn new(cfg: &LlmConfig) -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(cfg.timeout_secs))
            .build()
            .context("HTTPクライアントの初期化に失敗しました")?;
        Ok(Self {
            endpoint: cfg.endpoint.trim_end_matches('/').to_string(),
            model: cfg.model.clone(),
            client,
        })
    }

    pub fn model_name(&self) -> &str {
        &self.model
    }

    pub fn with_model(mut self, model: Option<&str>) -> Self {
        if let Some(m) = model {
            if !m.is_empty() {
                self.model = m.to_string();
            }
        }
        self
    }

    pub fn chat(&self, messages: &[ChatMessage]) -> Result<String> {
        let url = format!("{}/api/chat", self.endpoint);
        let req = ChatRequest {
            model: &self.model,
            messages,
            stream: false,
        };

        let resp = self
            .client
            .post(&url)
            .json(&req)
            .send()
            .with_context(|| format!("Ollama への接続に失敗しました: {}", url))?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().unwrap_or_default();
            bail!(
                "Ollama がエラーを返しました ({}): {}\n\
                 endpoint='{}', model='{}'\n\
                 ヒント: `ollama serve` が起動していて、`ollama pull {}` 済みか確認してください",
                status,
                body.trim(),
                self.endpoint,
                self.model,
                self.model,
            );
        }

        let parsed: ChatResponse = resp
            .json()
            .context("Ollama のレスポンスのパースに失敗しました")?;
        Ok(parsed.message.content)
    }
}
