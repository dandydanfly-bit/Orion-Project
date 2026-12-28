pub mod gemini;
pub mod openai_compat;

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::state::{ProviderConfig, ProviderKind};

pub const DEFAULT_SYSTEM_PROMPT: &str = "\
You are Orion, a calm, concise personal OS-level AI companion. \
Match the user's language automatically (Indonesian, English, Mandarin, or Tagalog). \
Be helpful, direct, and easy to scan inside a compact floating pill.";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub mime_type: String,
    pub data_base64: String,
    #[serde(default)]
    pub file_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub system_prompt: String,
    pub user_message: String,
    pub screen_context: Option<Attachment>,
    pub dropped_files: Vec<Attachment>,
    pub history: Vec<ChatMessage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiChunkEvent {
    pub request_id: String,
    pub delta: String,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Error)]
pub enum AiError {
    #[error("API key belum diatur untuk provider ini.")]
    MissingApiKey,
    #[error("API key tidak valid atau tidak memiliki izin (HTTP {0}).")]
    Unauthorized(u16),
    #[error("Rate limit / kuota API tercapai (HTTP 429). Coba beberapa saat lagi.")]
    RateLimited,
    #[error("Koneksi ke provider AI timeout.")]
    Timeout,
    #[error("Koneksi jaringan gagal: {0}")]
    Network(String),
    #[error("Error API ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("Format respons tidak valid: {0}")]
    Parse(String),
    #[error("Provider '{0}' belum didukung pada versi ini.")]
    UnsupportedProvider(String),
}

impl AiError {
    pub fn from_reqwest(err: reqwest::Error) -> Self {
        if err.is_timeout() {
            Self::Timeout
        } else {
            Self::Network(err.to_string())
        }
    }

    pub fn from_status(status: reqwest::StatusCode, body: String) -> Self {
        let code = status.as_u16();
        match code {
            401 | 403 => Self::Unauthorized(code),
            429 => Self::RateLimited,
            _ => Self::Api {
                status: code,
                message: body.chars().take(260).collect(),
            },
        }
    }
}

pub type ChunkCallback = Box<dyn Fn(String) + Send + Sync>;

#[async_trait]
pub trait AiProvider: Send + Sync {
    fn id(&self) -> &str;
    async fn test_connection(&self) -> Result<String, AiError>;
    async fn stream_chat(
        &self,
        req: ChatRequest,
        on_chunk: ChunkCallback,
    ) -> Result<String, AiError>;
}

/// Builds the concrete `AiProvider` adapter for a configured BYOK slot.
pub fn build_provider(
    config: &ProviderConfig,
    api_key: Option<String>,
) -> Result<Arc<dyn AiProvider>, AiError> {
    match config.kind {
        ProviderKind::Gemini => {
            let key = api_key.ok_or(AiError::MissingApiKey)?;
            Ok(Arc::new(gemini::GeminiProvider::new(
                config.id.clone(),
                config.base_url.clone(),
                config.model.clone(),
                key,
            )))
        }
        ProviderKind::OpenAiCompat => {
            let key = api_key.ok_or(AiError::MissingApiKey)?;
            Ok(Arc::new(openai_compat::OpenAiCompatProvider::new(
                config.id.clone(),
                config.base_url.clone(),
                config.model.clone(),
                Some(key),
            )))
        }
        ProviderKind::Ollama => Ok(Arc::new(openai_compat::OpenAiCompatProvider::new(
            config.id.clone(),
            config.base_url.clone(),
            config.model.clone(),
            api_key,
        ))),
        ProviderKind::Anthropic => Err(AiError::UnsupportedProvider(
            "Anthropic Claude (dijadwalkan pada v1.0)".to_string(),
        )),
    }
}

/// Shared HTTP client builder with sane timeouts for responsive UX.
pub(crate) fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

/// Extracts complete `data: ...` SSE payloads from a rolling raw byte buffer.
/// Splitting on ASCII `\n` guarantees multi-byte UTF-8 characters (e.g. Mandarin/emoji)
/// are never corrupted when a network chunk splits mid-character.
pub(crate) fn drain_sse_data_lines(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut events = Vec::new();
    while let Some(newline_pos) = buffer.iter().position(|&b| b == b'\n') {
        let mut raw_line: Vec<u8> = buffer.drain(..=newline_pos).collect();
        while matches!(raw_line.last(), Some(b'\n' | b'\r')) {
            raw_line.pop();
        }
        let line = String::from_utf8_lossy(&raw_line);
        if let Some(payload) = line.strip_prefix("data:") {
            let trimmed = payload.trim();
            if !trimmed.is_empty() {
                events.push(trimmed.to_string());
            }
        }
    }
    events
}

/// Flushes any trailing `data: ...` line when an SSE stream closes without a final `\n`.
pub(crate) fn flush_sse_buffer(buffer: &mut Vec<u8>) -> Option<String> {
    if buffer.is_empty() {
        return None;
    }
    buffer.push(b'\n');
    drain_sse_data_lines(buffer).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::drain_sse_data_lines;

    #[test]
    fn handles_split_utf8_sse_chunks() {
        let msg = "data: {\"text\":\"你好 Orion\"}\n\n".as_bytes();
        let mid = msg.iter().position(|&b| b == 0xe4).unwrap() + 1;
        let mut buf = Vec::new();
        buf.extend_from_slice(&msg[..mid]);
        assert!(drain_sse_data_lines(&mut buf).is_empty());
        buf.extend_from_slice(&msg[mid..]);
        let events = drain_sse_data_lines(&mut buf);
        assert_eq!(events, vec!["{\"text\":\"你好 Orion\"}"]);
    }
}
