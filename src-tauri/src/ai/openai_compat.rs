use std::collections::BTreeMap;

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::{
    append_sse_bytes, build_http_client, decode_text_attachment, drain_sse_data_lines,
    flush_sse_buffer, AiError, AiProvider, Attachment, ChatRequest, ChatResponse, ChatRole,
    ChunkCallback, ToolCall,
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

    fn apply_auth(&self, mut builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if self.base_url.to_ascii_lowercase().contains("openrouter.ai") {
            builder = builder
                .header("HTTP-Referer", "https://github.com/dandydanfly-bit/Orion-Project")
                .header("X-Title", "Orion Desktop Companion");
        }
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

    fn build_payload(&self, req: &ChatRequest, text_only: bool, include_tools: bool) -> Value {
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

        let mut payload = json!({
            "model": self.model,
            "messages": messages,
            "stream": true
        });
        if include_tools && !req.tools.is_empty() {
            let tools_json: Vec<Value> = req
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters
                        }
                    })
                })
                .collect();
            payload["tools"] = json!(tools_json);
            payload["tool_choice"] = json!("auto");
        }
        payload
    }

    fn absorb_sse_event(
        parsed: &Value,
        full_text: &mut String,
        on_chunk: &ChunkCallback,
        tc_acc: &mut BTreeMap<usize, (String, String, String)>,
    ) {
        let Some(delta) = parsed
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("delta"))
        else {
            return;
        };
        if let Some(text) = delta.get("content").and_then(|v| v.as_str()) {
            if !text.is_empty() {
                full_text.push_str(text);
                on_chunk(text.to_string());
            }
        }
        if let Some(calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
            for tc in calls {
                let idx = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let entry = tc_acc
                    .entry(idx)
                    .or_insert_with(|| (format!("oai_call_{}", idx + 1), String::new(), String::new()));
                if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                    if !id.is_empty() {
                        entry.0 = id.to_string();
                    }
                }
                if let Some(func) = tc.get("function") {
                    if let Some(name) = func.get("name").and_then(|v| v.as_str()) {
                        entry.1.push_str(name);
                    }
                    if let Some(args) = func.get("arguments").and_then(|v| v.as_str()) {
                        entry.2.push_str(args);
                    }
                }
            }
        }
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
        Ok(self.stream_chat_turn(req, on_chunk).await?.text)
    }

    async fn stream_chat_turn(
        &self,
        req: ChatRequest,
        on_chunk: ChunkCallback,
    ) -> Result<ChatResponse, AiError> {
        let url = format!("{}/chat/completions", self.base_url);
        let has_attachments = req.screen_context.is_some() || !req.dropped_files.is_empty();
        let mut text_only = false;
        let mut include_tools = !req.tools.is_empty();
        let mut fell_back_text_only = false;

        let mut res = self
            .apply_auth(self.client.post(&url))
            .json(&self.build_payload(&req, text_only, include_tools))
            .send()
            .await
            .map_err(AiError::from_reqwest)?;

        // Up to 2 automatic HTTP 400/404/422 recoveries:
        // (a) text-only model/route rejects image_url -> retry plain string + surface honest note
        // (b) model/route does not support native tools -> retry without tools (XML fallback takes over)
        for _ in 0..2 {
            let code = res.status().as_u16();
            if !matches!(code, 400 | 404 | 422) {
                break;
            }
            let status_code = res.status();
            let err_body = res.text().await.unwrap_or_default();
            let err_lower = err_body.to_ascii_lowercase();
            let image_err = !text_only
                && has_attachments
                && (err_lower.contains("must be a string")
                    || err_lower.contains("image_url")
                    || err_lower.contains("image input")
                    || err_lower.contains("vision")
                    || err_lower.contains("multimodal"));
            let tool_err = include_tools
                && (err_lower.contains("tool")
                    || err_lower.contains("function")
                    || err_lower.contains("tool_choice")
                    || (code == 404 && err_lower.contains("no endpoints found")));

            if image_err || tool_err {
                if image_err {
                    text_only = true;
                    fell_back_text_only = req.screen_context.is_some();
                }
                if tool_err {
                    include_tools = false;
                }
                res = self
                    .apply_auth(self.client.post(&url))
                    .json(&self.build_payload(&req, text_only, include_tools))
                    .send()
                    .await
                    .map_err(AiError::from_reqwest)?;
            } else {
                return Err(AiError::from_status(status_code, err_body));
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
        let mut tc_acc: BTreeMap<usize, (String, String, String)> = BTreeMap::new();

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
                    break;
                }
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    Self::absorb_sse_event(&parsed, &mut full_text, &on_chunk, &mut tc_acc);
                }
            }
        }

        if let Some(data) = flush_sse_buffer(&mut buffer) {
            if data != "[DONE]" {
                if let Ok(parsed) = serde_json::from_str::<Value>(&data) {
                    Self::absorb_sse_event(&parsed, &mut full_text, &on_chunk, &mut tc_acc);
                }
            }
        }

        let tool_calls: Vec<ToolCall> = tc_acc
            .into_values()
            .filter(|(_, name, _)| !name.trim().is_empty())
            .map(|(id, name, args_str)| {
                let arguments = serde_json::from_str::<Value>(&args_str).unwrap_or_else(|_| json!({}));
                ToolCall {
                    id,
                    name: name.trim().to_string(),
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
