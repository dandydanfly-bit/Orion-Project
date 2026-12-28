# Product Requirements Document (PRD): Orion

| Metadata | Detail |
| :--- | :--- |
| **Nama Produk** | **Orion** |
| **Jenis Produk** | Desktop Personal AI Companion (OS-Level Background App) |
| **Platform Target** | Windows 10/11 (Prioritas Utama), macOS & Linux (Cross-platform via Tauri v2) |
| **Versi Dokumen** | 1.0 (Master Blueprint) |
| **Bahasa Suara Target** | Bahasa Indonesia (`id`), Bahasa Inggris (`en`), Bahasa Mandarin (`zh`), Bahasa Tagalog (`tl`) |
| **Filosofi Desain** | Minimalis ala macOS, Ringan di RAM, Proaktif tapi Sopan, Privasi Transparan, BYOK |

---

## 1. Ringkasan Eksekutif & Visi Produk

### 1.1 Latar Belakang Masalah
1. **Friksi Bolak-Balik Browser (*Context Switching*):** Pengguna saat ini harus berpindah jendela, melakukan *screenshot*, *copy-paste* teks/error, dan mengunggah file ke tab web ChatGPT/Gemini setiap kali butuh bantuan.
2. **Agen Otonom Terlalu Pasif bagi Pengguna:** Alat seperti IDE agen otonom sering meminta pengguna menyerahkan satu folder penuh lalu menunggu diam hingga AI selesai bekerja—menghilangkan rasa kolaborasi dan kontrol.
3. **Aplikasi Desktop AI Terlalu Berat:** Banyak aplikasi desktop modern berbasis Electron memakan ratusan MB hingga >1 GB RAM hanya untuk berjalan di *background*.
4. **Ketergantungan Vendor (*Vendor Lock-in*):** Pengguna dipaksa berlangganan satu layanan AI tertentu, padahal banyak yang sudah punya API key sendiri (gratis, berbayar, atau model lokal).

### 1.2 Visi Orion
> **"Menghadirkan AI pribadi yang menyatu secara halus di dalam sistem operasi—melihat apa yang kamu lihat, mendengar apa yang kamu ucapkan, dan berpikir bareng di sebelahmu secara ringan tanpa membebani RAM."**

Orion bertindak sebagai **Navigator (*Co-pilot*)**, bukan Autopilot yang mengambil alih kendali. Pengguna tetap menjadi pengemudi (*driver*) saat ngoding, belajar, membaca dokumen, atau menyelesaikan pekerjaan sehari-hari.

---

## 2. Target Pengguna (*User Personas*)

1. **Mahasiswa / Developer Pemula–Menengah:** Sering ngoding di VS Code/IDE, membaca dokumentasi berbahasa Inggris, dan butuh teman diskusi *real-time* saat menemui error tanpa kehilangan fokus.
2. **Knowledge Worker / Pelajar Multibahasa:** Sering berpindah antara PDF, slide, browser, dan chat (WhatsApp/Discord) dalam bahasa Indonesia, Inggris, Mandarin, atau Tagalog.
3. **Power User Hemat Resource & Sadar Privasi:** Menggunakan laptop dengan RAM terbatas (8–16 GB), menginginkan kontrol penuh atas API Key (BYOK), dan menuntut indikator jelas kapan layar/mikrofon sedang dipantau.

---

## 3. Ruang Lingkup & Prinsip Desain Produk

### 3.1 Prinsip Utama (*Core Tenets*)
- **RAM-First Efficiency:** Tidak boleh ada *memory leak* atau proses berat yang aktif terus-menerus saat idle. Semua tampilan berat (seperti *Floating Pill* atau *Settings*) bersifat *lazy-loaded* / disembunyikan tanpa beban render berlebih.
- **Zero-Friction Summon:** Panggil AI dalam < 150ms dari aplikasi mana pun via shortcut.
- **Minimalis ala macOS:** Tipografi bersih, efek kaca transparan (*vibrancy/glassmorphism*), animasi halus, tidak ada tombol atau panel yang tidak perlu.
- **Transparansi Total:** Pengguna selalu tahu status Orion lewat *Status Dot* kecil di layar.

