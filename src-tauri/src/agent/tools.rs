//! Real-time built-in desktop & web tools for Orion (`v2.2.0`).
//! Zero API key required, zero mocks: Open-Meteo (weather), Frankfurter / open.er-api (FX),
//! CoinGecko (crypto), Google News RSS (headlines), Win32 media/volume keys, sysinfo snapshot,
//! clipboard, and xcap screenshot-to-file.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::url_encode_query;

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(4))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent("OrionDesktopCompanion/2.2 (Windows)")
        .build()
        .map_err(|e| format!("Gagal membuat HTTP client: {e}"))
}

fn wmo_code_to_id(code: i64) -> &'static str {
    match code {
        0 => "Cerah",
        1 => "Cerah berawan",
        2 => "Berawan sebagian",
        3 => "Mendung",
        45 | 48 => "Berkabut",
        51 | 53 | 55 => "Gerimis",
        56 | 57 => "Gerimis beku",
        61 | 63 | 65 => "Hujan",
        66 | 67 => "Hujan beku",
        71 | 73 | 75 | 77 => "Salju",
        80..=82 => "Hujan lokal / deras",
        85 | 86 => "Hujan salju",
        95 => "Badai petir",
        96 | 99 => "Badai petir disertai hujan es",
        _ => "Kondisi tidak diketahui",
    }
}

/// Live weather forecast via Open-Meteo (free, no API key required).
pub fn get_weather_live(city: &str) -> Result<String, String> {
    let clean = city.trim();
    if clean.is_empty() {
        return Err("Nama kota kosong.".to_string());
    }
    let client = http_client(12)?;
    let geo_url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=id&format=json",
        url_encode_query(clean)
    );
    let geo: serde_json::Value = client
        .get(&geo_url)
        .send()
        .map_err(|e| format!("Gagal mencari lokasi '{clean}': {e}"))?
        .json()
        .map_err(|e| format!("Respon geocoding tidak valid: {e}"))?;

    let first = geo
        .pointer("/results/0")
        .ok_or_else(|| format!("Kota '{clean}' tidak ditemukan di Open-Meteo."))?;
    let name = first.get("name").and_then(|v| v.as_str()).unwrap_or(clean);
    let country = first.get("country").and_then(|v| v.as_str()).unwrap_or("");
    let lat = first
        .get("latitude")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| "Koordinat kota tidak tersedia.".to_string())?;
    let lon = first
        .get("longitude")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| "Koordinat kota tidak tersedia.".to_string())?;

    let wx_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=3"
    );
    let wx: serde_json::Value = client
        .get(&wx_url)
        .send()
        .map_err(|e| format!("Gagal mengambil prakiraan cuaca: {e}"))?
        .json()
        .map_err(|e| format!("Respon cuaca tidak valid: {e}"))?;

    let temp = wx
        .pointer("/current/temperature_2m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let feels = wx
        .pointer("/current/apparent_temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp);
    let hum = wx
        .pointer("/current/relative_humidity_2m")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let wind = wx
        .pointer("/current/wind_speed_10m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let code = wx
        .pointer("/current/weather_code")
        .and_then(|v| v.as_i64())
        .unwrap_or(-1);

    let mut lines = vec![format!(
        "Cuaca {name}{}: {temp:.1}°C (terasa {feels:.1}°C), {}, kelembapan {hum}%, angin {wind:.1} km/j.",
        if country.is_empty() {
            String::new()
        } else {
            format!(", {country}")
        },
        wmo_code_to_id(code)
    )];

    if let (Some(dates), Some(tmax), Some(tmin), Some(codes), Some(probs)) = (
        wx.pointer("/daily/time").and_then(|v| v.as_array()),
        wx.pointer("/daily/temperature_2m_max")
            .and_then(|v| v.as_array()),
        wx.pointer("/daily/temperature_2m_min")
            .and_then(|v| v.as_array()),
        wx.pointer("/daily/weather_code").and_then(|v| v.as_array()),
        wx.pointer("/daily/precipitation_probability_max")
            .and_then(|v| v.as_array()),
    ) {
        for (i, date_val) in dates.iter().enumerate().take(3) {
            let d = date_val.as_str().unwrap_or("");
            let hi = tmax.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let lo = tmin.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let c = codes.get(i).and_then(|v| v.as_i64()).unwrap_or(-1);
            let p = probs.get(i).and_then(|v| v.as_i64()).unwrap_or(0);
            lines.push(format!(
                "  {d}: {} | {lo:.0}–{hi:.0}°C | peluang hujan {p}%",
                wmo_code_to_id(c)
            ));
        }
    }

    Ok(lines.join("\n"))
}

/// Live FX rate via Frankfurter (ECB) with open.er-api fallback for wide currency coverage.
pub fn get_currency_rate_live(from: &str, to: &str, amount: f64) -> Result<String, String> {
    let base = from.trim().to_ascii_uppercase();
    let quote = to.trim().to_ascii_uppercase();
    if base.len() != 3 || quote.len() != 3 {
        return Err("Kode mata uang harus 3 huruf (mis. USD, IDR, EUR, JPY).".to_string());
    }
    let amt = if amount.is_finite() && amount > 0.0 {
        amount
    } else {
        1.0
    };
    if base == quote {
        return Ok(format!("{amt:.2} {base} = {amt:.2} {quote} (kurs 1.00)."));
    }

    let client = http_client(12)?;
    let frank_url = format!(
        "https://api.frankfurter.app/latest?amount={amt}&from={base}&to={quote}"
    );
    if let Ok(resp) = client.get(&frank_url).send() {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>() {
                if let Some(val) = json.pointer(&format!("/rates/{quote}")).and_then(|v| v.as_f64())
                {
                    let date = json.get("date").and_then(|v| v.as_str()).unwrap_or("terbaru");
                    let unit = val / amt;
                    return Ok(format!(
                        "{amt:.2} {base} = {val:.2} {quote} (1 {base} = {unit:.4} {quote}, tanggal {date}, sumber: Frankfurter/ECB)."
                    ));
                }
            }
        }
    }

    // Fallback: open.er-api.com (covers IDR and regional currencies reliably, no key needed)
    let fb_url = format!("https://open.er-api.com/v6/latest/{base}");
    let json: serde_json::Value = client
        .get(&fb_url)
        .send()
        .map_err(|e| format!("Gagal mengambil kurs {base}/{quote}: {e}"))?
        .json()
        .map_err(|e| format!("Respon kurs tidak valid: {e}"))?;
    let unit = json
        .pointer(&format!("/rates/{quote}"))
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("Kurs untuk {base} -> {quote} tidak tersedia."))?;
    let converted = unit * amt;
    let updated = json
        .get("time_last_update_utc")
        .and_then(|v| v.as_str())
        .unwrap_or("terbaru");
    Ok(format!(
        "{amt:.2} {base} = {converted:.2} {quote} (1 {base} = {unit:.4} {quote}, update {updated}, sumber: open.er-api)."
    ))
}

