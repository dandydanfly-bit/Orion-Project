# System Architecture — Orion

Dokumen ini merancang arsitektur teknis **Orion** agar memenuhi dua syarat utama: **sangat hemat RAM/CPU saat berjalan di background** dan **mudah dikembangkan secara bertahap oleh developer yang sedang belajar Rust**.

---

## 1. Pilihan Tech Stack

| Lapisan | Teknologi | Alasan Pemilihan |
| :--- | :--- | :--- |
| **Desktop Framework** | **Tauri v2** | Memakai WebView bawaan OS (WebView2 di Windows, WebKit di macOS)—tidak membundel Chromium seperti Electron sehingga RAM idle bisa ditekan di kisaran **30–60 MB**. |
| **Backend / Core Engine** | **Rust** | Eksekusi *native*, manajemen memori tanpa *Garbage Collector*, sangat cepat untuk *screen capture*, *pixel diff*, *global hotkey*, audio stream, dan enkripsi API Key. |
| **Frontend UI** | **TypeScript + Vite + React (atau Svelte)** + Tailwind CSS | Cepat untuk membangun UI minimalis ala macOS (*glassmorphism*, animasi *hello*, *Floating Pill*, *Markdown rendering*). |
| **Database Lokal** | **SQLite** (`rusqlite` / `tauri-plugin-sql`) | Ringan, satu file lokal, tanpa server database, untuk menyimpan riwayat chat singkat & preferensi pengguna. |
| **Secret Storage** | **OS Keychain** (`keyring` crate) | Menyimpan API Key dengan aman di Windows Credential Manager / macOS Keychain. |
| **Local AI / STT (Opsional)** | **`whisper-rs`** (`whisper.cpp` binding) atau **Python Sidecar** | Untuk STT 4 bahasa (`id`, `en`, `zh`, `tl`) dan *Wake Word* secara lokal. Dimulai dari API STT dulu di v0.2, lalu *local-first* di v0.3+. |

---

## 2. Diagram Arsitektur Keseluruhan

```mermaid
flowchart TD
    subgraph UI["Frontend Webview (Lazy / Minimalis)"]
        W1["Welcome 'hello' Window (Destroyed after 3s)"]
        W2["Status Dot Window (Tiny, Always-on-Top)"]
        W3["Floating Pill Window (Hidden until Alt+Space)"]
        W4["Settings Window (Created on Demand)"]
        W5["AI Cursor Overlay Window (Transparent, Click-Through, No React)"]
    end

    subgraph CORE["Rust Core Engine (Tauri v2 Backend)"]
        IPC["Tauri IPC Commands & Event Bus"]
        TRAY["System Tray & Global Shortcuts"]
        SCREEN["Screen Watcher (xcap + Pixel Diff + Smart Debounce)"]
        PRIV["Auto-Privacy Protect (Window Guard + Local PII Regex)"]
        AUDIO["Audio Engine (cpal + Local VAD + STT 4 Bahasa)"]
        PRO["Proactive Engine (Cooldown + Snooze State Machine)"]
        ROUTER["BYOK AI Router (reqwest + Streaming SSE)"]
        STORE["SQLite + OS Keychain"]
    end

    subgraph EXT["AI Providers (User's Choice)"]
        CLOUD["Cloud APIs (Gemini, OpenAI, Claude, Groq, OpenRouter)"]
        LOCAL["Local AI (Ollama / LM Studio)"]
    end

    UI <--> IPC
    IPC <--> TRAY
    IPC <--> SCREEN
    IPC <--> AUDIO
    IPC <--> PRO
    IPC <--> ROUTER
    SCREEN --> PRIV --> PRO
    PRIV --> ROUTER
    AUDIO --> ROUTER
    ROUTER --> STORE
    ROUTER <--> CLOUD
    ROUTER <--> LOCAL
```

---

## 3. Pipeline Utama: Smart Screen Awareness (Hemat RAM & Hemat Token)

Agar Orion bisa memantau layar tiap **0,5–1 detik** tanpa membebani laptop maupun menghabiskan kuota API, alurnya dirancang seperti ini:

```mermaid
flowchart LR
    A["Timer Loop (500–1000ms)"] --> B{"Snooze / Paused?"}
    B -- Ya --> Z["Skip (0% kerja)"]
    B -- Tidak --> C["Cek Active Window & Auto-Privacy"]
    C -- Sensitif & ON --> Z
    C -- Aman --> D["Capture ke RAM (xcap) & Downscale (320px)"]
    D --> E["Hitung Pixel/Hash Diff vs Frame Sebelumnya"]
    E -- "Perubahan < 3%" --> Z
    E -- "Perubahan >= 3%" --> F["Reset Debounce Timer (1.8 detik)"]
    F -- "User masih mengetik/gerak" --> F
    F -- "User berhenti sejenak" --> G["Capture 1 Frame Bersih (WebP/JPEG <= 1280px)"]
    G --> H["Status Dot: Kedip Putih"]
    H --> I["Local Redaction -> Kirim ke Context Buffer / AI"]
```

