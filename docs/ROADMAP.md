# Development Roadmap & Rust Learning Guide — Orion

Dokumen ini membagi pembangunan **Orion** menjadi fase-fase kecil yang realistis untuk dikerjakan sambil belajar **Rust** (dan opsional **Python**) di waktu libur semester, dilanjutkan dengan rencana patch `1.x` dan `2.x`.

---

## Fase 0: Persiapan & Belajar Dasar Rust (Target: 5–7 Hari)

Jangan langsung loncat ke Tauri sebelum nyaman dengan sintaks dasar Rust. Gunakan checklist ini:

- [ ] Install `rustup` (Rust + Cargo), Node.js LTS, dan VS Code + ekstensi `rust-analyzer`.
- [ ] Pelajari **The Rust Book** Bab 1–10 (atau latihan interaktif **Rustlings**):
  - [ ] Variabel, tipe data, fungsi, control flow (`if`, `match`, `loop`)
  - [ ] **Ownership, Borrowing (`&T`, `&mut T`), dan Lifetimes dasar** *(paling penting di Rust!)*
  - [ ] `struct`, `enum`, dan `impl`
  - [ ] Error handling dengan `Option<T>` dan `Result<T, E>` (operator `?`)
  - [ ] Dasar `async / await` dengan `tokio` (cukup tahu cara pakai `async fn` dan `.await`)
- [ ] **Mini Latihan:** Buat 1 program CLI kecil dengan `reqwest` + `serde_json` untuk mengirim 1 pertanyaan ke Gemini API / Ollama dan mencetak jawabannya di terminal. *(Kalau ini sudah jalan, kamu 100% siap masuk ke Tauri!)*

---

## Fase 1: Orion v0.1 — "The Shell & The Pill" (MVP Pertama)
*Target: Orion sudah punya wujud nyata di laptop, ringan di RAM, dan bisa menggantikan buka web AI untuk tanya teks & gambar.*

- [ ] Inisialisasi proyek Tauri v2 (`npm create tauri-app@latest`).
- [ ] Implementasi **Welcome `"hello"` Splash Window** (animasi SVG + auto-destroy setelah 3 detik).
- [ ] Implementasi **System Tray** dengan menu dasar (*Open Pill*, *Settings*, *Quit*).
- [ ] Implementasi **Global Shortcut** (`Ctrl + Space`, lalu tambah dukungan `Double-Ctrl`) untuk toggle **Floating Pill**.
- [ ] Implementasi **Status Dot** minimalis di atas tengah layar (kuning standby / merah offline / biru thinking).
- [ ] Implementasi **Settings BYOK** + penyimpanan API Key aman via `keyring` (mulai dari 2 provider: **Gemini API** & **OpenAI-compatible / Ollama**).
- [ ] Implementasi **Chat Streaming + Drag & Drop file/gambar** di *Floating Pill* dengan *Markdown rendering*.
- [ ] Cek benchmark RAM di Task Manager (pastikan idle ≤ 60 MB).

---

## Fase 2: Orion v0.2 — "Eyes & Privacy" (Smart Screen Awareness)
*Target: Orion mulai bisa melihat layar secara hemat token dan aman.*

- [ ] Modul `screen/` di Rust menggunakan `xcap` untuk *local RAM capture* (tiap 0,5–1 detik).
- [ ] Implementasi **Pixel Diff (downscale 320px)** + **Smart Debounce** (proses setelah jeda ketik ~1,8 detik).
- [ ] Hubungkan *capture event* ke animasi **kedip putih** pada *Status Dot*.
- [ ] Implementasi **Auto-Privacy Protect**:
  - [ ] *Active Window Guard* (`active-win-pos-rs`) untuk mendeteksi aplikasi sensitif.
  - [ ] *Local PII Regex Redaction* (API key, OTP, nomor rekening, nomor HP).
  - [ ] Toggle 1-klik di *Status Dot* + opsi *"Izinkan 5 menit"* (untuk kasus WhatsApp, dll.).
- [ ] Tombol *Auto-Attach Screen Context* di *Floating Pill*.

---

## Fase 3: Orion v0.3 — "Ears & Pair-Mode" (Voice 4 Bahasa + Proaktif)
*Target: Orion bisa diajak ngobrol lewat suara dan menawarkan bantuan secara sopan.*

- [ ] Modul `audio/` di Rust (`cpal`) untuk menangkap audio mikrofon.
- [ ] Implementasi **Push-to-Talk** di *Floating Pill* -> kirim ke STT 4 bahasa (`id`, `en`, `zh`, `tl`) via Groq/OpenAI Whisper API atau Gemini Audio.
- [ ] Implementasi **Proactive Pair-Mode Toast** (non-focus-stealing) saat mendeteksi error/kebuntuan.
- [ ] Implementasi **Snooze / Do Not Disturb** (`5m`, `15m`, `30m`, `1j`, `2j`) + *anti-Clippy cooldown*.

---

## Fase 4: Orion v1.0 — "Polish & Daily Driver"
*Target: Stabil dipakai harian selama berjam-jam.*

- [ ] Tambahkan *Onboarding Wizard* 3 langkah untuk pengguna baru.
- [ ] Tambahkan *Dual-Model Routing* (Fast Watcher Model + Primary Chat Model).
- [ ] Tambahkan *Auto-Start on OS Boot* (`tauri-plugin-autostart`).
- [ ] Tambahkan *Error Recovery* otomatis (offline detection -> Status Dot merah -> auto-reconnect).
- [ ] Build installer produksi (`msi` / `nsis` untuk Windows, `dmg` untuk macOS) dengan ukuran < 25 MB.

---

## Rencana Patch Masa Depan (`v1.x` & `v2.x`)

- [x] **Tahap 7 (`v2.0` — Multi-Cursor Swarm & System/Local AI Auto-Discovery):**
  - Dukungan **1–10 kursor AI serentak** (`Orion`, `Scout`, `Docs`, `Review`, `Debug`, `Design`, `Perf`, `Guard`, `Test`, `Synth`) dalam 1 overlay *click-through* hemat RAM.
  - Pembacaan otomatis spesifikasi komputer (**OS, CPU, RAM, Disk, GPU**) + **Local AI Auto-Discovery** (`Ollama`, `LM Studio`, `llama.cpp`, `Jan`, `vLLM`) dengan tombol 1-klik **Pakai Otak Ini** dan rekomendasi ukuran model.
  - Provider **Demo Sandbox (Offline)** bawaan untuk uji coba streaming Markdown, kode, TTS, dan SQLite tanpa API key.
- **Patch `v1.1` (Always-On Local Voice):** Integrasi *Local VAD* + *Wake Word* ("Hey Orion") dan opsi *Local Whisper (`whisper.cpp`)* sepenuhnya offline.
- **Patch `v1.2` (Visual PII Blur):** OCR lokal + *auto-blur* kotak piksel sensitif pada gambar sebelum dikirim ke cloud.
- **Patch `v2.1` (Deep IDE & Workspace Pair-Mode):** Integrasi opsional ke file proyek aktif (baca log error terminal/kode dengan izin pengguna untuk kolaborasi coding yang lebih dalam).