---

## 4. Kebutuhan Fungsional (*Functional Requirements*)

### 4.1 Startup & Lifecycle (`FR-01`)
- **`FR-01.1` Welcome Animation (`hello`):** Saat Orion pertama kali dijalankan (atau saat OS *startup* jika diaktifkan), muncul jendela transparan tanpa bingkai (*frameless*) menampilkan animasi teks/logo **"hello"** ala macOS selama ~2–3 detik, lalu memudar (*fade out*) dan masuk ke *System Tray*.
  - *Opsi Settings:* Pengguna bisa menyalakan/mematikan animasi *hello* saat *startup* harian (default: ON).
- **`FR-01.2` System Tray / Menu Bar:** Orion berjalan senyap di *background* dengan ikon minimalis di *System Tray*. Klik kanan memunculkan menu cepat:
  - Buka Floating Pill
  - Toggle Screen Awareness (ON/OFF)
  - Toggle Voice Listening (ON/OFF)
  - Toggle Auto-Privacy Protect (ON/OFF)
  - Snooze / Do Not Disturb (`5m`, `15m`, `30m`, `1j`, `2j`)
  - Settings
  - Quit Orion
- **`FR-01.3` Auto-Start on Boot:** Opsi di *Settings* untuk menjalankan Orion otomatis saat Windows/macOS dinyalakan.

### 4.2 Floating Pill / Quick Summon (`FR-02`)
- **`FR-02.1` Global Shortcut:** Pengguna bisa memanggil *Floating Pill* dari aplikasi mana pun (termasuk aplikasi *fullscreen* non-exclusive) menggunakan shortcut:
  - Default: **`Alt + Space`** (dapat dikustomisasi pengguna di Settings, termasuk opsi `Ctrl + Space` atau `Double-tap Ctrl`).
- **`FR-02.2` Input Multimodal pada Pill:**
  - Input teks cepat (tekan `Enter` untuk kirim, `Shift+Enter` untuk baris baru, `Esc` untuk tutup).
  - Tombol mikrofon (*Push-to-Talk* atau *toggle voice*).
  - **Drag & Drop:** Pengguna bisa menyeret file (gambar PNG/JPG/WebP, PDF, teks, kode sumber) langsung ke area *pill* untuk dianalisis AI.
  - **Auto-Attach Screen Context:** Opsi 1-klik (atau otomatis) untuk menyertakan konteks layar aktif saat *pill* dipanggil.
- **`FR-02.3` Panel Jawaban Minimalis:** Jawaban AI muncul meluas (*expand*) secara halus di bawah *pill* dengan dukungan *Markdown*, *syntax highlighting* untuk blok kode, dan tombol *Copy* 1-klik.

### 4.3 Indikator Status Layar / Status Dot (`FR-03`)
- **`FR-03.1` Posisi & Bentuk:** Titik/kapsul super kecil ala *Dynamic Island / macOS Traffic Light* di bagian atas tengah layar (atau dapat digeser ke pojok sesuai preferensi di Settings), bersifat *always-on-top*.
- **`FR-03.2` Kode Warna & Animasi Status:**
  - ⚪ **Kedip Putih (singkat ~300ms):** Orion baru saja mengambil & memproses *screenshot*.
  - 🟡 **Kuning (*soft breathing pulse* tiap ~1–2 detik):** Mode *Standby* aktif—sedang memantau perubahan layar secara lokal.
  - 🔴 **Merah (nyala solid atau kedip tiap 3 detik):** Koneksi internet terputus, API Key tidak valid, atau *rate limit* tercapai.
  - 🔵 **Biru/Ungu (*smooth wave/pulse*):** Mikrofon sedang aktif menangkap ucapan atau AI sedang berpikir (*generating*).
  - ⚫ **Mati / Abu-abu redup:** Mode *Paused* atau sedang dalam status *Snooze*.
