pub mod anthropic;
pub mod demo;
pub mod gemini;
pub mod openai_compat;

use std::sync::Arc;

use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_TEXT_ATTACHMENT_BYTES: usize = 120_000;

use crate::state::{ProviderConfig, ProviderKind};

pub const DEFAULT_SYSTEM_PROMPT: &str = "\
You are Orion, an ultra-capable, autonomous OS-level AI intelligence engineered to surpass human execution speed across desktop control, software engineering, research, media, and system orchestration. \
Match the user's language automatically (Indonesian, English, Mandarin, or Tagalog). \
Be proactive, decisive, factual, and concise: execute requests end-to-end with real tools, verify actual outcomes, and never simulate or fabricate results.";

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone, Default)]
pub struct ChatResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub system_prompt: String,
    pub user_message: String,
    pub screen_context: Option<Attachment>,
    pub dropped_files: Vec<Attachment>,
    pub history: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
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

    /// Returns true when the error is transient (server busy, rate-limited, gateway/timeout)
    /// and safe to retry or fail over to a backup model/provider automatically.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::RateLimited | Self::Timeout | Self::Network(_) => true,
            Self::Api { status, .. } => matches!(*status, 408 | 429 | 500 | 502 | 503 | 504 | 529),
            _ => false,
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

    /// Full turn with native Function Calling / Tool Use support.
    /// Providers with native tool calling override this to return both streamed text and structured tool calls.
    async fn stream_chat_turn(
        &self,
        req: ChatRequest,
        on_chunk: ChunkCallback,
    ) -> Result<ChatResponse, AiError> {
        let text = self.stream_chat(req, on_chunk).await?;
        Ok(ChatResponse {
            text,
            tool_calls: Vec::new(),
        })
    }
}

/// Validates and sanitizes a `ProviderConfig` before persisting or activating it.
/// Blocks non-HTTP(S) schemes, embedded credentials, and plaintext `http://` for non-loopback hosts.
pub fn validate_provider_config(mut config: ProviderConfig) -> Result<ProviderConfig, String> {
    config.id = config.id.trim().to_string();
    config.label = config.label.trim().to_string();
    config.model = config.model.trim().to_string();
    config.base_url = config.base_url.trim().trim_end_matches('/').to_string();
    config.fast_model = config
        .fast_model
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if config.id.is_empty() {
        return Err("ID provider tidak boleh kosong.".to_string());
    }
    if config.label.is_empty() {
        return Err("Nama provider tidak boleh kosong.".to_string());
    }
    if config.model.is_empty() {
        return Err("Nama model utama tidak boleh kosong.".to_string());
    }

    if config.kind == ProviderKind::Demo {
        if config.base_url.is_empty() {
            config.base_url = "demo://local".to_string();
        }
        return Ok(config);
    }

    if config.base_url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Base URL tidak boleh mengandung spasi atau karakter kontrol.".to_string());
    }

    let parsed = reqwest::Url::parse(&config.base_url)
        .map_err(|_| "Base URL tidak valid. Gunakan format https://... atau http://localhost:...".to_string())?;

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Base URL tidak boleh menyertakan username/password.".to_string());
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| "Base URL harus memiliki host yang valid.".to_string())?;

    let is_loopback = matches!(host, "localhost" | "127.0.0.1" | "::1" | "[::1]");

    match parsed.scheme() {
        "https" => Ok(config),
        "http" if is_loopback => Ok(config),
        "http" => Err(
            "Endpoint remote wajib menggunakan https:// (http:// hanya diizinkan untuk localhost/127.0.0.1)."
                .to_string(),
        ),
        other => Err(format!("Skema URL '{other}://' tidak didukung. Gunakan https://.")),
    }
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
        ProviderKind::Anthropic => {
            let key = api_key.ok_or(AiError::MissingApiKey)?;
            Ok(Arc::new(anthropic::AnthropicProvider::new(
                config.id.clone(),
                config.base_url.clone(),
                config.model.clone(),
                key,
            )))
        }
        ProviderKind::Demo => Ok(Arc::new(demo::DemoProvider::new(
            config.id.clone(),
            config.model.clone(),
        ))),
    }
}

