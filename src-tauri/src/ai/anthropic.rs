use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::{
    append_sse_bytes, build_http_client, decode_text_attachment, drain_sse_data_lines,
    flush_sse_buffer, AiError, AiProvider, Attachment, ChatRequest, ChatRole, ChunkCallback,
};

const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Native streaming adapter for Anthropic Claude (`POST /v1/messages`).
pub struct AnthropicProvider {
    id: String,
    base_url: String,
    model: String,
    api_key: String,
    client: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(id: String, base_url: String, model: String, api_key: String) -> Self {
        Self {
            id,
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key,
            client: build_http_client(),
        }
    }

    fn push_attachment(blocks: &mut Vec<Value>, att: &Attachment) {
        if let Some(text_block) = decode_text_attachment(att) {
            blocks.push(json!({ "type": "text", "text": text_block }));
        } else if att.mime_type.starts_with("image/") {
            blocks.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": att.mime_type,
                    "data": att.data_base64
                }
            }));
        } else if att.mime_type == "application/pdf" {
            blocks.push(json!({
                "type": "document",
                "source": {
                    "type": "base64",
                    "media_type": "application/pdf",
                    "data": att.data_base64
                }
            }));
        }
    }

    fn build_payload(&self, req: &ChatRequest) -> Value {
        let mut messages: Vec<Value> = req
            .history
            .iter()
            .filter(|m| m.role != ChatRole::System)
            .map(|m| {
                let role = match m.role {
                    ChatRole::Assistant => "assistant",
                    _ => "user",
                };
                json!({
                    "role": role,
                    "content": m.content
                })
            })
            .collect();

        let mut content_blocks = Vec::new();
        if let Some(screen) = &req.screen_context {
            Self::push_attachment(&mut content_blocks, screen);
        }
        for file in &req.dropped_files {
            Self::push_attachment(&mut content_blocks, file);
        }
        content_blocks.push(json!({ "type": "text", "text": req.user_message }));

        messages.push(json!({
            "role": "user",
            "content": content_blocks
        }));

        let mut payload = json!({
            "model": self.model,
            "max_tokens": 4096,
            "stream": true,
            "messages": messages
        });
        if !req.system_prompt.trim().is_empty() {
            payload["system"] = json!(req.system_prompt);
        }
        payload
    }

    fn extract_delta(val: &Value) -> Option<String> {
        if val.get("type")?.as_str()? != "content_block_delta" {
            return None;
        }
        let delta = val.get("delta")?;
        if delta.get("type")?.as_str()? != "text_delta" {
            return None;
        }
        delta.get("text").and_then(|v| v.as_str()).map(|s| s.to_string())
    }
}

#[async_trait]
impl AiProvider for AnthropicProvider {
    fn id(&self) -> &str {
        &self.id
    }

    async fn test_connection(&self) -> Result<String, AiError> {
        let url = format!("{}/messages", self.base_url);
        let probe = json!({
            "model": self.model,
            "max_tokens": 8,
            "messages": [{ "role": "user", "content": "ping" }]
        });
        let res = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(&probe)
            .send()
            .await
            .map_err(AiError::from_reqwest)?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(AiError::from_status(status, body));
        }

        Ok(format!("Terhubung ke Anthropic Claude ({})", self.model))
    }

    async fn stream_chat(
        &self,
        req: ChatRequest,
        on_chunk: ChunkCallback,
    ) -> Result<String, AiError> {
        let url = format!("{}/messages", self.base_url);
        let payload = self.build_payload(&req);

        let res = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(&payload)
            .send()
            .await
            .map_err(AiError::from_reqwest)?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(AiError::from_status(status, body));
        }

        let mut stream = res.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let mut full_text = String::new();

        while let Some(item) = stream.next().await {
            let bytes = item.map_err(AiError::from_reqwest)?;
            append_sse_bytes(&mut buffer, &bytes)?;

            for data in drain_sse_data_lines(&mut buffer) {
                if data == "[DONE]" {
                    continue;
                }
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    if let Some(delta) = Self::extract_delta(&parsed) {
                        if !delta.is_empty() {
                            full_text.push_str(&delta);
                            on_chunk(delta);
                        }
                    }
                }
            }
        }

        if let Some(data) = flush_sse_buffer(&mut buffer) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                if let Some(delta) = Self::extract_delta(&parsed) {
                    if !delta.is_empty() {
                        full_text.push_str(&delta);
                        on_chunk(delta);
                    }
                }
            }
        }

        Ok(full_text)
    }
}