- **`FR-03.3` Interaksi Cepat:** Mengklik *Status Dot* membuka *mini popover* untuk *Snooze*, *Toggle Auto-Privacy Protect*, atau langsung membuka *Floating Pill*.

### 4.4 Smart Screen Awareness (`FR-04`)
- **`FR-04.1` Local RAM Capture (0,5–1 Detik):** Modul Rust menangkap *frame* layar aktif langsung ke RAM (tanpa menulis file ke SSD/HDD) setiap 0,5–1 detik.
- **`FR-04.2` Pixel Diff & Smart Debounce (Anti-Boros Token):**
  - Orion membandingkan *frame* baru dengan *frame* sebelumnya secara lokal (*perceptual hash / pixel diff*).
  - Jika perubahan di bawah ambang batas (misal < 3% layar berubah), *frame* dibuang.
  - Jika pengguna sedang aktif mengetik/menggulir layar, Orion **menunggu jeda (*debounce*) selama 1,5–2,5 detik** setelah aktivitas berhenti, baru memproses 1 *frame* bersih terakhir.
- **`FR-04.3` Pemahaman Konteks Bertingkat:**
  - Lapisan ringan: membaca judul jendela aktif (*active window title*) + ekstraksi teks/OCR lokal jika tersedia.
  - Lapisan mendalam: mengirim *screenshot* terkompresi (WebP/JPEG resolusi adaptif) ke Vision LLM hanya saat benar-benar diperlukan.

### 4.5 Deteksi Suara Multibahasa (`FR-05`)
- **`FR-05.1` Dukungan 4 Bahasa Utama:** Sistem pengenalan suara (*Speech-to-Text*) difokuskan dan dioptimalkan untuk:
  1. Bahasa Indonesia (`id`)
  2. Bahasa Inggris (`en`)
  3. Bahasa Mandarin (`zh`)
  4. Bahasa Tagalog (`tl`)
  - Mendukung *code-switching* alami (misal campuran Indonesia–Inggris).
- **`FR-05.2` Mode Mikrofon:**
  - **Always-On (Background):** Menggunakan *Local VAD (Voice Activity Detection)* + *Wake Word* (misal *"Hey Orion"*). Audio hanya dikirim ke STT/LLM setelah kata pemicu atau aktivitas bicara terdeteksi—tidak mengirim aliran audio kosong terus-menerus.
  - **Push-to-Talk:** Mikrofon hanya merekam saat tombol/shortcut ditahan.
- **`FR-05.3` Output Suara (Opsional - Patch 1.x):** Opsi *Text-to-Speech* agar Orion bisa menjawab dengan suara jika pengguna sedang tidak melihat layar.

### 4.6 Kolaborasi Proaktif / Pair-Mode (`FR-06`)
- **`FR-06.1` Deteksi Momen Bantuan:** Saat Orion mendeteksi indikasi pengguna membutuhkan bantuan (misal pesan error yang sama muncul berulang di terminal/IDE selama > 60 detik, atau pengguna tampak *stuck* pada satu halaman error), Orion dapat memunculkan **Toast Proaktif** kecil di pojok layar.
- **`FR-06.2` Gaya Interaksi Sopan:** Toast tidak mencuri fokus ketikan (*non-stealing focus*) dan otomatis menghilang dalam 6–8 detik jika diabaikan. Contoh: *"Ada error `Cannot borrow as mutable` di `main.rs`. Mau dibahas bareng?"* dengan tombol `[Bantu]` dan `[Nanti]`.
- **`FR-06.3` Anti-Clippy Cooldown & Snooze:**
  - Aturan *cooldown* otomatis (misal tidak menawarkan bantuan lagi selama minimal 10 menit setelah ditolak/diabaikan).
  - Pilihan **Snooze / Jangan Ganggu** manual: **5 menit, 15 menit, 30 menit, 1 jam, 2 jam**.