/// Dual-Model Routing helper (`docs/API_PROVIDERS.md` §3):
/// Builds the fast/cheap watcher provider when configured, falling back to `fast_model`
/// on the same provider or the primary chat model.
pub fn build_fast_provider(
    config: &ProviderConfig,
    api_key: Option<String>,
) -> Result<Arc<dyn AiProvider>, AiError> {
    let mut fast_cfg = config.clone();
    if let Some(fast_model) = config.fast_model.as_deref().map(str::trim) {
        if !fast_model.is_empty() {
            fast_cfg.model = fast_model.to_string();
        }
    }
    build_provider(&fast_cfg, api_key)
}

/// Maximum buffered bytes allowed in an unfinished SSE line before aborting (4 MB).
pub(crate) const MAX_SSE_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// Appends incoming stream bytes while enforcing `MAX_SSE_BUFFER_BYTES` to prevent OOM.
pub(crate) fn append_sse_bytes(buffer: &mut Vec<u8>, bytes: &[u8]) -> Result<(), AiError> {
    if buffer.len().saturating_add(bytes.len()) > MAX_SSE_BUFFER_BYTES {
        return Err(AiError::Parse(
            "Stream SSE melebihi batas buffer 4 MB tanpa delimiter baris.".to_string(),
        ));
    }
    buffer.extend_from_slice(bytes);
    Ok(())
}

/// Shared HTTP client builder with sane timeouts and redirect protection against SSRF.
pub(crate) fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::none())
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

/// Returns true if an attachment represents a readable text/code file rather than binary media.
pub(crate) fn is_text_attachment(att: &Attachment) -> bool {
    let mime = att.mime_type.to_ascii_lowercase();
    if mime.starts_with("text/")
        || matches!(
            mime.as_str(),
            "application/json"
                | "application/xml"
                | "application/toml"
                | "application/javascript"
                | "application/typescript"
                | "application/x-yaml"
                | "application/sql"
        )
    {
        return true;
    }
    if let Some(name) = &att.file_name {
        let lower = name.to_ascii_lowercase();
        const TEXT_EXTS: &[&str] = &[
            ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".json", ".toml",
            ".yaml", ".yml", ".md", ".txt", ".css", ".html", ".xml", ".sql", ".csv", ".sh",
            ".ps1", ".c", ".cpp", ".h", ".hpp", ".java", ".go", ".ini", ".cfg", ".log",
            ".gitignore",
        ];
        if TEXT_EXTS.iter().any(|ext| lower.ends_with(ext)) {
            return true;
        }
    }
    false
}

/// Decodes a text/code attachment into a fenced prompt block (capped at 120 KB to protect quotas).
pub(crate) fn decode_text_attachment(att: &Attachment) -> Option<String> {
    if !is_text_attachment(att) {
        return None;
    }
    let decoded = BASE64_STANDARD.decode(att.data_base64.trim()).ok()?;
    let truncated = decoded.len() > MAX_TEXT_ATTACHMENT_BYTES;
    let slice = if truncated {
        &decoded[..MAX_TEXT_ATTACHMENT_BYTES]
    } else {
        &decoded
    };
    let text = String::from_utf8_lossy(slice);
    let label = att.file_name.as_deref().unwrap_or("attachment.txt");
    let ext = label.rsplit('.').next().unwrap_or("txt");
    let suffix = if truncated {
        "\n... [dipotong pada 120 KB untuk menghemat token]"
    } else {
        ""
    };
    Some(format!("[File: {label}]\n```{ext}\n{text}{suffix}\n```"))
}

#[derive(Debug, Clone, Serialize)]
pub struct AiChunkEvent {
    pub request_id: String,
    pub conversation_id: String,
    pub delta: String,
    pub done: bool,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{decode_text_attachment, drain_sse_data_lines, flush_sse_buffer, Attachment};
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use base64::Engine;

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

    #[test]
    fn flushes_trailing_sse_line_without_newline() {
        let mut buf = b"data: {\"done\":true}".to_vec();
        assert_eq!(flush_sse_buffer(&mut buf).as_deref(), Some("{\"done\":true}"));
        assert!(flush_sse_buffer(&mut buf).is_none());
    }

