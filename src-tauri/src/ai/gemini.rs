use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::{
    append_sse_bytes, build_http_client, decode_text_attachment, drain_sse_data_lines,
    flush_sse_buffer, AiError, AiProvider, Attachment, ChatRequest, ChatResponse, ChatRole,
    ChunkCallback, ToolCall,
};

pub struct GeminiProvider {
    id: String,
    base_url: String,
    model: String,
    api_key: String,
    client: reqwest::Client,
}

impl GeminiProvider {
    pub fn new(id: String, base_url: String, model: String, api_key: String) -> Self {
        Self {
            id,
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key,
            client: build_http_client(),
        }
    }

    fn attachment_part(att: &Attachment) -> Value {
        if let Some(text_block) = decode_text_attachment(att) {
            return json!({ "text": text_block });
        }
        json!({
            "inline_data": {
                "mime_type": att.mime_type,
                "data": att.data_base64
            }
        })
    }

    fn build_payload(&self, req: &ChatRequest, include_tools: bool) -> Value {
        let mut contents: Vec<Value> = req
            .history
            .iter()
            .filter(|m| m.role != ChatRole::System)
            .map(|m| {
                let role = match m.role {
                    ChatRole::Assistant => "model",
                    _ => "user",
                };
                json!({
                    "role": role,
                    "parts": [{ "text": m.content }]
                })
            })
            .collect();

        let mut user_parts = Vec::new();
        if let Some(screen) = &req.screen_context {
            user_parts.push(Self::attachment_part(screen));
        }
        for file in &req.dropped_files {
            user_parts.push(Self::attachment_part(file));
        }
        user_parts.push(json!({ "text": req.user_message }));

        contents.push(json!({
            "role": "user",
            "parts": user_parts
        }));

        let mut body = json!({
            "contents": contents
        });

        if !req.system_prompt.trim().is_empty() {
            body["system_instruction"] = json!({
                "parts": [{ "text": req.system_prompt }]
            });
        }

        if include_tools && !req.tools.is_empty() {
            let decls: Vec<Value> = req
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters
                    })
                })
                .collect();
            body["tools"] = json!([{ "function_declarations": decls }]);
            body["tool_config"] = json!({
                "function_calling_config": { "mode": "AUTO" }
            });
        }

        body
    }

    fn extract_parts(json_val: &Value, tool_calls: &mut Vec<ToolCall>, call_seq: &mut usize) -> Option<String> {
        let parts = json_val
            .get("candidates")?
            .get(0)?
            .get("content")?
            .get("parts")?
            .as_array()?;

        let mut out = String::new();
        for part in parts {
            // Skip internal thinking tokens (`thought: true`) so user sees clean answers.
            if part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false) {
                continue;
            }
            if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                out.push_str(text);
            }
            if let Some(fc) = part.get("functionCall").or_else(|| part.get("function_call")) {
                if let Some(name) = fc.get("name").and_then(|v| v.as_str()) {
                    *call_seq += 1;
                    let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                    let id = fc
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("gem_call_{}", *call_seq));
                    tool_calls.push(ToolCall {
                        id,
                        name: name.to_string(),
                        arguments: args,
                    });
                }
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

#[async_trait]
impl AiProvider for GeminiProvider {
    fn id(&self) -> &str {
        &self.id
    }

    async fn test_connection(&self) -> Result<String, AiError> {
        let url = format!("{}/models/{}", self.base_url, self.model);
        let res = self
            .client
            .get(&url)
            .header("x-goog-api-key", &self.api_key)
            .send()
            .await
            .map_err(AiError::from_reqwest)?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(AiError::from_status(status, body));
        }

        Ok(format!("Terhubung ke Gemini ({})", self.model))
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
        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            self.base_url, self.model
        );
        let has_tools = !req.tools.is_empty();
        let payload = self.build_payload(&req, has_tools);

        let mut res = self
            .client
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .json(&payload)
            .send()
            .await
            .map_err(AiError::from_reqwest)?;

        // Graceful fallback if a specific Gemini model rejects function_declarations with HTTP 400.
        if res.status().as_u16() == 400 && has_tools {
            let err_body = res.text().await.unwrap_or_default();
            let lower = err_body.to_ascii_lowercase();
            if lower.contains("function") || lower.contains("tool") || lower.contains("schema") {
                let fallback_payload = self.build_payload(&req, false);
                res = self
                    .client
                    .post(&url)
                    .header("x-goog-api-key", &self.api_key)
                    .json(&fallback_payload)
                    .send()
                    .await
                    .map_err(AiError::from_reqwest)?;
            } else {
                return Err(AiError::from_status(reqwest::StatusCode::BAD_REQUEST, err_body));
            }
        }

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(AiError::from_status(status, body));
        }

        let mut stream = res.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let mut full_text = String::new();
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        let mut call_seq = 0usize;

        while let Some(item) = stream.next().await {
            let bytes = item.map_err(AiError::from_reqwest)?;
            append_sse_bytes(&mut buffer, &bytes)?;

            for data in drain_sse_data_lines(&mut buffer) {
                if data == "[DONE]" {
                    continue;
                }
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    if let Some(delta) = Self::extract_parts(&parsed, &mut tool_calls, &mut call_seq)
                    {
                        full_text.push_str(&delta);
                        on_chunk(delta);
                    }
                }
            }
        }

        if let Some(data) = flush_sse_buffer(&mut buffer) {
            if data != "[DONE]" {
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    if let Some(delta) = Self::extract_parts(&parsed, &mut tool_calls, &mut call_seq)
                    {
                        full_text.push_str(&delta);
                        on_chunk(delta);
                    }
                }
            }
        }

        Ok(ChatResponse {
            text: full_text,
            tool_calls,
        })
    }
}
