# BYOK & AI Providers Specification — Orion

Salah satu kekuatan utama **Orion** adalah **BYOK (*Bring Your Own Key*)**: pengguna bebas memilih penyedia AI yang gratis, berbayar, maupun berjalan 100% lokal di laptop sendiri tanpa terkunci pada satu vendor.

---

## 1. Provider yang Didukung

| Provider | Tipe | Multimodal (Gambar) | Cocok Untuk |
| :--- | :--- | :--- | :--- |
| **Google Gemini API** | Cloud (Ada Free Tier) | Ya (Native Image & Audio) | Pemula / Gratis, analisis *screenshot* cepat (`gemini-2.5-flash` / terbaru) |
| **OpenAI-Compatible** | Cloud (OpenAI, Groq, OpenRouter, DeepSeek) | Tergantung model | Fleksibilitas tinggi—satu adaptor bisa dipakai untuk puluhan penyedia API |
| **Anthropic Claude** | Cloud (Berbayar) | Ya | Kolaborasi ngoding (*Pair-Mode*) dan penalaran kode mendalam |
| **Ollama / LM Studio** | **Lokal (100% Gratis & Offline)** | Ya (misal LLaVA / Qwen-VL) | Privasi maksimal & tanpa biaya token sama sekali |

---

## 2. Abstraksi Unified Trait di Rust

Agar penambahan provider baru di patch `1.x` / `2.x` sangat mudah, seluruh provider diimplementasikan di balik satu *trait* Rust yang seragam (`src-tauri/src/ai/mod.rs`):

```rust
pub struct Attachment {
    pub mime_type: String,   // "image/webp", "application/pdf", "text/plain"
    pub data_base64: String, // Atau teks yang sudah diekstrak
}

pub struct ChatRequest {
    pub system_prompt: String,
    pub user_message: String,
    pub screen_context: Option<Attachment>,
    pub dropped_files: Vec<Attachment>,
    pub history: Vec<ChatMessage>,
}

#[async_trait]
pub trait AiProvider: Send + Sync {
    fn id(&self) -> &'static str;
    async fn test_connection(&self) -> Result<(), AiError>;
    async fn stream_chat(
        &self,
        req: ChatRequest,
        on_chunk: Box<dyn Fn(String) + Send>,
    ) -> Result<String, AiError>;
}
```

### Keuntungan Desain Ini
- Frontend (*Floating Pill*) tidak peduli apakah pengguna memakai Gemini, OpenAI, Claude, atau Ollama—semuanya mengirim *stream* teks lewat event Tauri yang sama (`orion://ai-chunk`).
- Error jaringan atau *rate limit* (`429 Too Many Requests`, `401 Unauthorized`, timeout) dipetakan ke enum `AiError` yang otomatis mengubah **Status Dot** menjadi **Merah** dan menampilkan pesan yang jelas kepada pengguna.

---

## 3. Strategi Dual-Model Routing (Hemat Biaya API)

Pengguna dapat mengonfigurasi hingga **2 slot model** di Settings:
1. **Fast / Watcher Model (Opsional):** Model super cepat & murah/gratis (contoh: Gemini Flash, Groq Llama, atau Ollama lokal) khusus untuk:
   - Meringkas konteks layar saat *Smart Debounce* terpicu.
   - Menilai apakah pengguna tampak sedang *stuck* (Proactive Pair-Mode).
2. **Primary / Chat Model:** Model utama pilihan pengguna yang dipakai saat pengguna membuka *Floating Pill* dan bertanya langsung.

> *Catatan:* Jika pengguna hanya mengisi 1 API Key, kedua slot otomatis menggunakan model yang sama agar onboarding tetap simpel.

---

## 4. Strategi Speech-to-Text (STT) 4 Bahasa (`id`, `en`, `zh`, `tl`)

Untuk menjaga fleksibilitas BYOK sekaligus akurasi pada 4 bahasa target (**Indonesia, Inggris, Mandarin, Tagalog**):

1. **Opsi Cloud STT (Sangat Ringan di RAM — Rekomendasi v0.2):**
   - Menggunakan endpoint Whisper API (misal **Groq Whisper** yang sangat cepat dan punya *free tier*, atau OpenAI Whisper API, atau langsung audio input ke Gemini).
   - Kirim *prompt hint* bahasa agar model memprioritaskan 4 bahasa target (`id, en, zh, tl`).
2. **Opsi Local STT (Offline — Patch v0.3+):**
   - Menggunakan `whisper.cpp` (model `whisper-small` atau `whisper-base` terkuantisasi) yang hanya dimuat saat fitur *Local STT* diaktifkan pengguna, sehingga tidak membebani RAM bagi pengguna yang memilih Cloud STT.

---

## 5. Manajemen Kuota & Penghematan Token

Untuk melindungi pengguna yang memakai API *free tier* atau berbayar:
- **Resolusi Gambar Adaptif:** *Screenshot* otomatis di-scale ke lebar maks `1280px` (WebP/JPEG) sebelum dikirim.
- **Rolling Context Window:** Riwayat percakapan di *Floating Pill* dibatasi (misal 6–10 giliran terakhir) dengan tombol `New Chat` 1-klik.
- **Token Usage Indicator (Patch 1.x):** Menampilkan estimasi jumlah *request* harian di Settings agar pengguna bisa memantau pemakaian kuota API-nya sendiri.
