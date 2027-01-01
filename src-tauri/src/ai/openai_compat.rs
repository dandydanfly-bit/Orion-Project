use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::{
    append_sse_bytes, build_http_client, decode_text_attachment, drain_sse_data_lines,
    flush_sse_buffer, AiError, AiProvider, Attachment, ChatRequest, ChatRole, ChunkCallback,
};

/// Unified adapter for OpenAI, Groq, OpenRouter, DeepSeek, Together, LM Studio, and Ollama (`/v1`).
pub struct OpenAiCompatProvider {
    id: String,
    base_url: String,
    model: String,
    api_key: Option<String>,
    client: reqwest::Client,
}

impl OpenAiCompatProvider {
    pub fn new(id: String, base_url: String, model: String, api_key: Option<String>) -> Self {
        Self {
            id,
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key,
            client: build_http_client(),
        }
    }

    fn apply_auth(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(key) = &self.api_key {
            if !key.trim().is_empty() {
                return builder.bearer_auth(key);
            }
        }
        builder
    }

    fn push_attachment_part(parts: &mut Vec<Value>, att: &Attachment) {
        if let Some(text_block) = decode_text_attachment(att) {
            parts.push(json!({
                "type": "text",
                "text": text_block
            }));
        } else if att.mime_type.starts_with("image/") {
            let data_url = format!("data:{};base64,{}", att.mime_type, att.data_base64);
            parts.push(json!({
                "type": "image_url",
                "image_url": { "url": data_url }
            }));
        } else {
            let label = att.file_name.as_deref().unwrap_or("attachment");
            parts.push(json!({
                "type": "text",
                "text": format!(
                    "[Lampiran biner '{label}' ({}) tidak dapat dibaca langsung oleh adaptor OpenAI-compatible; gunakan Gemini untuk PDF native.]",
                    att.mime_type
                )
            }));
        }
    }

    fn build_payload(&self, req: &ChatRequest, text_only: bool) -> Value {
        let mut messages = Vec::new();
        if !req.system_prompt.trim().is_empty() {
            messages.push(json!({
                "role": "system",
                "content": req.system_prompt
            }));
        }

        for msg in &req.history {
            let role = match msg.role {
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
                ChatRole::System => "system",
            };
            messages.push(json!({
                "role": role,
                "content": msg.content
            }));
        }

        let has_attachments = req.screen_context.is_some() || !req.dropped_files.is_empty();
        if text_only {
            let mut text_content = req.user_message.clone();
            for file in &req.dropped_files {
                if let Some(block) = decode_text_attachment(file) {
                    text_content.push_str("\n\n");
                    text_content.push_str(&block);
                }
            }
            messages.push(json!({
                "role": "user",
                "content": text_content
            }));
        } else if has_attachments {
            let mut parts = Vec::new();
            parts.push(json!({
                "type": "text",
                "text": req.user_message
            }));
            if let Some(screen) = &req.screen_context {
                Self::push_attachment_part(&mut parts, screen);
            }
            for file in &req.dropped_files {
                Self::push_attachment_part(&mut parts, file);
            }
            messages.push(json!({
                "role": "user",
                "content": parts
            }));
        } else {
            messages.push(json!({
                "role": "user",
                "content": req.user_message
            }));
        }

        json!({
            "model": self.model,
            "messages": messages,
            "stream": true
        })
    }
}

#[async_trait]
impl AiProvider for OpenAiCompatProvider {
    fn id(&self) -> &str {
        &self.id
    }

    async fn test_connection(&self) -> Result<String, AiError> {
        let url = format!("{}/models", self.base_url);
        let res = self
            .apply_auth(self.client.get(&url))
            .send()
            .await
            .map_err(AiError::from_reqwest)?;

        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(AiError::from_status(status, body));
        }

        Ok(format!("Terhubung ke {} ({})", self.id, self.model))
    }

    async fn stream_chat(
        &self,
        req: ChatRequest,
        on_chunk: ChunkCallback,
    ) -> Result<String, AiError> {
        let url = format!("{}/chat/completions", self.base_url);
        let has_attachments = req.screen_context.is_some() || !req.dropped_files.is_empty();
        let payload = self.build_payload(&req, false);

        let mut res = self
            .apply_auth(self.client.post(&url))
            .json(&payload)
            .send()
            .await
            .map_err(AiError::from_reqwest)?;

        // Auto-fallback: if a text-only model (e.g. Groq openai/gpt-oss-20b) rejects array
        // image_url content with HTTP 400, retry with a plain string payload AND surface an
        // honest warning so the user knows the screenshot was NOT sent to the model.
        let mut fell_back_text_only = false;
        if res.status().as_u16() == 400 && has_attachments {
            let err_body = res.text().await.unwrap_or_default();
            let err_lower = err_body.to_ascii_lowercase();
            if err_lower.contains("must be a string")
                || err_lower.contains("image_url")
                || err_lower.contains("vision")
                || err_lower.contains("multimodal")
            {
                let text_payload = self.build_payload(&req, true);
                fell_back_text_only = req.screen_context.is_some();
                res = self
                    .apply_auth(self.client.post(&url))
                    .json(&text_payload)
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

        if fell_back_text_only {
            let notice = format!(
                "> *Catatan: Model `{}` bersifat text-only (tidak mendukung input gambar), sehingga screenshot layar tidak dikirim. Ganti ke model Vision di Settings → AI Providers agar Orion bisa melihat layar.*\n\n",
                self.model
            );
            full_text.push_str(&notice);
            on_chunk(notice);
        }

        while let Some(item) = stream.next().await {
            let bytes = item.map_err(AiError::from_reqwest)?;
            append_sse_bytes(&mut buffer, &bytes)?;

            for data in drain_sse_data_lines(&mut buffer) {
                if data == "[DONE]" {
                    return Ok(full_text);
                }
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    if let Some(delta) = parsed
                        .get("choices")
                        .and_then(|c| c.get(0))
                        .and_then(|c| c.get("delta"))
                        .and_then(|d| d.get("content"))
                        .and_then(|v| v.as_str())
                    {
                        if !delta.is_empty() {
                            full_text.push_str(delta);
                            on_chunk(delta.to_string());
                        }
                    }
                }
            }
        }

        if let Some(data) = flush_sse_buffer(&mut buffer) {
            if data != "[DONE]" {
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    if let Some(delta) = parsed
                        .get("choices")
                        .and_then(|c| c.get(0))
                        .and_then(|c| c.get("delta"))
                        .and_then(|d| d.get("content"))
                        .and_then(|v| v.as_str())
                    {
                        if !delta.is_empty() {
                            full_text.push_str(delta);
                            on_chunk(delta.to_string());
                        }
                    }
                }
            }
        }

        Ok(full_text)
    }
}