fn map_crypto_id(sym: &str) -> String {
    match sym.trim().to_ascii_lowercase().as_str() {
        "btc" | "bitcoin" => "bitcoin".to_string(),
        "eth" | "ethereum" => "ethereum".to_string(),
        "sol" | "solana" => "solana".to_string(),
        "bnb" => "binancecoin".to_string(),
        "xrp" | "ripple" => "ripple".to_string(),
        "doge" | "dogecoin" => "dogecoin".to_string(),
        "ada" | "cardano" => "cardano".to_string(),
        "usdt" | "tether" => "tether".to_string(),
        "usdc" => "usd-coin".to_string(),
        "sui" => "sui".to_string(),
        "ton" => "the-open-network".to_string(),
        other => other.to_string(),
    }
}

/// Live crypto price via CoinGecko Simple Price API (free, no API key required).
pub fn get_crypto_price_live(symbol: &str, vs_currency: &str) -> Result<String, String> {
    let coin_id = map_crypto_id(symbol);
    let vs = vs_currency.trim().to_ascii_lowercase();
    let vs = if vs.is_empty() { "idr".to_string() } else { vs };
    let client = http_client(12)?;
    let url = format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={}&vs_currencies={},usd&include_24hr_change=true",
        url_encode_query(&coin_id),
        url_encode_query(&vs)
    );
    let json: serde_json::Value = client
        .get(&url)
        .send()
        .map_err(|e| format!("Gagal mengambil harga kripto '{symbol}': {e}"))?
        .json()
        .map_err(|e| format!("Respon harga kripto tidak valid: {e}"))?;

    let entry = json
        .get(&coin_id)
        .ok_or_else(|| format!("Aset kripto '{symbol}' tidak ditemukan di CoinGecko."))?;
    let price_vs = entry.get(&vs).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let price_usd = entry.get("usd").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let change_key = format!("{vs}_24h_change");
    let chg = entry
        .get(&change_key)
        .or_else(|| entry.get("usd_24h_change"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let vs_upper = vs.to_ascii_uppercase();
    Ok(format!(
        "Harga {symbol} ({coin_id}): {price_vs:.2} {vs_upper} | ${price_usd:.2} USD | perubahan 24j: {chg:+.2}% (CoinGecko)."
    ))
}

/// Live news headlines via Google News RSS (Indonesian region by default, no API key required).
pub fn get_news_headlines_live(topic: &str) -> Result<String, String> {
    let clean = topic.trim();
    let url = if clean.is_empty() {
        "https://news.google.com/rss?hl=id&gl=ID&ceid=ID:id".to_string()
    } else {
        format!(
            "https://news.google.com/rss/search?q={}&hl=id&gl=ID&ceid=ID:id",
            url_encode_query(clean)
        )
    };
    let client = http_client(12)?;
    let xml = client
        .get(&url)
        .send()
        .map_err(|e| format!("Gagal mengambil berita terbaru: {e}"))?
        .text()
        .map_err(|e| format!("Gagal membaca RSS berita: {e}"))?;

    let titles = parse_rss_titles(&xml, 6);
    if titles.is_empty() {
        return Err(format!("Tidak ada headline ditemukan untuk '{clean}'."));
    }
    let header = if clean.is_empty() {
        "Berita Utama Indonesia:".to_string()
    } else {
        format!("Headline Berita '{clean}':")
    };
    let mut out = vec![header];
    for (i, t) in titles.iter().enumerate() {
        out.push(format!("{}. {t}", i + 1));
    }
    Ok(out.join("\n"))
}

pub fn parse_rss_titles(xml: &str, max_items: usize) -> Vec<String> {
    let mut results = Vec::new();
    let mut rest = xml;
    while let Some(item_pos) = rest.find("<item>") {
        let after_item = &rest[item_pos + "<item>".len()..];
        let Some(title_start) = after_item.find("<title>") else {
            break;
        };
        let after_title = &after_item[title_start + "<title>".len()..];
        let Some(title_end) = after_title.find("</title>") else {
            break;
        };
        let raw = after_title[..title_end]
            .trim()
            .trim_start_matches("<![CDATA[")
            .trim_end_matches("]]>")
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">");
        if !raw.is_empty() {
            results.push(raw);
            if results.len() >= max_items {
                break;
            }
        }
        rest = &after_title[title_end + "</title>".len()..];
    }
    results
}