### 4.7 Auto-Privacy Protect (`FR-07`)
- **`FR-07.1` Toggle Mandiri:** Fitur **Auto-Privacy Protect** tersedia di *Settings* dan di *quick menu* Status Dot (default: **ON**). Jika pengguna ingin menunjukkan isi WhatsApp atau dokumen sensitif secara sengaja ke Orion, pengguna dapat mematikannya sementara (1-klik *OFF* atau *"Izinkan sekali ini"*).
- **`FR-07.2` Perlindungan Lokal Saat ON:**
  - Mendeteksi pola sensitif secara lokal (nomor rekening, kartu kredit, nomor telepon, kode OTP, *password*, API key, jendela *Password Manager* / *Incognito*).
  - Melakukan *blur/redaction* lokal sebelum gambar/teks dikirim ke cloud API, atau menahan *auto-capture* sementara pada jendela sensitif.
- *(Detail lengkap ada di `docs/SECURITY_PRIVACY.md`.)*

### 4.8 Bring Your Own Key / BYOK (`FR-08`)
- **`FR-08.1` Multi-Provider Support:** Pengguna bebas menghubungkan API Key sendiri (gratis maupun berbayar):
  - **Google Gemini API** (mendukung *free tier* & multimodal native)
  - **OpenAI / OpenAI-Compatible** (GPT, Groq, OpenRouter, DeepSeek, Together, dll.)
  - **Anthropic Claude API**
  - **Local AI (Ollama / LM Studio):** 100% offline, gratis, tanpa API Key.
- **`FR-08.2` Penyimpanan Aman:** API Key **tidak pernah** disimpan sebagai teks biasa (*plaintext*); wajib disimpan menggunakan **OS Credential Manager / Keychain**.
- **`FR-08.3` Dual-Model Routing (Opsional):** Pengguna dapat memisahkan *Model Cepat/Murah* (untuk analisis ringkas & deteksi proaktif) dan *Model Utama/Pintar* (untuk jawaban mendalam di *Floating Pill*).

### 4.9 AI Companion Cursor — "2 Kursor di Layar" (`FR-09`)
- **`FR-09.1` Multiplayer-Style Cursor Presence:** Selain *Status Dot* dan *Floating Pill*, Orion memiliki **kursor AI visual sendiri** yang tampil di layar berdampingan dengan kursor mouse asli pengguna—seperti rekan satu tim di game *multiplayer* atau kolaborasi Figma.
- **`FR-09.2` Non-Blocking & Click-Through:** Kursor Orion bersifat *overlay click-through* (`ignore_cursor_events`), sehingga tidak pernah mencuri fokus ketikan, tidak mengganggu pergerakan mouse asli pengguna, dan tidak menghalangi klik.
- **`FR-09.3` Peran Kolaboratif (Navigator):**
  - Menunjuk & melingkari area penting di layar (misal baris error kode, tombol yang dicari, atau bagian dokumen) disertai label nama kecil **`Orion`** dan gelembung teks singkat.
  - Beranimasi sesuai state (`Idle`, `Pointing`, `Thinking`, `Listening`, `Hidden`).
  - Dapat disembunyikan/dimatikan kapan saja lewat *Status Dot* atau *System Tray*.
- **`FR-09.4` Kontrol Aksi Nyata (Opt-In Aman):** Secara default kursor Orion hanya memandu secara visual (*pointer/guide*). Aksi mengetik/mengklik otomatis ke aplikasi lain hanya aktif bila diizinkan secara eksplisit oleh pengguna per aksi atau lewat pengaturan khusus di versi lanjut.

---

## 5. Kebutuhan Non-Fungsional (*Non-Functional Requirements*)

