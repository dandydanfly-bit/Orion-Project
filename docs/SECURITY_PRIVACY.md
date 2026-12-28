# Security & Privacy Specification — Orion

Karena Orion memiliki akses ke **layar (Screen Capture)** dan **mikrofon (Audio Capture)**, keamanan dan privasi adalah fondasi utama kepercayaan pengguna. Dokumen ini mendefinisikan aturan teknis yang wajib dipatuhi di seluruh kode Orion.

---

## 1. Prinsip Privasi (*Privacy-by-Design*)

1. **Zero Disk Persistence untuk Screenshot:** Semua tangkapan layar disimpan **hanya di RAM** (`Vec<u8>`), langsung di-drop/dihapus dari memori setelah *diff* atau pengiriman API selesai. Tidak ada folder tersembunyi berisi ribuan file gambar.
2. **Zero Telemetry:** Orion tidak mengirimkan analitik, *log* layar, atau data penggunaan ke server developer. Komunikasi jaringan hanya terjadi antara laptop pengguna dan **endpoint API AI pilihan pengguna (BYOK)**.
3. **Explicit Visual Consent:** Pengguna selalu bisa melihat kapan Orion sedang membaca layar atau mendengarkan suara melalui **Status Dot** di layar.

---

## 2. Mekanisme "Auto-Privacy Protect"

Fitur ini menyala secara default (**ON**), namun dapat dimatikan kapan saja lewat *Settings* atau 1-klik di *Status Dot* (termasuk opsi **"Izinkan sementara 5 menit"** agar pengguna tetap fleksibel saat ingin menunjukkan sesuatu dari WhatsApp/chat).

### Lapisan 1: Window & Context Guard (Sangat Ringan, Berjalan di Rust)
Sebelum mengambil atau mengirim *frame* layar, Rust memeriksa judul jendela aktif (*Active Window Title*) dan nama proses (*Process Name*):
- **Sensitive App List (Default saat Auto-Privacy ON):**
  - Password Managers: `1Password`, `Bitwarden`, `KeePass`, `Dashlane`
  - Browser Private Mode: judul jendela mengandung `InPrivate`, `Incognito`, `Private Browsing`
  - Aplikasi Messaging (opsional/dapat diatur): `WhatsApp`, `Telegram`, `Signal`
  - Aplikasi Banking / Auth: halaman dengan kata kunci `Login`, `Sign In`, `Checkout`, `Internet Banking`, `OTP`
- **Perilaku:** Jika jendela aktif masuk daftar sensitif dan *Auto-Privacy Protect* = **ON**, modul *auto-capture* otomatis menjeda pengiriman (*pause*), tanpa mematikan aplikasi.

### Lapisan 2: Local PII Detection & Redaction (Sebelum Keluar ke Cloud)
Untuk teks (dari OCR lokal / *clipboard* / teks yang diblok) sebelum dikirim ke LLM cloud:
- Jalankan pemindaian **Regex Lokal** di Rust untuk menyensor pola berikut menjadi `[REDACTED_<TYPE>]`:
  - **API Keys / Tokens:** `sk-[a-zA-Z0-9]{20,}`, `AIza[0-9A-Za-z\-_]{35}`, `ghp_[a-zA-Z0-9]{36}`, `Bearer ...`
  - **Nomor Kartu Kredit / Debit:** pola 13–19 digit (validasi algoritma Luhn).
  - **Nomor Rekening & NIK/KTP (Indonesia):** pola 16 digit NIK atau angka berdekatan dengan kata kunci `rekening`, `norek`, `PIN`, `CVV`, `OTP`.
  - **Nomor Telepon:** `+62...`, `08...`, `+63...`, `+86...`, `+1...`.
  - **Email Pribadi (opsional di Settings):** pola standar alamat email.
- **Untuk Gambar (Patch 1.x):** Jika OCR lokal memberikan *bounding box* untuk teks yang cocok dengan pola PII di atas, Rust otomatis menggambar kotak *blur/hitam* di atas area piksel tersebut di RAM sebelum gambar dikompresi dan dikirim ke Vision API.

---

## 3. Keamanan Penyimpanan API Key (BYOK)

- **Dilarang** menyimpan API Key di `localStorage`, `config.json`, atau file teks biasa.
- **Wajib** menggunakan **OS Secret Store** melalui crate Rust `keyring`:
  - **Windows:** Windows Credential Manager
  - **macOS:** macOS Keychain
  - **Linux:** Secret Service (`libsecret` / KWallet)
- **Aturan Arsitektur:** API Key hanya dibaca di sisi **Rust backend** saat melakukan HTTP request ke provider AI. Frontend (Webview/React) tidak perlu pernah menerima *raw API Key* kembali (cukup tampilkan versi tersamar seperti `AIza••••••9xK`).

---

## 4. Keamanan Mikrofon (*Always-On Voice*)

1. **Local-First Audio Pipeline:** Aliran audio mikrofon diproses secara lokal di laptop untuk *Voice Activity Detection (VAD)* dan *Wake Word* ("Hey Orion").
2. **No Silent Streaming:** Audio hening atau percakapan latar belakang tanpa *wake word* tidak pernah dikirim ke internet.
3. **Hard Mute:** Saat mode *Snooze* atau *Voice OFF* dipilih, stream mikrofon ke OS benar-benar ditutup (*drop audio stream*), bukan sekadar di-ignore di software—sehingga lampu indikator mikrofon hardware laptop ikut padam.

---

## 5. Izin Sistem Operasi (*OS Permissions*)

- **Windows:** Tidak butuh hak Administrator (*non-elevated*) untuk berjalan normal. Menggunakan Windows Graphics Capture API untuk *screenshot* dan WASAPI untuk audio.
- **macOS:** Meminta izin eksplisit `Screen Recording`, `Microphone`, dan `Accessibility` (untuk *global shortcut*) pada saat *Onboarding* dengan penjelasan yang jujur kepada pengguna.
