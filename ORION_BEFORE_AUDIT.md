# LAPORAN 1 — ORION_BEFORE_AUDIT.md

**Tanggal Audit Baseline:** 2026-12-29  
**Commit Baseline:** `23642fd` (`main`)  
**Lingkungan Pengujian:** Windows (`x86_64-pc-windows-msvc`), Rust `1.101.0`, Tauri v2, Vite `6.4.6`, React `19.0.0`, TypeScript `5.7.2`, Tailwind CSS `v4`  
**Peran Audit:** Senior Software Engineer, QA Engineer, Security Engineer, Application Tester

---

## 1. Kondisi Awal Aplikasi ORION

ORION adalah aplikasi desktop AI companion berbasis **Tauri v2 (Rust + React/TypeScript)** yang terdiri dari **7 window WebView2**:
1. `hello` — intro animasi SVG cursive saat startup (auto-destroy setelah selesai)
2. `status-dot` — indikator status kecil di tepi atas layar + Quick Menu popover
3. `pill` — floating command & chat bar (`Double-tap Ctrl` / shortcut global) + drag-and-drop file/gambar + voice STT/TTS + riwayat SQLite
4. `settings` — 4 tab konfigurasi (General, AI Providers BYOK & Local Discovery, Screen & Voice, Privacy & Snooze)
5. `onboarding` — wizard setup 3 langkah (lazy window)
6. `toast` — notifikasi proaktif non-focus-stealing dengan countdown 7 detik
7. `ai-cursor` — overlay click-through Multi-Cursor Swarm (`1–10` agen)

---

## 2. Hasil Pengujian Awal (Baseline)

| Pemeriksaan | Perintah | Hasil Awal |
| --- | --- | --- |
| Dependency Security Scan (JS) | `npm audit --json` | `0` vulnerabilities (`low=0, moderate=0, high=0, critical=0`) |
| Typecheck & Production Build | `npm run build` | Lulus (`0` TS error, `55` modul, `1.84s`) |
| Rust Unit Tests | `cargo test --lib` | `26 passed; 0 failed` (`2.36s`) |
| Rust Linter | `cargo clippy --all-targets -- -D warnings` | `0` warnings |
| Release Binary | `cargo build --release` | `src-tauri/target/release/orion.exe` (`7.44 MB`) |
| IPC Contract Cross-Check | `src/lib/ipc.ts` vs `src-tauri/src/lib.rs` | `53 / 53` cocok |
| Frontend XSS Static Check | `dangerouslySetInnerHTML`, `innerHTML`, `eval(`, `new Function` | `0` temuan |
| Live Selftest (`ORION_SELFTEST_CYCLES=5`) | Debug `orion.exe` + Vite `:1420` | `5/5` siklus lulus (`settings_ok=true`, `onboarding_ok=true`, `pill_ok=true`, `cursors=10`) |

---

## 3. Daftar Seluruh Masalah yang Ditemukan (Sebelum Perbaikan)

Meskipun build dan pengujian dasar lulus, audit keamanan, stabilitas, dan kompatibilitas mendalam menemukan **7 masalah nyata** yang perlu diperbaiki:

### [SEC-01] Severity: HIGH — Content Security Policy (`csp`) Dinonaktifkan (`null`)
- **Lokasi:** `src-tauri/tauri.conf.json` (`app.security.csp: null`)
- **Dampak:** Semua 7 WebView tidak memiliki batasan CSP. Jika terjadi injeksi markup atau pemuatan aset tak terduga, WebView mengizinkan eksekusi skrip/resource eksternal tanpa batas.

### [SEC-02] Severity: MEDIUM — HTTP Client AI Mengikuti Redirect Otomatis (Potensi Redirect-SSRF)
- **Lokasi:** `src-tauri/src/ai/mod.rs` (`build_http_client`)
- **Dampak:** `reqwest::Client` secara default mengikuti hingga 10 HTTP redirect. Custom provider berbahaya bisa mengarahkan request `https://` ke host internal (`http://127.0.0.1:...`) atau endpoint tidak terpercaya.