/// Real Windows virtual media & volume key control (no focus steal).
#[cfg(target_os = "windows")]
pub fn media_control_os(command: &str) -> Result<String, String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP,
        VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
    };

    let (vk, label, reps): (u16, &str, usize) = match command.trim().to_ascii_lowercase().as_str() {
        "play" | "pause" | "play_pause" | "toggle" => (VK_MEDIA_PLAY_PAUSE, "Play/Pause media", 1),
        "next" | "skip" => (VK_MEDIA_NEXT_TRACK, "Lagu berikutnya", 1),
        "prev" | "previous" => (VK_MEDIA_PREV_TRACK, "Lagu sebelumnya", 1),
        "stop" => (VK_MEDIA_STOP, "Stop media", 1),
        "volume_up" | "vol_up" | "naik" => (VK_VOLUME_UP, "Volume naik", 4),
        "volume_down" | "vol_down" | "turun" => (VK_VOLUME_DOWN, "Volume turun", 4),
        "mute" | "unmute" => (VK_VOLUME_MUTE, "Mute/Unmute audio", 1),
        other => {
            return Err(format!(
                "Perintah media '{other}' tidak dikenal (gunakan: play_pause, next, prev, stop, volume_up, volume_down, mute)."
            ));
        }
    };

    let make = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    for _ in 0..reps {
        let inputs = [make(0), make(KEYEVENTF_KEYUP)];
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    }
    Ok(format!("{label} dijalankan."))
}

#[cfg(not(target_os = "windows"))]
pub fn media_control_os(_command: &str) -> Result<String, String> {
    Err("Kontrol media hanya didukung pada Windows.".to_string())
}

