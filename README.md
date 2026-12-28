# Orion — Personal OS-Level AI Companion

> **Ringan di RAM. Minimalis ala macOS. Melihat layar, mendengar suara, dan berkolaborasi langsung bersamamu tanpa perlu bolak-balik buka browser.**

Orion adalah aplikasi desktop (*background-first*) berbasis **Tauri v2 (Rust + TypeScript)** yang bertindak sebagai *co-pilot* pribadi di dalam komputer. Berbeda dengan agen otonom yang bekerja sendiri di belakang layar, Orion dirancang untuk **berkolaborasi secara real-time** bersama pengguna—memahami konteks layar secara hemat token, mendengarkan perintah suara multibahasa (ID, EN, ZH, TL), dan menggunakan **API Key milik pengguna sendiri (BYOK)**.

---

## Fitur Utama

- **Welcome Animation (`hello`):** Animasi sambutan elegan ala macOS saat pertama kali dijalankan, lalu masuk diam-diam ke *System Tray*.
- **Floating Pill (`Double-Ctrl` / `Ctrl + Space`):** Kotak kapsul minimalis yang muncul di atas aplikasi apa pun untuk bertanya cepat, perintah suara, atau *drag-and-drop* file/gambar.
- **Status Dot (Dynamic Island / Traffic Light):** Titik indikator super kecil di tepi/atas tengah layar untuk transparansi penuh (⚪ Capture, 🟡 Standby, 🔴 Offline/Error, 🔵 Listening/Thinking).
- **Smart Screen Awareness:** Pemantauan lokal tiap 0,5–1 detik di RAM dengan *Pixel Diff* + *Smart Debounce* agar AI tetap paham konteks tanpa membakar kuota API.
- **Multilingual Voice:** Deteksi suara fokus pada 4 bahasa (**Indonesia, Inggris, Mandarin, Tagalog**) dengan *local VAD* / *Wake Word* atau *Push-to-Talk*.
- **Proactive Pair-Mode + Snooze:** Menawarkan bantuan secara sopan saat mendeteksi error/kebuntuan, dilengkapi tombol *Snooze* (5m, 15m, 30m, 1j, 2j).
- **Auto-Privacy Protect:** Penyensoran lokal (*local redaction*) untuk data sensitif (nomor rekening, OTP, nomor telepon, chat pribadi) yang bisa di-toggle 1-klik kapan saja.
- **BYOK (Bring Your Own Key):** Bebas pakai API gratis, berbayar, maupun model lokal (Gemini, OpenAI, Anthropic, Groq, OpenRouter, Ollama).

---

## Struktur Dokumentasi Proyek

Seluruh dokumen perencanaan dan arsitektur Orion tersimpan rapi di folder `docs/`:

| Dokumen | Isi & Tujuan |
| :--- | :--- |
| [`docs/PRD.md`](docs/PRD.md) | **Product Requirements Document** — Visi produk, daftar fitur lengkap (FR/NFR), anggaran RAM/CPU, *user flows*, dan batasan ruang lingkup. |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | **System Architecture** — Arsitektur Tauri v2 (Rust + Webview + Optional Sidecar), pipeline *Smart Debounce*, struktur folder kode, dan optimasi memori. |
| [`docs/UI_UX_SPEC.md`](docs/UI_UX_SPEC.md) | **Design System & UI/UX Spec** — Panduan visual minimalis ala macOS (*glassmorphism*, warna, tipografi, animasi *hello*, *Floating Pill*, *Status Dot*). |
| [`docs/SECURITY_PRIVACY.md`](docs/SECURITY_PRIVACY.md) | **Privacy & Security Spec** — Mekanisme *Auto-Privacy Protect*, penyensoran PII lokal, penyimpanan API Key di OS Keychain, dan izin sistem. |
| [`docs/API_PROVIDERS.md`](docs/API_PROVIDERS.md) | **BYOK & Model Routing Spec** — Abstraksi *provider* AI, dukungan multimodal, strategi hemat token, dan konfigurasi *fallback*. |
| [`docs/ROADMAP.md`](docs/ROADMAP.md) | **Development Roadmap & Learning Guide** — Rencana rilis `v0.1` → `v2.x` plus panduan belajar Rust/Tauri bertahap yang langsung nyambung ke fitur Orion. |

---

## Target Performa (Low-RAM Budget)

| Kondisi | Target RAM | Target CPU |
| :--- | :--- | :--- |
| Idle / Standby di Background | **≤ 60 MB** | **< 1%** |
| Aktif memantau layar (*local diff*) | **≤ 90 MB** | **< 3%** |
| Floating Pill terbuka + Render Jawaban | **≤ 130 MB** | **< 5%** |

---

## Persiapan Sebelum Mulai Ngoding

1. Install **Rust** (`rustup`): https://rustup.rs/
2. Install **Node.js (LTS)**: https://nodejs.org/
3. Install **Visual Studio C++ Build Tools** (khusus Windows, diperlukan oleh Rust & Tauri).
4. Baca [`docs/ROADMAP.md`](docs/ROADMAP.md) mulai dari **Fase 0** untuk panduan belajar Rust + setup Tauri pertama kali.

---

*Dibuat sebagai cetak biru resmi proyek **Orion**.*
