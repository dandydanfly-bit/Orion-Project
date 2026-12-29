# Laporan Uji Coba 30 Siklus ORION (`ORION_TEST_REPORT_30X.md`)

**Tanggal Pengujian:** 2026-12-29  
**Commit Teruji:** `3433735` (`main`)  
**Binary Standalone:** `src-tauri/target/release/orion.exe` (`7.55 MB`, `custom-protocol` aktif, CSP ketat)  
**Total Durasi Pengujian:** `2 menit 14 detik`

---

## 1. Ringkasan Eksekutif

| Metrik | Hasil Aktual |
| --- | --- |
| **Total Siklus Lulus** | **`30 / 30` (100% PASS)** |
| Bagian 1 — Standalone Release `orion.exe` (tanpa Vite) | **`15 / 15` PASS** |
| Bagian 2 — Live Multi-Window Selftest (`settings`, `onboarding`, `pill`, `cursors=10`) | **`15 / 15` PASS** |
| Single-Instance Guard (`orion.exe` ke-2 diblokir otomatis) | **`15 / 15` PASS** (`COUNT=1`) |
| Warning WebView2 `PostMessage` selama 15 siklus cepat | **`0`** |
| RAM Standalone `orion.exe` (15 cold starts) | **Min `55.6 MB` · Rata-rata `57.6 MB` · Maks `73.3 MB`** |
| RAM Multi-Window Stress Test (15 create/destroy siklus) | **Min `42.2 MB` · Rata-rata `86.8 MB` · Maks `113.7 MB`** |
| Kebersihan Proses & Port Pasca-Uji | `CLEAN_ORION=True`, `CLEAN_PORT_1420=True` |

---

## 2. Detail Hasil Bagian 1 — 15x Standalone Release `orion.exe` (Run 01–15)

Setiap siklus menjalankan `orion.exe` **tanpa Vite dev server**, memverifikasi proses tetap hidup, mengukur RAM aktual, meluncurkan `orion.exe` kedua untuk menguji **Single-Instance Guard** (`CreateMutexW`), lalu mematikan bersih.

| Run | Status | Alive | RAM (MB) | Single-Instance Blocked | Live Count | Clean Shutdown | Durasi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `01/30` | PASS | `True` | `56.0` | `True` | `1` | `True` | `4025 ms` |
| `02/30` | PASS | `True` | `55.8` | `True` | `1` | `True` | `3931 ms` |
| `03/30` | PASS | `True` | `55.6` | `True` | `1` | `True` | `3937 ms` |
| `04/30` | PASS | `True` | `55.8` | `True` | `1` | `True` | `3923 ms` |
| `05/30` | PASS | `True` | `55.9` | `True` | `1` | `True` | `3932 ms` |
| `06/30` | PASS | `True` | `56.0` | `True` | `1` | `True` | `3890 ms` |
| `07/30` | PASS | `True` | `56.0` | `True` | `1` | `True` | `3893 ms` |
| `08/30` | PASS | `True` | `55.9` | `True` | `1` | `True` | `3893 ms` |
| `09/30` | PASS | `True` | `73.3` | `True` | `1` | `True` | `3878 ms` |
| `10/30` | PASS | `True` | `55.8` | `True` | `1` | `True` | `3897 ms` |
| `11/30` | PASS | `True` | `55.7` | `True` | `1` | `True` | `3863 ms` |
| `12/30` | PASS | `True` | `64.5` | `True` | `1` | `True` | `3924 ms` |
| `13/30` | PASS | `True` | `55.9` | `True` | `1` | `True` | `3896 ms` |
| `14/30` | PASS | `True` | `55.7` | `True` | `1` | `True` | `3916 ms` |
| `15/30` | PASS | `True` | `55.9` | `True` | `1` | `True` | `3906 ms` |

---

## 3. Detail Hasil Bagian 2 — 15x Live Multi-Window Selftest (Run 16–30)

Setiap siklus membuka, memuat penuh, lalu menghancurkan jendela `settings` dan `onboarding`, melakukan toggle `pill`, serta memverifikasi roster `10` kursor AI (`ORION_SELFTEST_CYCLES=15`).

| Run | Cycle | Status | `settings_ok` | `onboarding_ok` | `pill_ok` | `cursors` |
| --- | --- | --- | --- | --- | --- | --- |
| `16/30` | `1/15` | PASS | `true` | `true` | `true` | `10` |
| `17/30` | `2/15` | PASS | `true` | `true` | `true` | `10` |
| `18/30` | `3/15` | PASS | `true` | `true` | `true` | `10` |
| `19/30` | `4/15` | PASS | `true` | `true` | `true` | `10` |
| `20/30` | `5/15` | PASS | `true` | `true` | `true` | `10` |
| `21/30` | `6/15` | PASS | `true` | `true` | `true` | `10` |
| `22/30` | `7/15` | PASS | `true` | `true` | `true` | `10` |
| `23/30` | `8/15` | PASS | `true` | `true` | `true` | `10` |
| `24/30` | `9/15` | PASS | `true` | `true` | `true` | `10` |
| `25/30` | `10/15` | PASS | `true` | `true` | `true` | `10` |
| `26/30` | `11/15` | PASS | `true` | `true` | `true` | `10` |
| `27/30` | `12/15` | PASS | `true` | `true` | `true` | `10` |
| `28/30` | `13/15` | PASS | `true` | `true` | `true` | `10` |
| `29/30` | `14/15` | PASS | `true` | `true` | `true` | `10` |
| `30/30` | `15/15` | PASS | `true` | `true` | `true` | `10` |

---

## 4. Analisis Stabilitas & Kesimpulan

1. **Zero Crash & Zero Regression (`30/30`):** Tidak ada satu pun kegagalan startup, gagal load window, atau crash pada seluruh 30 uji coba beruntun.
2. **RAM Sangat Ringan & Stabil:** Standalone `orion.exe` rata-rata hanya memakan **`57.6 MB`** saat cold start (dengan `55.6–56.0 MB` pada 13 dari 15 kali run). Pada stress test 15 siklus create/destroy window WebView2 berturut-turut, RAM tetap stabil di rata-rata **`86.8 MB`** tanpa kebocoran memori dan **`0` warning `PostMessage`**.
3. **Single-Instance Guard 100% Efektif:** Pada seluruh 15 percobaan peluncuran ganda, proses kedua selalu langsung berhenti dan hanya menyisakan tepat `1` proses aktif.