### [STAB-01] Severity: MEDIUM — Buffer SSE Tidak Dibatasi pada Streaming AI (Potensi OOM)
- **Lokasi:** `src-tauri/src/ai/gemini.rs`, `src-tauri/src/ai/openai_compat.rs`, `src-tauri/src/ai/anthropic.rs`
- **Dampak:** `buffer: Vec<u8>` tumbuh tanpa batas apabila endpoint mengirim stream panjang tanpa karakter `\n`, dan pada `gemini.rs` / `openai_compat.rs` frame SSE non-JSON (keepalive/ping provider) dapat memutus stream secara prematur.

### [PRIV-01] Severity: MEDIUM — Frame Layar di RAM Tidak Langsung Dihapus Saat Snooze / Privacy Pause
- **Lokasi:** `src-tauri/src/screen/watcher.rs` (`spawn_screen_watcher`)
- **Dampak:** Ketika pengguna menyalakan Snooze, mematikan Screen Awareness, atau membuka jendela sensitif (`privacy_guard_paused = true`), frame terakhir di `state.last_screen_frame` tetap bertahan di RAM hingga tertimpa ulang. Selain itu `capture_primary_rgba()` memanggil `Monitor::all()` dua kali saat fallback.

### [PRIV-02] Severity: MEDIUM — Race Condition Proactive Offer Setelah Async Fast-Model Call
- **Lokasi:** `src-tauri/src/proactive/mod.rs` (`spawn_proactive_and_recovery_loop`)
- **Dampak:** Setelah `refine_offer_with_fast_model` menunggu hingga 6 detik, loop langsung memancarkan `EVENT_PROACTIVE_OFFER` dan menampilkan `toast` tanpa mengecek ulang apakah pengguna baru saja mengaktifkan Snooze atau berpindah ke jendela sensitif. Selain itu interval tidak menggunakan `MissedTickBehavior::Skip` (berisiko burst setelah laptop bangun dari sleep).

### [COMPAT-01] Severity: MEDIUM — Audio Recorder Hanya Mendukung `F32` & `I16` + Risiko Hang Tanpa Timeout
- **Lokasi:** `src-tauri/src/audio/mod.rs` (`AudioRecorder::start`, `AudioRecorder::stop`)
- **Dampak:** Perangkat mikrofon Windows/USB tertentu yang mengekspos `SampleFormat::U16` atau `SampleFormat::I32` ditolak (`Format audio belum didukung`). Selain itu `ready_rx.recv()` dan `reply_rx.recv()` tanpa timeout dapat menahan mutex `active_tx` secara permanen jika driver audio OS hang.

### [UX-01] Severity: MEDIUM — Console Flash Windows & Unbounded Directory Walk pada Local AI Discovery
- **Lokasi:** `src-tauri/src/system/mod.rs` (`detect_gpu_name`, `count_ollama_manifest_models`, `scan_lmstudio_gguf_models`)
- **Dampak:**
  1. `Command::new("powershell")` pada binary GUI Windows (`orion.exe`) dipanggil tanpa `CREATE_NO_WINDOW` (`0x08000000`), menyebabkan kilatan jendela terminal hitam saat deteksi GPU pertama kali berjalan.
  2. Fungsi rekursif `walk` / `walk_gguf` tidak memiliki batas kedalaman maupun jumlah item (berisiko stack overflow / hang pada symlink loop).

### [QA-01] Severity: LOW — Belum Ada Integration Test HTTP Nyata untuk Adaptor AI & Error Status
- **Lokasi:** `src-tauri/src/ai/`
- **Dampak:** Pengujian awal baru menguji helper SSE & validasi URL secara unit; belum ada integration test yang menjalankan request HTTP nyata ke server loopback lokal untuk memverifikasi `test_connection`, `stream_chat` SSE, serta penanganan error `401`, `429`, dan `500` untuk `OpenAiCompatProvider`, `GeminiProvider`, dan `AnthropicProvider`.

---

## 4. Ringkasan Kesiapan Sebelum Perbaikan

- **Core functionality:** Berjalan, build bersih, namun memiliki 7 celah nyata di keamanan CSP/redirect, privasi RAM/proactive race, stabilitas streaming/audio, UX Windows console flash, serta cakupan integration testing.
- **Tindakan berikutnya:** Perbaiki seluruh 7 temuan di atas secara langsung, tambahkan integration test HTTP loopback nyata, jalankan kembali seluruh rangkaian pengujian (build, unit, integration, Clippy, release build, live dev & release startup/shutdown), lalu dokumentasikan hasilnya di `ORION_AFTER_AUDIT.md`.