### Mengapa Pipeline Ini Sangat Efisien?
1. **Perbandingan pakai resolusi kecil (320px):** Menghitung selisih piksel pada gambar 320×180 hanya butuh < 2 milidetik dan hampir 0 RAM.
2. **Debounce mencegah spam:** Mengetik 1 paragraf selama 15 detik hanya memicu **1 kali** pemrosesan di akhir jeda, bukan 30 kali.
3. **Kompresi adaptif:** Gambar yang dikirim ke Vision API di-resize maksimal lebar `1280px` dan dikompresi WebP/JPEG kualitas ~75% (ukuran ~60–120 KB saja, jauh lebih kecil dan hemat token dibanding PNG 1080p/4K yang bisa 3–5 MB).

---

## 4. Strategi Optimasi RAM (Low-RAM Engineering Rules)

Untuk menjaga RAM tetap di bawah **60 MB saat idle** dan **≤ 130 MB saat aktif**:

1. **Multi-Window Lifecycle Management:**
   - **Welcome `"hello"` Window:** Begitu animasi selesai (~3 detik), panggil `window.close()` / **destroy total** (jangan cuma di-hide!) supaya memori WebView-nya langsung dikembalikan ke OS.
   - **Settings Window:** Hanya dibuat (*lazy create*) saat pengguna klik *Settings*, dan langsung di-destroy saat ditutup.
   - **Status Dot Window:** Ukurannya sangat kecil (misal 40×24 px), memakai HTML/CSS super murni tanpa library berat.
   - **Floating Pill Window:** Di-hide saat tidak dipakai (agar muncul < 150ms saat shortcut ditekan), dengan DOM riwayat chat dibatasi maksimal N pesan terakhir.
2. **Zero Image Retention:** Gunakan satu *ring buffer* kecil di Rust (misal simpan maksimal 1 *frame* terakhir di RAM, timpa buffer yang sama alih-alih mengalokasikan ulang terus-menerus).
3. **Release Build Optimization (`Cargo.toml`):**
   ```toml
   [profile.release]
   panic = "abort"
   codegen-units = 1
   lto = true
   opt-level = "s"   # Optimasi ukuran binary & efisiensi memori
   strip = true
   ```

---

## 5. Rekomendasi Crate Rust Utama

| Kebutuhan | Crate Rust Rekomendasi | Catatan |
| :--- | :--- | :--- |
| Framework Desktop | `tauri` (v2) | Plus plugin resmi: `tauri-plugin-global-shortcut`, `tauri-plugin-autostart`, `tauri-plugin-notification` |
| Screen Capture | `xcap` | Cross-platform (Windows/macOS/Linux), cepat, langsung menghasilkan buffer gambar di RAM |
| Image Processing | `image` | Untuk downscale, hitung pixel diff, kompresi WebP/JPEG, dan blur area PII |
| Active Window Info | `active-win-pos-rs` | Mendeteksi nama aplikasi & judul jendela aktif untuk *Auto-Privacy Protect* |
| Audio Capture | `cpal` | Akses mikrofon lintas platform berlatensi rendah |
| HTTP & Streaming AI | `reqwest` + `tokio` | Async HTTP client untuk memanggil API AI dengan dukungan SSE *streaming* |
| Secret Storage | `keyring` | Penyimpanan API Key aman di OS Keychain / Credential Manager |
| Regex PII Redaction | `regex` | Pemindaian lokal nomor rekening, OTP, API key, dll. |

---

## 6. Rencana Struktur Folder Proyek (Saat Mulai Ngoding)

```text
orion/
├── docs/                       # Dokumentasi PRD, Arsitektur, UI/UX, Roadmap
├── src/                        # Frontend (TypeScript + Minimalist UI)
│   ├── windows/
│   │   ├── hello/              # Animasi sambutan 'hello'
│   │   ├── status-dot/         # Titik indikator Dynamic Island (kuning/putih/merah)
│   │   ├── pill/               # Floating Pill + Drag & Drop + Markdown Response
│   │   └── settings/           # Pengaturan BYOK, Privacy, Shortcut, Bahasa
│   ├── styles/                 # Design tokens macOS (glassmorphism, colors)
│   └── lib/                    # IPC wrapper ke Rust backend
├── src-tauri/                  # Backend Rust (Tauri v2)
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── main.rs             # Entry point
│       ├── lib.rs              # Setup Tauri, Tray, Global Shortcuts
│       ├── state.rs            # AppState (Status, Snooze timer, Privacy toggle)
│       ├── screen/             # xcap capture, pixel diff, smart debounce
│       ├── privacy/            # Active window guard & local PII redaction
│       ├── audio/              # Mic capture, VAD, STT 4 bahasa (id, en, zh, tl)
│       ├── ai/                 # Trait AiProvider, Gemini, OpenAI, Claude, Ollama
│       ├── proactive/          # Deteksi momen bantuan & cooldown engine
│       └── storage/            # OS Keychain & SQLite
└── README.md
```