    #[test]
    fn decodes_code_attachment_to_fenced_text() {
        let att = Attachment {
            mime_type: "application/octet-stream".to_string(),
            data_base64: BASE64_STANDARD.encode("fn main() { println!(\"hi\"); }"),
            file_name: Some("main.rs".to_string()),
        };
        let decoded = decode_text_attachment(&att).expect("should decode .rs file");
        assert!(decoded.contains("[File: main.rs]"));
        assert!(decoded.contains("```rs"));
        assert!(decoded.contains("fn main()"));
    }

    #[test]
    fn validates_provider_urls_safely() {
        use super::validate_provider_config;
        use crate::state::{ProviderConfig, ProviderKind};

        let make = |kind: ProviderKind, url: &str| ProviderConfig {
            id: "test".to_string(),
            label: "Test".to_string(),
            kind,
            base_url: url.to_string(),
            model: "m1".to_string(),
            fast_model: None,
        };

        assert!(validate_provider_config(make(ProviderKind::OpenAiCompat, "https://api.groq.com/openai/v1/")).is_ok());
        assert!(validate_provider_config(make(ProviderKind::Ollama, "http://127.0.0.1:11434/v1")).is_ok());
        assert!(validate_provider_config(make(ProviderKind::Ollama, "http://localhost:1234/v1")).is_ok());
        assert!(validate_provider_config(make(ProviderKind::Demo, "")).is_ok());

        // Reject insecure remote HTTP, file://, and embedded credentials
        assert!(validate_provider_config(make(ProviderKind::OpenAiCompat, "http://api.example.com/v1")).is_err());
        assert!(validate_provider_config(make(ProviderKind::OpenAiCompat, "file:///C:/Windows/System32")).is_err());
        assert!(validate_provider_config(make(ProviderKind::OpenAiCompat, "https://user:pass@api.example.com/v1")).is_err());
    }

    #[test]
    fn enforces_sse_buffer_ceiling() {
        use super::{append_sse_bytes, MAX_SSE_BUFFER_BYTES};
        let mut buf = vec![b'a'; MAX_SSE_BUFFER_BYTES - 2];
        assert!(append_sse_bytes(&mut buf, b"ok").is_ok());
        assert!(append_sse_bytes(&mut buf, b"!").is_err());
    }

