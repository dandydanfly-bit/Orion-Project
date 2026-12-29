//! Built-in Offline Demo / Sandbox Provider (zero API key, zero internet).
//! Lets users test streaming Markdown, syntax highlighting, TTS, SQLite history,
//! file attachments, and system-specs awareness immediately before adding a real API key.

use std::time::Duration;

use async_trait::async_trait;

use super::{AiError, AiProvider, ChatRequest, ChunkCallback};

pub struct DemoProvider {
    id: String,
    model: String,
}

impl DemoProvider {
    pub fn new(id: String, model: String) -> Self {
        Self { id, model }
    }

    fn build_response(&self, req: &ChatRequest) -> String {
        let lower = req.user_message.to_lowercase();
        let file_note = if req.dropped_files.is_empty() {
            String::new()
        } else {
            let names: Vec<String> = req
                .dropped_files
                .iter()
                .map(|f| f.file_name.clone().unwrap_or_else(|| f.mime_type.clone()))
                .collect();
            format!("\n\n> Lampiran terbaca: **{}**", names.join(", "))
        };
        let screen_note = if req.screen_context.is_some() {
            "\n> Konteks layar aktif (RAM JPEG) ikut diterima."
        } else {
            ""
        };

        if lower.contains("spek") || lower.contains("spec") || lower.contains("ram") || lower.contains("laptop") || lower.contains("gpu") {
            let sys_line = req
                .system_prompt
                .lines()
                .find(|l| l.starts_with("[System Specs]"))
                .unwrap_or("Info spesifikasi sistem sedang aktif.");
            return format!(
                "### Info Komputer Kamu (Demo Offline)\n\n{sys_line}{file_note}{screen_note}\n\nKamu bisa langsung pakai **AI Lokal** yang terdeteksi di **Settings → AI Providers** atau tambahkan API key gratis sendiri (Gemini / Groq / OpenRouter)."
            );
        }

        if lower.contains("rust") || lower.contains("kode") || lower.contains("code") || lower.contains("error") {
            return format!(
                "### Mode Demo Offline — Contoh Bantuan Kode\n\nIni simulasi streaming **Markdown + syntax highlighting** tanpa API key:\n\n```rust\nfn greet_orion(name: &str) -> String {{\n    format!(\"Halo {{name}}, Orion siap kolaborasi!\")\n}}\n```\n\n| Fitur | Status |\n| :--- | :--- |\n| Streaming Pill | Aktif |\n| Multi-Cursor (1–10) | Aktif |\n| SQLite Rolling Context | Aktif |{file_note}{screen_note}\n\n*Ganti ke **Google Gemini**, **Groq**, atau **Ollama lokal** di Settings untuk jawaban AI sungguhan.*"
            );
        }

        format!(
            "### Halo dari Orion (Mode Demo Sandbox)\n\nPesanmu diterima: **\"{}\"**{file_note}{screen_note}\n\n- ✅ Streaming respons berjalan mulus\n- ✅ Riwayat percakapan tersimpan di **SQLite lokal**\n- ✅ Tombol **Copy** & **TTS 4 bahasa (🔊)** siap dicoba\n- ✅ Geser slider **Jumlah Kursor AI (1–10)** di **Settings → General**\n\n```ts\nconst brain = \"demo-offline\"; // Ganti ke Gemini / Groq / Ollama kapan saja\n```\n\n*Catatan: Ini mode uji coba offline (bukan API key sungguhan).*"
            ,
            req.user_message.chars().take(120).collect::<String>()
        )
    }
}

#[async_trait]
impl AiProvider for DemoProvider {
    fn id(&self) -> &str {
        &self.id
    }

    async fn test_connection(&self) -> Result<String, AiError> {
        Ok(format!(
            "Demo Sandbox siap ({} — offline, tanpa API key)",
            self.model
        ))
    }

    async fn stream_chat(
        &self,
        req: ChatRequest,
        on_chunk: ChunkCallback,
    ) -> Result<String, AiError> {
        let full = self.build_response(&req);
        let mut emitted = String::new();
        // Stream cleanly in small word chunks so users experience live Markdown streaming.
        for chunk in full.split_inclusive(' ') {
            emitted.push_str(chunk);
            on_chunk(chunk.to_string());
            tokio::time::sleep(Duration::from_millis(18)).await;
        }
        Ok(emitted)
    }
}