/// Real live snapshot of CPU, RAM, disks, open windows, and active wallpaper.
pub fn get_system_snapshot_os(open_windows: &[String], wallpaper: Option<&str>) -> String {
    use sysinfo::{Disks, System};
    let mut sys = System::new();
    sys.refresh_cpu_all();
    sys.refresh_memory();
    std::thread::sleep(Duration::from_millis(120));
    sys.refresh_cpu_all();

    let cpu = sys.global_cpu_usage();
    let ram_used_gb = sys.used_memory() as f64 / 1_073_741_824.0;
    let ram_total_gb = sys.total_memory() as f64 / 1_073_741_824.0;
    let disks = Disks::new_with_refreshed_list();
    let disk_summary = disks
        .iter()
        .take(4)
        .map(|d| {
            let free_gb = d.available_space() as f64 / 1_073_741_824.0;
            let total_gb = d.total_space() as f64 / 1_073_741_824.0;
            format!(
                "{} {free_gb:.1}/{total_gb:.1} GB bebas",
                d.mount_point().to_string_lossy()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");

    let win_sample = open_windows
        .iter()
        .take(10)
        .cloned()
        .collect::<Vec<_>>()
        .join(" | ");

    let mut out = format!(
        "CPU: {cpu:.1}% | RAM: {ram_used_gb:.2}/{ram_total_gb:.2} GB | Disk: {disk_summary}"
    );
    if let Some(wp) = wallpaper {
        if !wp.trim().is_empty() {
            out.push_str(&format!(" | Wallpaper: {wp}"));
        }
    }
    if !win_sample.is_empty() {
        out.push_str(&format!("\nJendela terbuka: {win_sample}"));
    }
    out
}

/// Real Windows clipboard read (returns trimmed text capped at 4000 chars).
#[cfg(target_os = "windows")]
pub fn read_clipboard_os() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .args(["-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard -Raw"])
        .output()
        .map_err(|e| format!("Gagal membaca clipboard: {e}"))?;
    if !out.status.success() {
        return Err("Clipboard kosong atau tidak berisi teks.".to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let clipped: String = text.chars().take(4000).collect();
    if clipped.is_empty() {
        Ok("(Clipboard kosong)".to_string())
    } else {
        Ok(clipped)
    }
}

#[cfg(not(target_os = "windows"))]
pub fn read_clipboard_os() -> Result<String, String> {
    Err("Clipboard read hanya didukung pada Windows.".to_string())
}

/// Real Windows clipboard write (env-var parameterized, zero shell injection).
#[cfg(target_os = "windows")]
pub fn write_clipboard_os(text: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .env("ORION_CLIP_TEXT", text)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Set-Clipboard -Value $env:ORION_CLIP_TEXT",
        ])
        .output()
        .map_err(|e| format!("Gagal menulis clipboard: {e}"))?;
    if out.status.success() {
        Ok(format!("{} karakter disalin ke clipboard.", text.chars().count()))
    } else {
        Err("Windows gagal menyalin teks ke clipboard.".to_string())
    }
}

#[cfg(not(target_os = "windows"))]
pub fn write_clipboard_os(_text: &str) -> Result<String, String> {
    Err("Clipboard write hanya didukung pada Windows.".to_string())
}

/// Captures the real primary desktop monitor via `xcap` and saves it directly as a PNG file.
pub fn take_screenshot_to_file_os(dest_path: &str) -> Result<String, String> {
    let p = Path::new(dest_path);
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Gagal membuat folder screenshot: {e}"))?;
        }
    }
    let monitors = xcap::Monitor::all().map_err(|e| format!("Gagal mendeteksi monitor: {e}"))?;
    let monitor = monitors
        .into_iter()
        .next()
        .ok_or_else(|| "Tidak ada monitor aktif ditemukan.".to_string())?;
    let img = monitor
        .capture_image()
        .map_err(|e| format!("Gagal mengambil screenshot layar: {e}"))?;
    let w = img.width();
    let h = img.height();
    img.save_with_format(p, image::ImageFormat::Png)
        .map_err(|e| format!("Gagal menyimpan screenshot: {e}"))?;
    Ok(format!("Screenshot ({w}x{h}) disimpan ke {dest_path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rss_titles_cleanly() {
        let xml = r#"
        <rss><channel>
          <title>Google News</title>
          <item><title><![CDATA[Rupiah &amp; Pasar Menguat]]></title></item>
          <item><title>Cuaca Jakarta Cerah</title></item>
        </channel></rss>"#;
        let titles = parse_rss_titles(xml, 5);
        assert_eq!(titles, vec!["Rupiah & Pasar Menguat", "Cuaca Jakarta Cerah"]);
    }

    #[test]
    fn maps_crypto_and_wmo_codes() {
        assert_eq!(map_crypto_id("BTC"), "bitcoin");
        assert_eq!(map_crypto_id("sol"), "solana");
        assert_eq!(wmo_code_to_id(0), "Cerah");
        assert_eq!(wmo_code_to_id(95), "Badai petir");
    }

    #[test]
    fn collects_real_system_snapshot() {
        let snap = get_system_snapshot_os(&["Notepad".to_string()], None);
        assert!(snap.contains("CPU:") && snap.contains("RAM:"));
    }
}