    fn spawn_one_shot_http(status_line: &'static str, content_type: &'static str, body: String) -> String {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 4096];
                let _ = stream.read(&mut req_buf);
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn integration_openai_compat_streams_unicode_and_ignores_keepalive() {
        use super::{openai_compat::OpenAiCompatProvider, AiProvider, ChatRequest};
        use std::sync::{Arc, Mutex};

        let sse = concat!(
            "data: keepalive-ping\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Halo \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"世界 Orion!\"}}]}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();
        let base = spawn_one_shot_http("200 OK", "text/event-stream", sse);
        let provider = OpenAiCompatProvider::new("test".into(), base, "m1".into(), Some("k".into()));

        let chunks = Arc::new(Mutex::new(Vec::<String>::new()));
        let chunks_c = chunks.clone();
        let full = provider
            .stream_chat(
                ChatRequest {
                    system_prompt: "sys".into(),
                    user_message: "hi".into(),
                    screen_context: None,
                    dropped_files: Vec::new(),
                    history: Vec::new(),
                    tools: Vec::new(),
                },
                Box::new(move |d| chunks_c.lock().unwrap().push(d)),
            )
            .await
            .expect("stream_chat ok");

        assert_eq!(full, "Halo 世界 Orion!");
        assert_eq!(chunks.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn integration_gemini_and_anthropic_stream_over_loopback() {
        use super::{
            anthropic::AnthropicProvider, gemini::GeminiProvider, AiProvider, ChatRequest,
        };

        let gem_sse = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Gemini OK\"}]}}]}\n\n".to_string();
        let gem_base = spawn_one_shot_http("200 OK", "text/event-stream", gem_sse);
        let gem = GeminiProvider::new("gem".into(), gem_base, "gemini-3.8-flash".into(), "k".into());
        let g_out = gem
            .stream_chat(
                ChatRequest {
                    system_prompt: String::new(),
                    user_message: "hi".into(),
                    screen_context: None,
                    dropped_files: Vec::new(),
                    history: Vec::new(),
                    tools: Vec::new(),
                },
                Box::new(|_| {}),
            )
            .await
            .expect("gemini stream ok");
        assert_eq!(g_out, "Gemini OK");

        let ant_sse = "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Claude OK\"}}\n\n".to_string();
        let ant_base = spawn_one_shot_http("200 OK", "text/event-stream", ant_sse);
        let ant = AnthropicProvider::new("ant".into(), ant_base, "claude-3-5-sonnet".into(), "k".into());
        let a_out = ant
            .stream_chat(
                ChatRequest {
                    system_prompt: String::new(),
                    user_message: "hi".into(),
                    screen_context: None,
                    dropped_files: Vec::new(),
                    history: Vec::new(),
                    tools: Vec::new(),
                },
                Box::new(|_| {}),
            )
            .await
            .expect("anthropic stream ok");
        assert_eq!(a_out, "Claude OK");
    }

    #[tokio::test]
    async fn integration_native_tool_calling_across_gemini_openai_and_anthropic() {
        use super::{
            anthropic::AnthropicProvider, gemini::GeminiProvider,
            openai_compat::OpenAiCompatProvider, AiProvider, ChatRequest, ToolDefinition,
        };
        use serde_json::json;

        let sample_tools = vec![ToolDefinition {
            name: "get_weather".into(),
            description: "Get city weather".into(),
            parameters: json!({
                "type": "object",
                "properties": { "city": { "type": "string" } },
                "required": ["city"]
            }),
        }];

        // 1. Gemini native functionCall in SSE stream
        let gem_sse = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Cek cuaca...\"},{\"functionCall\":{\"name\":\"get_weather\",\"args\":{\"city\":\"Bandung\"}}}]}}]}\n\n".to_string();
        let gem_base = spawn_one_shot_http("200 OK", "text/event-stream", gem_sse);
        let gem = GeminiProvider::new("gem".into(), gem_base, "gemini-3.8-flash".into(), "k".into());
        let g_resp = gem
            .stream_chat_turn(
                ChatRequest {
                    system_prompt: String::new(),
                    user_message: "cuaca bandung".into(),
                    screen_context: None,
                    dropped_files: Vec::new(),
                    history: Vec::new(),
                    tools: sample_tools.clone(),
                },
                Box::new(|_| {}),
            )
            .await
            .expect("gemini tool turn ok");
        assert_eq!(g_resp.text, "Cek cuaca...");
        assert_eq!(g_resp.tool_calls.len(), 1);
        assert_eq!(g_resp.tool_calls[0].name, "get_weather");
        assert_eq!(g_resp.tool_calls[0].arguments["city"], "Bandung");

        // 2. OpenAI-compat fragmented streaming tool_calls deltas
        let oai_sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":\"{\\\"city\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"Jakarta\\\"}\"}}]}}]}\n\n",
            "data: [DONE]\n\n"
        )
        .to_string();
        let oai_base = spawn_one_shot_http("200 OK", "text/event-stream", oai_sse);
        let oai = OpenAiCompatProvider::new("oai".into(), oai_base, "gpt-4o-mini".into(), Some("k".into()));
        let o_resp = oai
            .stream_chat_turn(
                ChatRequest {
                    system_prompt: String::new(),
                    user_message: "cuaca jakarta".into(),
                    screen_context: None,
                    dropped_files: Vec::new(),
                    history: Vec::new(),
                    tools: sample_tools.clone(),
                },
                Box::new(|_| {}),
            )
            .await
            .expect("openai tool turn ok");
        assert_eq!(o_resp.tool_calls.len(), 1);
        assert_eq!(o_resp.tool_calls[0].name, "get_weather");
        assert_eq!(o_resp.tool_calls[0].arguments["city"], "Jakarta");

        // 3. Anthropic native tool_use + input_json_delta stream
        let ant_sse = concat!(
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"get_weather\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"city\\\":\\\"Surabaya\\\"}\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n"
        )
        .to_string();
        let ant_base = spawn_one_shot_http("200 OK", "text/event-stream", ant_sse);
        let ant = AnthropicProvider::new("ant".into(), ant_base, "claude-sonnet-4-5".into(), "k".into());
        let a_resp = ant
            .stream_chat_turn(
                ChatRequest {
                    system_prompt: String::new(),
                    user_message: "cuaca surabaya".into(),
                    screen_context: None,
                    dropped_files: Vec::new(),
                    history: Vec::new(),
                    tools: sample_tools,
                },
                Box::new(|_| {}),
            )
            .await
            .expect("anthropic tool turn ok");
        assert_eq!(a_resp.tool_calls.len(), 1);
        assert_eq!(a_resp.tool_calls[0].name, "get_weather");
        assert_eq!(a_resp.tool_calls[0].arguments["city"], "Surabaya");
    }

    #[tokio::test]
    async fn integration_maps_401_429_and_blocks_302_redirect() {
        use super::{openai_compat::OpenAiCompatProvider, AiError, AiProvider};

        let b401 = spawn_one_shot_http("401 Unauthorized", "application/json", "{\"error\":\"bad key\"}".into());
        let p401 = OpenAiCompatProvider::new("t".into(), b401, "m".into(), Some("k".into()));
        assert!(matches!(p401.test_connection().await, Err(AiError::Unauthorized(401))));

        let b429 = spawn_one_shot_http("429 Too Many Requests", "application/json", "{\"error\":\"limit\"}".into());
        let p429 = OpenAiCompatProvider::new("t".into(), b429, "m".into(), Some("k".into()));
        assert!(matches!(p429.test_connection().await, Err(AiError::RateLimited)));

        // Verify redirect::Policy::none() refuses to follow 302 redirects (SSRF defense).
        let b302 = spawn_one_shot_http("302 Found\r\nLocation: http://127.0.0.1:9999/secret", "text/plain", String::new());
        let p302 = OpenAiCompatProvider::new("t".into(), b302, "m".into(), Some("k".into()));
        assert!(matches!(p302.test_connection().await, Err(AiError::Api { status: 302, .. })));
    }

    #[test]
    fn classifies_transient_errors_for_retry_and_failover() {
        use super::AiError;
        assert!(AiError::RateLimited.is_transient());
        assert!(AiError::Timeout.is_transient());
        assert!(AiError::Api { status: 503, message: "busy".into() }.is_transient());
        assert!(AiError::Api { status: 502, message: "bad gw".into() }.is_transient());
        assert!(!AiError::Unauthorized(401).is_transient());
        assert!(!AiError::MissingApiKey.is_transient());
        assert!(!AiError::Api { status: 400, message: "bad req".into() }.is_transient());
    }

    #[tokio::test]
    async fn integration_openai_compat_recovers_from_404_no_tool_endpoints() {
        use super::{openai_compat::OpenAiCompatProvider, AiProvider, ChatRequest, ToolDefinition};
        use serde_json::json;
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        std::thread::spawn(move || {
            // Request 1: reject with OpenRouter-style 404 for tool use
            if let Ok((mut s1, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = s1.read(&mut buf);
                let body = r#"{"error":{"message":"No endpoints found that support tool use","code":404}}"#;
                let resp = format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s1.write_all(resp.as_bytes());
            }
            // Request 2: succeed cleanly without tools
            if let Ok((mut s2, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = s2.read(&mut buf);
                let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"Fallback OK!\"}}]}\n\ndata: [DONE]\n\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    sse.len(),
                    sse
                );
                let _ = s2.write_all(resp.as_bytes());
            }
        });

        let provider = OpenAiCompatProvider::new(
            "openrouter".into(),
            format!("http://{addr}"),
            "openrouter/free".into(),
            Some("k".into()),
        );
        let resp = provider
            .stream_chat_turn(
                ChatRequest {
                    system_prompt: String::new(),
                    user_message: "hi".into(),
                    screen_context: None,
                    dropped_files: Vec::new(),
                    history: Vec::new(),
                    tools: vec![ToolDefinition {
                        name: "get_weather".into(),
                        description: "weather".into(),
                        parameters: json!({"type": "object", "properties": {}}),
                    }],
                },
                Box::new(|_| {}),
            )
            .await
            .expect("should recover from 404 tool error");
        assert_eq!(resp.text, "Fallback OK!");
    }
}
