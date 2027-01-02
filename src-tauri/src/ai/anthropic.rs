use std::collections::BTreeMap;

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::{
    append_sse_bytes, build_http_client, decode_text_attachment, drain_sse_data_lines,
    flush_sse_buffer, AiError, AiProvider, Attachment, ChatRequest, ChatResponse, ChatRole,
    ChunkCallback, ToolCall,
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
        if !req.tools.is_empty() {
            let tools_json: Vec<Value> = req
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.parameters
                    })
                })
                .collect();
            payload["tools"] = json!(tools_json);
        }
        payload
    }

    fn absorb_sse_event(
        val: &Value,
        full_text: &mut String,
        on_chunk: &ChunkCallback,
        tool_blocks: &mut BTreeMap<usize, (String, String, String)>,
    ) {
        let Some(kind) = val.get("type").and_then(|v| v.as_str()) else {
            return;
        };
        let idx = val.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        match kind {
            "content_block_start" => {
                if let Some(cb) = val.get("content_block") {
                    if cb.get("type").and_then(|v| v.as_str()) == Some("tool_use") {
                        let id = cb
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("ant_tool")
                            .to_string();
                        let name = cb
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        tool_blocks.insert(idx, (id, name, String::new()));
                    }
                }
            }
            "content_block_delta" => {
                if let Some(delta) = val.get("delta") {
                    match delta.get("type").and_then(|v| v.as_str()) {
                        Some("text_delta") => {
                            if let Some(text) = delta.get("text").and_then(|v| v.as_str()) {
                                if !text.is_empty() {
                                    full_text.push_str(text);
                                    on_chunk(text.to_string());
                                }
                            }
                        }
                        Some("input_json_delta") => {
                            if let Some(pj) = delta.get("partial_json").and_then(|v| v.as_str()) {
                                if let Some(entry) = tool_blocks.get_mut(&idx) {
                                    entry.2.push_str(pj);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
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
        Ok(self.stream_chat_turn(req, on_chunk).await?.text)
    }

    async fn stream_chat_turn(
        &self,
        req: ChatRequest,
        on_chunk: ChunkCallback,
    ) -> Result<ChatResponse, AiError> {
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
        let mut tool_blocks: BTreeMap<usize, (String, String, String)> = BTreeMap::new();

        while let Some(item) = stream.next().await {
            let bytes = item.map_err(AiError::from_reqwest)?;
            append_sse_bytes(&mut buffer, &bytes)?;

            for data in drain_sse_data_lines(&mut buffer) {
                if data == "[DONE]" {
                    continue;
                }
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    Self::absorb_sse_event(&parsed, &mut full_text, &on_chunk, &mut tool_blocks);
                }
            }
        }

        if let Some(data) = flush_sse_buffer(&mut buffer) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                Self::absorb_sse_event(&parsed, &mut full_text, &on_chunk, &mut tool_blocks);
            }
        }

        let tool_calls: Vec<ToolCall> = tool_blocks
            .into_values()
            .filter(|(_, name, _)| !name.trim().is_empty())
            .map(|(id, name, json_str)| {
                let arguments = serde_json::from_str::<Value>(&json_str).unwrap_or_else(|_| json!({}));
                ToolCall {
                    id,
                    name,
                    arguments,
                }
            })
            .collect();

        Ok(ChatResponse {
            text: full_text,
            tool_calls,
        })
    }
}
