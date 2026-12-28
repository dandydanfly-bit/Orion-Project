# UI/UX Design Specification — Orion (macOS Minimalist)

Desain **Orion** menganut prinsip **"Tenang, Transparan, dan Tidak Mengganggu"**—terinspirasi dari estetika macOS (Spotlight, Dynamic Island, dan layar sambutan *"hello"*). Setiap elemen visual hanya muncul saat dibutuhkan dan menghilang dengan halus saat selesai.

---

## 1. Design Tokens (Bahasa Visual)

### 1.1 Warna & Material (*Vibrancy / Glassmorphism*)
- **Mode Gelap (Default — Nyaman untuk Coding & Malam):**
  - Surface Glass: `rgba(28, 28, 30, 0.72)` dengan `backdrop-filter: blur(24px) saturate(180%)`
  - Hairline Border: `1px solid rgba(255, 255, 255, 0.12)`
  - Primary Text: `#F5F5F7`
  - Secondary Text: `#8E8E93`
  - Accent: `#0A84FF` (macOS System Blue)
- **Mode Terang (Otomatis ikuti OS Theme):**
  - Surface Glass: `rgba(245, 245, 247, 0.78)` dengan `backdrop-filter: blur(24px) saturate(180%)`
  - Hairline Border: `1px solid rgba(0, 0, 0, 0.08)`
  - Primary Text: `#1D1D1F`
  - Secondary Text: `#6E6E73`
  - Accent: `#007AFF`

### 1.2 Tipografi & Bentuk
- **Font Stack:** `-apple-system, BlinkMacSystemFont, "SF Pro Display", "Segoe UI Variable", "Inter", sans-serif` (menggunakan font bawaan OS agar terasa *native* dan 0 KB beban download font).
- **Monospace (Blok Kode):** `"SF Mono", "Cascadia Code", "JetBrains Mono", monospace`.
- **Border Radius:**
  - *Floating Pill (Collapsed):* `9999px` (kapsul penuh)
  - *Floating Pill (Expanded):* `20px`
  - *Status Dot:* `9999px`
  - *Toast & Popover:* `14px`
- **Shadow:** Bayangan lembut berlapis (`0 12px 40px rgba(0, 0, 0, 0.35)`).

---

## 2. Spesifikasi 5 Komponen Utama UI

### 2.1 Welcome Screen (`"hello"`)
- **Bentuk:** Jendela *frameless* transparan di tengah layar (`420 × 220 px`), tanpa tombol tutup atau bingkai OS.
- **Animasi (~2,8 detik total):**
  1. `0.0s – 1.4s`: Garis kaligrafi SVG bertuliskan **"hello"** tergambar mulus (*stroke-dashoffset animation*) dengan gradien lembut putih–biru–ungu.
  2. `1.4s – 2.2s`: Subteks tipis *"Orion is ready."* muncul pelan di bawahnya.
  3. `2.2s – 2.8s`: Seluruh elemen mengecil halus (*scale 0.96 + fade out*) lalu jendela di-**destroy** (bebaskan RAM).

### 2.2 Status Dot (Dynamic Island / Traffic Light)
- **Posisi Default:** Atas tengah layar (jarak `8px` dari tepi atas), ukuran super mungil (`10 × 10 px` dalam kapsul kaca tipis `28 × 16 px`). Bisa dipindahkan ke pojok kanan/kiri atas di *Settings*.
- **State Visual:**
  | State | Warna | Animasi | Arti |
  | :--- | :--- | :--- | :--- |
  | **Standby** | 🟡 `#FFD60A` | *Soft breathing* (opacity `0.45 ↔ 1.0`, durasi 1.6s) | Memantau layar secara lokal |
  | **Capturing** | ⚪ `#FFFFFF` | *Crisp flash* 1x (300ms) lalu kembali ke Standby | Baru mengambil & memproses *screenshot* |
  | **Listening / Thinking** | 🔵 `#0A84FF` | *Smooth pulse* | Mendengarkan suara atau menunggu jawaban AI |
  | **Offline / Error** | 🔴 `#FF453A` | Nyala solid / kedip pelan tiap 3 detik | Koneksi terputus / API error |
  | **Snooze / Privacy Pause** | ⚫ `#636366` | Statis redup | Sedang *Snooze* atau *Auto-Privacy* aktif |