| Kategori | ID | Target Spesifikasi |
| :--- | :--- | :--- |
| **Memori (RAM)** | `NFR-01` | Idle di background **≤ 60 MB**; aktif *screen diff* **≤ 90 MB**; Pill terbuka **≤ 130 MB**. |
| **CPU** | `NFR-02` | Idle **< 1% CPU**; saat *local screenshot + pixel diff* **< 3% CPU** rata-rata. |
| **Latensi UI** | `NFR-03` | *Floating Pill* muncul dalam **< 150 ms** setelah shortcut ditekan. |
| **Startup Time** | `NFR-04` | Animasi *hello* muncul dalam **< 1 detik** sejak aplikasi dijalankan. |
| **Ukuran Installer** | `NFR-05` | Installer utama (tanpa bobot model lokal) **< 25 MB** berkat Tauri v2. |
| **Ketahanan Jaringan** | `NFR-06` | Jika internet putus, aplikasi tidak *crash*; *Status Dot* berubah merah dan beralih ke mode offline/Ollama jika dikonfigurasi. |
| **Keamanan Data** | `NFR-07` | Tidak ada *telemetry* rahasia, tidak ada penyimpanan *screenshot* permanen di disk (hanya di RAM dan langsung dihapus setelah diproses). |

---

## 6. Alur Pengguna Utama (*Core User Flows*)

### Flow A: First-Time Launch & Onboarding
1. Pengguna membuka Orion -> Animasi **"hello"** ala macOS tampil -> *fade out*.
2. Muncul jendela *Onboarding* minimalis (3 langkah):
   - **Langkah 1:** Pilih Provider AI & masukkan API Key (atau pilih Ollama lokal) -> tombol *Test Connection*.
   - **Langkah 2:** Pilih Bahasa Suara utama (`id`, `en`, `zh`, `tl`) & tes mikrofon (bisa dilewati).
   - **Langkah 3:** Konfirmasi *Auto-Privacy Protect* (ON) & lihat shortcut *Floating Pill*.
3. Orion mengecil ke *System Tray*, *Status Dot* kuning mulai berdenyut pelan.

### Flow B: Bertanya Cepat dengan Drag & Drop
1. Pengguna sedang membuka VS Code atau PDF, lalu menekan `Double-Ctrl` (atau `Ctrl+Space`).
2. *Floating Pill* muncul di tengah layar.
3. Pengguna menyeret gambar diagram/error ke *pill* dan mengetik *"jelasin alur ini singkat"*.
4. *Status Dot* berubah biru -> jawaban streaming muncul di bawah *pill* -> pengguna klik *Copy* atau tekan `Esc` untuk kembali bekerja.

### Flow C: Menunjukkan File dari WhatsApp (Privacy Override)
1. Pengguna membuka WhatsApp; karena *Auto-Privacy Protect* ON, Orion otomatis "merem" sementara.
2. Pengguna ingin bertanya tentang gambar/teks di chat tersebut -> klik *Status Dot* -> pilih **"Izinkan layar ini (5 menit)"** atau matikan sementara *Auto-Privacy Protect*.
3. Pengguna memanggil *Floating Pill* dan bertanya -> Orion membaca konteks dengan izin eksplisit pengguna.

---

## 7. Hal di Luar Ruang Lingkup v1.0 (*Non-Goals*)

Agar pengembangan tetap fokus dan selesai tepat waktu, hal berikut **tidak** dimasukkan ke v1.0 (dapat dipertimbangkan di v2.x):
- Pengambilalihan kontrol mouse/keyboard secara otonom penuh (*full computer-use agent*).
- Dukungan seluruh bahasa dunia di luar 4 bahasa target (ID, EN, ZH, TL).
- Sinkronisasi riwayat chat lintas perangkat (*cloud sync*).
- Plugin store pihak ketiga.

---

## 8. Metrik Keberhasilan (*Success Criteria*)

Proyek Orion dianggap berhasil pada versi 1.0 jika:
1. Dapat dipakai harian selama ≥ 4 jam nonstop tanpa RAM melewati **130 MB**.
2. Penggunaan *Smart Debounce* berhasil memangkas pemanggilan API gambar minimal **80%** dibanding *polling* mentah tiap detik.
3. Pengguna dapat bertanya lewat teks, suara (4 bahasa), maupun *drag-and-drop* tanpa perlu membuka tab browser AI sama sekali.
