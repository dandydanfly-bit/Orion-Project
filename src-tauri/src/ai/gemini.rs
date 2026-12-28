use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::{
    build_http_client, decode_text_attachment, drain_sse_data_lines, flush_sse_buffer, AiError,
    AiProvider, Attachment, ChatRequest, ChatRole, ChunkCallback,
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

    fn build_payload(&self, req: &ChatRequest) -> Value {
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

        body
    }

    fn extract_delta(json_val: &Value) -> Option<String> {
        let parts = json_val
            .get("candidates")?
            .get(0)?
            .get("content")?
            .get("parts")?
            .as_array()?;

        let mut out = String::new();
        for part in parts {
            if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                out.push_str(text);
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
        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            self.base_url, self.model
        );
        let payload = self.build_payload(&req);

        let res = self
            .client
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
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
            buffer.extend_from_slice(&bytes);

            for data in drain_sse_data_lines(&mut buffer) {
                if data == "[DONE]" {
                    continue;
                }
                let parsed: Value = serde_json::from_str(&data)
                    .map_err(|e| AiError::Parse(format!("Gemini SSE JSON: {e}")))?;
                if let Some(delta) = Self::extract_delta(&parsed) {
                    full_text.push_str(&delta);
                    on_chunk(delta);
                }
            }
        }

        if let Some(data) = flush_sse_buffer(&mut buffer) {
            if data != "[DONE]" {
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    if let Some(delta) = Self::extract_delta(&parsed) {
                        full_text.push_str(&delta);
                        on_chunk(delta);
                    }
                }
            }
        }

        Ok(full_text)
    }
}