- **Interaksi Klik:** Klik 1x membuka *Quick Menu* mungil (`220px`):
  - Status saat ini + tombol **Buka Pill**
  - Toggle **Auto-Privacy Protect** (ON/OFF + *"Izinkan 5 menit"*)
  - **Snooze:** `5m` · `15m` · `30m` · `1j` · `2j`

### 2.3 Floating Pill (Quick Summon)
- **Ukuran Collapsed:** Lebar `580px`, tinggi `54px`, melayang di tengah-atas layar (20% dari atas, persis posisi Spotlight macOS).
- **Isi Baris Input:**
  - Kiri: Ikon orb Orion kecil (beranimasi saat AI berpikir) + indikator kecil *Screen Context Attached* (ikon mata mini yang bisa diklik ON/OFF).
  - Tengah: Input teks bersih (*placeholder:* `"Tanya Orion, atau geser file ke sini..."`).
  - Kanan: Tombol Mikrofon (Push-to-Talk / Voice) + tombol Lampirkan File.
- **Drag & Drop Zone:** Saat pengguna menyeret file/gambar ke atas *pill*, pinggiran *pill* menyala lembut biru (`accent glow`) dan menampilkan chip preview file yang dijatuhkan.
- **Expanded State (Jawaban AI):**
  - Saat jawaban mulai *streaming*, kotak di bawah *pill* memanjang mulus (maksimal tinggi `460px`, *scrollable*).
  - Mendukung Markdown, blok kode dengan tombol **Copy**, dan tombol kecil **New Chat** / **Close (`Esc`)**.

### 2.4 Proactive Pair-Mode Toast
- **Posisi:** Pojok kanan bawah (Windows) / kanan atas (macOS), lebar `320px`, *non-focus-stealing* (tidak mengganggu ketikan).
- **Tampilan:**
  - Baris 1: Ikon Orion + judul singkat (*"Butuh bantuan?"*) + tombol `×`.
  - Baris 2: 1–2 kalimat konteks spesifik (*"Error `E0382` di `main.rs` muncul beberapa kali. Mau dibahas bareng?"*).
  - Baris 3: Tombol aksi kecil: `[Bahas di Pill]` (biru) · `[Snooze 30m]` (abu transparan).
- **Auto-dismiss:** Menghilang otomatis setelah 7 detik jika tidak disentuh.

### 2.5 Settings Window (Minimalis ala macOS System Settings)
- Layout 2 kolom (*Sidebar* tipis di kiri `180px`, konten bersih di kanan):
  1. **General:** Auto-start, animasi *"hello"*, Tema (Auto/Dark/Light), posisi *Status Dot*, kustomisasi Shortcut.
  2. **AI Providers (BYOK):** Pilih Provider (Gemini, OpenAI-compatible, Claude, Ollama), input API Key (tersamar), *Test Connection*, opsi *Dual-Model Routing*.
  3. **Screen & Voice:** Interval *debounce*, pilihan 4 bahasa suara (`ID`, `EN`, `ZH`, `TL`), mode Mikrofon (*Push-to-Talk* / *Always-On Wake Word*).
  4. **Privacy & Snooze:** Toggle **Auto-Privacy Protect**, daftar aplikasi sensitif, dan aturan *Proactive Cooldown*.

### 2.6 AI Companion Cursor ("Multiplayer Co-op Cursor")
- **Bentuk:** Overlay transparan *fullscreen click-through* (`set_ignore_cursor_events(true)`), murni HTML/CSS/SVG tanpa React agar RAM nyaris 0 MB.
- **Visual:** Panah kursor minimalis berwarna aksen biru/ungu lembut (`#0A84FF` → `#B388FF`) dengan *name tag* kapsul kecil bertuliskan **`Orion`** di kanan-bawah ujung panah (persis estetika kursor multiplayer Figma/game co-op).
- **State Gerak & Animasi:**
  - **Idle:** Melayang tenang / parkir lembut di tepi layar saat tidak sedang menunjuk.
  - **Pointing / Highlight:** Bergerak mulus (*smooth spring/cubic-bezier*) ke koordinat target `(x, y)` sambil memancarkan cincin *pulse* tipis + tooltip mini 1 baris (misal *"Error di sini"*).
  - **Thinking / Listening:** Badge `Orion` berdenyut biru lembut mengikuti state suara/AI.
  - **Hidden:** Sembunyi total saat mode *Snooze* atau dinonaktifkan pengguna.
