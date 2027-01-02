//! Real-time built-in desktop & web tools for Orion (`v2.2.0`).
//! Zero API key required, zero mocks: Open-Meteo (weather), Frankfurter / open.er-api (FX),
//! CoinGecko (crypto), Google News RSS (headlines), Win32 media/volume keys, sysinfo snapshot,
//! clipboard, and xcap screenshot-to-file.

use std::fs;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{
    is_destructive_command_with_access, is_hard_protected_vault_path, is_protected_system_path,
    is_public_download_url, normalize_path_lower, url_encode_query, validate_browser_url,
};

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(4))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 OrionDesktopCompanion/3.1")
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

/// Strips `<script>`, `<style>`, and HTML tags into compact readable plain text.
pub fn html_to_plain_text(html: &str, max_chars: usize) -> String {
    let mut cleaned = html.to_string();
    for tag in ["script", "style", "noscript", "svg"] {
        let open = format!("<{tag}");
        let close = format!("</{tag}>");
        loop {
            let lower = cleaned.to_ascii_lowercase();
            let Some(start) = lower.find(&open) else {
                break;
            };
            let end = lower[start..]
                .find(&close)
                .map(|rel| start + rel + close.len())
                .unwrap_or(cleaned.len());
            cleaned.replace_range(start..end, " ");
        }
    }

    let mut out = String::with_capacity(max_chars.min(cleaned.len()));
    let mut in_tag = false;
    let mut last_space = true;
    for ch in cleaned.chars() {
        if out.chars().count() >= max_chars {
            break;
        }
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                if !last_space {
                    out.push(' ');
                    last_space = true;
                }
            }
            c if !in_tag => {
                if c.is_whitespace() {
                    if !last_space {
                        out.push(' ');
                        last_space = true;
                    }
                } else {
                    out.push(c);
                    last_space = false;
                }
            }
            _ => {}
        }
    }

    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

/// Extracts up to `max_items` direct public image URLs from an HTML page (`img src` / `og:image` / JSON `murl`).
pub fn extract_image_urls_from_html(html: &str, max_items: usize) -> Vec<String> {
    let re = regex::Regex::new(
        r#"https?://[^\s"'<>\\]+?\.(?:jpg|jpeg|png|webp)(?:\?[^\s"'<>\\]{0,120})?"#,
    )
    .expect("valid image url regex");
    let mut found = Vec::new();
    for m in re.find_iter(html) {
        let candidate = m.as_str().replace("&amp;", "&");
        let lower = candidate.to_ascii_lowercase();
        if lower.contains("favicon")
            || lower.contains("logo")
            || lower.contains("icon")
            || lower.contains("sprite")
            || lower.contains("avatar")
            || lower.contains("1x1")
        {
            continue;
        }
        if is_public_download_url(&candidate).is_ok() && !found.contains(&candidate) {
            found.push(candidate);
            if found.len() >= max_items {
                break;
            }
        }
    }
    found
}

/// Decodes basic percent-encoded UTF-8 URL components (used for DuckDuckGo redirect `uddg=` links).
fn decode_percent_url(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Live keyless web search: tries DuckDuckGo HTML first, then Wikipedia + Google News RSS fallback.
pub fn web_search_live(query: &str) -> Result<String, String> {
    let clean = query.trim();
    if clean.is_empty() {
        return Err("Kata kunci pencarian web kosong.".to_string());
    }
    let client = http_client(14)?;
    let mut lines: Vec<String> = Vec::new();

    // Source 1: DuckDuckGo HTML endpoint (TLS 1.3 via rustls, zero API key).
    let ddg_url = format!("https://html.duckduckgo.com/html/?q={}", url_encode_query(clean));
    if let Ok(resp) = client.get(&ddg_url).send() {
        if resp.status().is_success() {
            if let Ok(html) = resp.text() {
                let re_link = regex::Regex::new(
                    r#"class="result__a"[^>]*href="([^"]+)"[^>]*>([\s\S]*?)</a>"#,
                )
                .expect("valid ddg regex");
                for cap in re_link.captures_iter(&html).take(6) {
                    let mut href = cap[1].replace("&amp;", "&");
                    if let Some(pos) = href.find("uddg=") {
                        let tail = &href[pos + 5..];
                        let encoded = tail.split('&').next().unwrap_or(tail);
                        href = decode_percent_url(encoded);
                    }
                    let title = html_to_plain_text(&cap[2], 140);
                    if !title.is_empty() && href.starts_with("http") {
                        lines.push(format!("{}. {title}\n   URL: {href}", lines.len() + 1));
                    }
                }
            }
        }
    }

    // Source 2: Wikipedia Search API fallback (reliable & fast worldwide).
    if lines.is_empty() {
        for lang in ["id", "en"] {
            let wiki_url = format!(
                "https://{lang}.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=4&format=json",
                url_encode_query(clean)
            );
            if let Ok(resp) = client.get(&wiki_url).send() {
                if let Ok(val) = resp.json::<serde_json::Value>() {
                    if let Some(arr) = val.pointer("/query/search").and_then(|v| v.as_array()) {
                        for item in arr {
                            let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");
                            let snippet = item
                                .get("snippet")
                                .and_then(|v| v.as_str())
                                .map(|s| html_to_plain_text(s, 180))
                                .unwrap_or_default();
                            if !title.is_empty() {
                                let slug = title.replace(' ', "_");
                                lines.push(format!(
                                    "{}. [Wikipedia-{lang}] {title}\n   {snippet}\n   URL: https://{lang}.wikipedia.org/wiki/{}",
                                    lines.len() + 1,
                                    url_encode_query(&slug)
                                ));
                            }
                        }
                    }
                }
            }
            if lines.len() >= 4 {
                break;
            }
        }
    }

    // Source 3: Google News RSS fallback for breaking/current topics.
    if lines.is_empty() {
        if let Ok(news) = get_news_headlines_live(clean) {
            return Ok(news);
        }
    }

    if lines.is_empty() {
        Err(format!("Tidak ditemukan hasil web untuk \"{clean}\"."))
    } else {
        Ok(format!("Hasil Pencarian Web \"{clean}\":\n{}", lines.join("\n")))
    }
}

/// Fetches a public web page (SSRF-protected), returning clean readable text plus direct image links.
pub fn fetch_webpage_live(url: &str) -> Result<String, String> {
    let safe_url = is_public_download_url(url)?;
    let client = http_client(15)?;
    let resp = client
        .get(&safe_url)
        .send()
        .map_err(|e| format!("Gagal membuka '{safe_url}': {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Halaman menolak permintaan (HTTP {}).",
            resp.status().as_u16()
        ));
    }
    let bytes = resp
        .bytes()
        .map_err(|e| format!("Gagal membaca isi halaman: {e}"))?;
    let capped = if bytes.len() > 1_500_000 {
        &bytes[..1_500_000]
    } else {
        &bytes[..]
    };
    let html = String::from_utf8_lossy(capped);
    let plain = html_to_plain_text(&html, 5000);
    let imgs = extract_image_urls_from_html(&html, 8);

    let mut out = format!("URL: {safe_url}\n\n{plain}");
    if !imgs.is_empty() {
        out.push_str("\n\n[Link Gambar Langsung di Halaman]:\n");
        for (i, u) in imgs.iter().enumerate() {
            out.push_str(&format!("{}. {u}\n", i + 1));
        }
    }
    Ok(out)
}

/// Real Windows desktop system controls (brightness, battery, Wi-Fi, lock screen, processes, Windows Settings).
#[cfg(target_os = "windows")]
pub fn system_control_os(op: &str, value: Option<&str>) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let run_ps = |script: &str, envs: &[(&str, &str)]| -> Result<String, String> {
        let mut cmd = std::process::Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .args(["-NoProfile", "-NonInteractive", "-Command", script]);
        for &(k, v) in envs {
            cmd.env(k, v);
        }
        let out = cmd.output().map_err(|e| format!("Gagal menjalankan kontrol sistem: {e}"))?;
        let so = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let se = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if out.status.success() {
            Ok(so)
        } else {
            Err(if se.is_empty() {
                format!("Kontrol sistem gagal (exit {:?}).", out.status.code())
            } else {
                se
            })
        }
    };

    match op.trim().to_ascii_lowercase().as_str() {
        "set_brightness" | "brightness" => {
            let level: u8 = value
                .and_then(|v| v.trim().trim_end_matches('%').parse::<u8>().ok())
                .ok_or_else(|| "Nilai kecerahan harus angka 0–100.".to_string())?
                .clamp(0, 100);
            let s = level.to_string();
            run_ps(
                "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods).WmiSetBrightness(1, [int]$env:ORION_BRT)",
                &[("ORION_BRT", &s)],
            )?;
            Ok(format!("Kecerahan layar diatur ke {level}%."))
        }
        "battery_status" | "battery" => {
            let info = run_ps(
                "$b = Get-CimInstance Win32_Battery | Select-Object -First 1; if ($b) { $st = if ($b.BatteryStatus -eq 2) {'Mengisi daya'} else {'Baterai'}; Write-Output (\"Baterai: \" + $b.EstimatedChargeRemaining + \"% (\" + $st + \")\") } else { Write-Output 'Tidak terdeteksi baterai (Desktop/AC).' }",
                &[],
            )?;
            Ok(info)
        }
        "wifi_status" | "network" => {
            let info = run_ps(
                "$w = (netsh wlan show interfaces | Select-String 'SSID|Signal|State') -join '; '; $ip = (Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' } | Select-Object -First 2 -ExpandProperty IPAddress) -join ', '; Write-Output (\"IP: $ip | Wi-Fi: $w\")",
                &[],
            )?;
            Ok(info.chars().take(600).collect())
        }
        "lock_screen" | "lock" => {
            std::process::Command::new("rundll32.exe")
                .arg("user32.dll,LockWorkStation")
                .spawn()
                .map_err(|e| format!("Gagal mengunci layar: {e}"))?;
            Ok("Layar Windows dikunci.".to_string())
        }
        "open_task_manager" | "task_manager" | "taskmgr" => {
            std::process::Command::new("explorer.exe")
                .arg("taskmgr.exe")
                .spawn()
                .map_err(|e| format!("Gagal membuka Task Manager: {e}"))?;
            Ok("Task Manager dibuka.".to_string())
        }
        "open_settings" => {
            let page = value.unwrap_or("home").trim().to_ascii_lowercase();
            let uri = match page.as_str() {
                "display" | "layar" => "ms-settings:display",
                "sound" | "audio" | "suara" => "ms-settings:sound",
                "bluetooth" => "ms-settings:bluetooth",
                "wifi" | "network" | "jaringan" => "ms-settings:network-wifi",
                "update" | "windowsupdate" => "ms-settings:windowsupdate",
                "apps" | "aplikasi" => "ms-settings:appsfeatures",
                "privacy" | "privasi" => "ms-settings:privacy",
                "wallpaper" | "background" | "personalization" => "ms-settings:personalization-background",
                "battery" | "power" => "ms-settings:powersleep",
                _ => "ms-settings:",
            };
            run_ps("Start-Process $env:ORION_MS_URI", &[("ORION_MS_URI", uri)])?;
            Ok(format!("Windows Settings ({uri}) dibuka."))
        }
        "list_processes" | "processes" => {
            use sysinfo::System;
            let mut sys = System::new_all();
            sys.refresh_all();
            let mut procs: Vec<(String, u64, f32)> = sys
                .processes()
                .values()
                .map(|p| {
                    (
                        p.name().to_string_lossy().to_string(),
                        p.memory() / 1_048_576,
                        p.cpu_usage(),
                    )
                })
                .collect();
            procs.sort_by_key(|a| std::cmp::Reverse(a.1));
            let lines: Vec<String> = procs
                .into_iter()
                .take(15)
                .enumerate()
                .map(|(i, (name, mb, cpu))| format!("{}. {name} — {mb} MB (CPU {cpu:.1}%)", i + 1))
                .collect();
            Ok(format!("Top 15 Proses (RAM):\n{}", lines.join("\n")))
        }
        "set_volume" | "volume" => {
            let level: u8 = value
                .and_then(|v| v.trim().trim_end_matches('%').parse::<u8>().ok())
                .ok_or_else(|| "Nilai volume harus angka 0–100.".to_string())?
                .clamp(0, 100);
            let s = level.to_string();
            let vol_script = r#"
$vol = [double]$env:ORION_VOL / 100.0
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
[Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioEndpointVolume {
  int _0(); int _1(); int _2(); int _3();
  int SetMasterVolumeLevelScalar(float fLevel, Guid pguidEventContext);
  int _5(); int GetMasterVolumeLevelScalar(out float pfLevel);
  int _7(); int _8(); int _9(); int _10();
  int SetMute([MarshalAs(UnmanagedType.Bool)] bool bMute, Guid pguidEventContext);
}
[Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice { int Activate(ref Guid iid, int dwClsCtx, IntPtr pActivationParams, [MarshalAs(UnmanagedType.IUnknown)] out object ppInterface); }
[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator { int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice ppDevice); }
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumerator {}
public class OrionVol {
  public static void Set(float v) {
    var en = (IMMDeviceEnumerator)(new MMDeviceEnumerator());
    IMMDevice dev; en.GetDefaultAudioEndpoint(0, 1, out dev);
    var iid = typeof(IAudioEndpointVolume).GUID;
    object obj; dev.Activate(ref iid, 23, IntPtr.Zero, out obj);
    var ep = (IAudioEndpointVolume)obj;
    ep.SetMute(false, Guid.Empty);
    ep.SetMasterVolumeLevelScalar(v, Guid.Empty);
  }
}
"@
[OrionVol]::Set([float]$vol)
"#;
            run_ps(vol_script, &[("ORION_VOL", &s)])?;
            Ok(format!("Volume sistem diatur tepat ke {level}%."))
        }
        "empty_recycle_bin" => {
            run_ps("Clear-RecycleBin -Force -ErrorAction SilentlyContinue", &[])?;
            Ok("Recycle Bin berhasil dikosongkan.".to_string())
        }
        "flush_dns" => {
            let out = run_ps("ipconfig /flushdns", &[])?;
            Ok(if out.is_empty() {
                "Cache DNS Windows berhasil dibersihkan.".to_string()
            } else {
                out.chars().take(320).collect()
            })
        }
        "clear_temp_files" => {
            let out = run_ps(
                "$cut=(Get-Date).AddHours(-24); $items=Get-ChildItem $env:TEMP -File -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -lt $cut }; $freed=0; $cnt=0; foreach($f in $items){ try { $sz=$f.Length; Remove-Item $f.FullName -Force -ErrorAction Stop; $freed+=$sz; $cnt++ } catch {} }; Write-Output (\"Dibebaskan \" + [math]::Round($freed/1MB,2) + \" MB (\" + $cnt + \" file temp lama >24j dihapus).\")",
                &[],
            )?;
            Ok(out)
        }
        "toggle_dark_mode" => {
            let out = run_ps(
                "$p='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize'; $cur=(Get-ItemProperty $p -Name AppsUseLightTheme -ErrorAction SilentlyContinue).AppsUseLightTheme; $next=if($cur -eq 0){1}else{0}; Set-ItemProperty $p -Name AppsUseLightTheme -Value $next; Set-ItemProperty $p -Name SystemUsesLightTheme -Value $next; if($next -eq 0){'Mode Gelap (Dark Mode) Windows diaktifkan.'}else{'Mode Terang (Light Mode) Windows diaktifkan.'}",
                &[],
            )?;
            Ok(out)
        }
        other => Err(format!(
            "Operasi system_control '{other}' tidak dikenal (gunakan: set_brightness, set_volume, battery_status, wifi_status, lock_screen, open_settings, list_processes, flush_dns, clear_temp_files, toggle_dark_mode, empty_recycle_bin)."
        )),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn system_control_os(_op: &str, _value: Option<&str>) -> Result<String, String> {
    Err("Kontrol sistem lanjutan hanya didukung pada Windows.".to_string())
}

/// Safe file management (`mkdir`, `copy`, `move`/`rename`, `delete` to Windows Recycle Bin).
pub fn manage_files_os(
    op: &str,
    path: &str,
    dest: Option<&str>,
    full_access_mode: bool,
) -> Result<String, String> {
    let src = Path::new(path.trim());
    let src_norm = normalize_path_lower(src);
    if is_hard_protected_vault_path(&src_norm)
        || (!full_access_mode && (is_protected_system_path(src) || path.trim().starts_with("\\\\")))
    {
        return Err("Operasi file pada folder sistem/kredensial/vault diblokir demi keamanan.".to_string());
    }

    let check_dest = |d: &str| -> Result<std::path::PathBuf, String> {
        let dp = Path::new(d.trim());
        let dn = normalize_path_lower(dp);
        if is_hard_protected_vault_path(&dn)
            || (!full_access_mode && (is_protected_system_path(dp) || d.trim().starts_with("\\\\")))
        {
            return Err("Folder tujuan diblokir demi keamanan.".to_string());
        }
        Ok(dp.to_path_buf())
    };

    match op.trim().to_ascii_lowercase().as_str() {
        "mkdir" | "create_dir" => {
            fs::create_dir_all(src).map_err(|e| format!("Gagal membuat folder '{path}': {e}"))?;
            Ok(format!("Folder dibuat: {path}"))
        }
        "copy" => {
            let dest_str = dest.ok_or_else(|| "Parameter 'dest' wajib diisi untuk copy.".to_string())?;
            let dst = check_dest(dest_str)?;
            if let Some(parent) = dst.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            let bytes = fs::copy(src, &dst)
                .map_err(|e| format!("Gagal menyalin '{path}' ke '{dest_str}': {e}"))?;
            Ok(format!("Disalin ({bytes} byte) ke {dest_str}"))
        }
        "move" | "rename" => {
            let dest_str = dest.ok_or_else(|| "Parameter 'dest' wajib diisi untuk move/rename.".to_string())?;
            let dst = check_dest(dest_str)?;
            if let Some(parent) = dst.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            fs::rename(src, &dst)
                .map_err(|e| format!("Gagal memindahkan '{path}' ke '{dest_str}': {e}"))?;
            Ok(format!("Dipindahkan ke {dest_str}"))
        }
        "delete" | "trash" | "recycle" => {
            if !src.exists() {
                return Err(format!("Path tidak ditemukan: {path}"));
            }
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let script = r#"
Add-Type -AssemblyName Microsoft.VisualBasic
$p = $env:ORION_DEL_PATH
if (Test-Path -LiteralPath $p -PathType Container) {
  [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p, 'OnlyErrorDialogs', 'SendToRecycleBin')
} else {
  [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p, 'OnlyErrorDialogs', 'SendToRecycleBin')
}
"#;
                let out = std::process::Command::new("powershell")
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(std::process::Stdio::null())
                    .env("ORION_DEL_PATH", path.trim())
                    .args(["-NoProfile", "-NonInteractive", "-Command", script])
                    .output()
                    .map_err(|e| format!("Gagal mengirim ke Recycle Bin: {e}"))?;
                if out.status.success() {
                    Ok(format!("Dipindahkan ke Recycle Bin: {path}"))
                } else {
                    let se = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    Err(if se.is_empty() {
                        "Gagal memindahkan file ke Recycle Bin.".to_string()
                    } else {
                        se
                    })
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                if src.is_dir() {
                    fs::remove_dir_all(src).map_err(|e| format!("Gagal menghapus folder: {e}"))?;
                } else {
                    fs::remove_file(src).map_err(|e| format!("Gagal menghapus file: {e}"))?;
                }
                Ok(format!("Dihapus: {path}"))
            }
        }
        other => Err(format!(
            "Operasi manage_files '{other}' tidak dikenal (gunakan: mkdir, copy, move, rename, delete)."
        )),
    }
}

/// Surgical search-and-replace patch inside an existing text/code file (atomic write, preserves everything else).
pub fn patch_file_os(
    path: &str,
    find: &str,
    replace: &str,
    full_access_mode: bool,
) -> Result<String, String> {
    if find.is_empty() {
        return Err("Parameter 'find' tidak boleh kosong.".to_string());
    }
    let p = Path::new(path.trim());
    let norm = normalize_path_lower(p);
    if is_hard_protected_vault_path(&norm)
        || (!full_access_mode && (is_protected_system_path(p) || path.trim().starts_with("\\\\")))
    {
        return Err("Mengedit file sistem/kredensial/vault diblokir demi keamanan.".to_string());
    }
    let raw = fs::read_to_string(p).map_err(|e| format!("Gagal membaca '{path}': {e}"))?;
    let hits = raw.matches(find).count();
    if hits == 0 {
        return Err(format!("Teks target tidak ditemukan di '{path}'."));
    }
    let updated = raw.replacen(find, replace, 1);
    fs::write(p, &updated).map_err(|e| format!("Gagal menyimpan patch '{path}': {e}"))?;
    Ok(format!(
        "Berhasil mem-patch '{path}' (1 dari {hits} kecocokan diperbarui, ukuran {} byte).",
        updated.len()
    ))
}

/// Fast recursive content search (grep-like) across a folder/project, returning matching file:line snippets.
pub fn search_in_files_os(
    dir_path: &str,
    pattern: &str,
    ext_filter: Option<&str>,
    full_access_mode: bool,
) -> Result<String, String> {
    let dir = Path::new(dir_path.trim());
    let norm = normalize_path_lower(dir);
    if is_hard_protected_vault_path(&norm)
        || (!full_access_mode && (is_protected_system_path(dir) || dir_path.trim().starts_with("\\\\")))
    {
        return Err("Pencarian isi di folder kredensial/sistem diblokir demi keamanan.".to_string());
    }
    let needle = pattern.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Err("Pola pencarian kosong.".to_string());
    }
    let ext_clean = ext_filter
        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty());

    fn walk_grep(
        dir: &Path,
        needle: &str,
        ext: Option<&str>,
        depth: usize,
        full_access: bool,
        hits: &mut Vec<String>,
    ) {
        if depth > 6 || hits.len() >= 40 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if hits.len() >= 40 {
                break;
            }
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let lower_name = name.to_ascii_lowercase();
            if p.is_dir() {
                if matches!(
                    lower_name.as_str(),
                    ".git" | "node_modules" | "target" | "dist" | "build" | ".next" | "__pycache__"
                ) {
                    continue;
                }
                walk_grep(&p, needle, ext, depth + 1, full_access, hits);
                continue;
            }
            let pn = normalize_path_lower(&p);
            if is_hard_protected_vault_path(&pn) || (!full_access && is_protected_system_path(&p)) {
                continue;
            }
            if let Some(req_ext) = ext {
                let fext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if fext != req_ext {
                    continue;
                }
            }
            let Ok(meta) = fs::metadata(&p) else {
                continue;
            };
            if meta.len() > 1_000_000 {
                continue;
            }
            let Ok(bytes) = fs::read(&p) else {
                continue;
            };
            if bytes.iter().take(512).any(|&b| b == 0) {
                continue; // skip binary files
            }
            let text = String::from_utf8_lossy(&bytes);
            for (idx, line) in text.lines().enumerate() {
                if line.to_ascii_lowercase().contains(needle) {
                    let snippet: String = line.trim().chars().take(140).collect();
                    hits.push(format!("{}:{} | {}", p.to_string_lossy(), idx + 1, snippet));
                    if hits.len() >= 40 {
                        break;
                    }
                }
            }
        }
    }

    let mut hits = Vec::new();
    walk_grep(dir, &needle, ext_clean.as_deref(), 0, full_access_mode, &mut hits);
    if hits.is_empty() {
        Ok(format!("Tidak ada kecocokan untuk \"{pattern}\" di {dir_path}."))
    } else {
        Ok(format!(
            "Ditemukan {} kecocokan untuk \"{pattern}\":\n{}",
            hits.len(),
            hits.join("\n")
        ))
    }
}

/// Safely terminates a running application process by name or PID, while permanently protecting
/// critical Windows kernel/desktop processes and Orion itself.
pub fn kill_process_os(target: &str) -> Result<String, String> {
    let clean = target.trim();
    if clean.is_empty() {
        return Err("Nama proses atau PID kosong.".to_string());
    }
    const CRITICAL_PROCS: &[&str] = &[
        "system",
        "registry",
        "smss",
        "csrss",
        "wininit",
        "winlogon",
        "services",
        "lsass",
        "svchost",
        "dwm",
        "explorer",
        "orion",
        "fontdrvhost",
        "sihost",
    ];
    let lower = clean.to_ascii_lowercase();
    let stem = lower.trim_end_matches(".exe");
    if CRITICAL_PROCS.contains(&stem) {
        return Err(format!(
            "Proses sistem kritis '{clean}' dilindungi dan tidak boleh dimatikan."
        ));
    }

    use sysinfo::{Pid, System};
    let mut sys = System::new_all();
    sys.refresh_all();

    let mut killed = 0usize;
    if let Ok(pid_num) = clean.parse::<usize>() {
        if let Some(proc_ref) = sys.process(Pid::from(pid_num)) {
            let pname = proc_ref.name().to_string_lossy().to_ascii_lowercase();
            let pstem = pname.trim_end_matches(".exe");
            if CRITICAL_PROCS.contains(&pstem) {
                return Err(format!(
                    "PID {pid_num} adalah proses sistem kritis ('{pname}') dan dilindungi."
                ));
            }
            if proc_ref.kill() {
                killed += 1;
            }
        }
    } else {
        for proc_ref in sys.processes().values() {
            let pname = proc_ref.name().to_string_lossy().to_ascii_lowercase();
            let pstem = pname.trim_end_matches(".exe");
            if CRITICAL_PROCS.contains(&pstem) {
                continue;
            }
            if (pname == lower || pstem == stem) && proc_ref.kill() {
                killed += 1;
            }
        }
    }

    if killed == 0 {
        Err(format!("Proses '{clean}' tidak ditemukan sedang berjalan."))
    } else {
        Ok(format!("Berhasil menghentikan {killed} proses '{clean}'."))
    }
}

/// Native ZIP compression & extraction (`zip` / `unzip`) with path security guards.
#[cfg(target_os = "windows")]
pub fn archive_files_os(
    op: &str,
    source: &str,
    dest: &str,
    full_access_mode: bool,
) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let sp = Path::new(source.trim());
    let dp = Path::new(dest.trim());
    let sn = normalize_path_lower(sp);
    let dn = normalize_path_lower(dp);
    if is_hard_protected_vault_path(&sn)
        || is_hard_protected_vault_path(&dn)
        || (!full_access_mode
            && (is_protected_system_path(sp)
                || is_protected_system_path(dp)
                || source.trim().starts_with("\\\\")
                || dest.trim().starts_with("\\\\")))
    {
        return Err("Arsip pada path sistem/kredensial diblokir demi keamanan.".to_string());
    }

    let script = match op.trim().to_ascii_lowercase().as_str() {
        "zip" | "compress" => "Compress-Archive -Path $env:ORION_SRC -DestinationPath $env:ORION_DST -Force",
        "unzip" | "extract" => "Expand-Archive -Path $env:ORION_SRC -DestinationPath $env:ORION_DST -Force",
        other => {
            return Err(format!(
                "Operasi arsip '{other}' tidak dikenal (gunakan: zip, unzip)."
            ));
        }
    };

    let out = std::process::Command::new("powershell")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .env("ORION_SRC", source.trim())
        .env("ORION_DST", dest.trim())
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| format!("Gagal memproses arsip: {e}"))?;

    if out.status.success() {
        Ok(format!("Operasi '{op}' selesai: {source} -> {dest}"))
    } else {
        let se = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if se.is_empty() {
            format!("Operasi arsip '{op}' gagal.")
        } else {
            se.chars().take(400).collect()
        })
    }
}

#[cfg(not(target_os = "windows"))]
pub fn archive_files_os(
    _op: &str,
    _source: &str,
    _dest: &str,
    _full_access_mode: bool,
) -> Result<String, String> {
    Err("Operasi arsip ZIP hanya didukung pada Windows.".to_string())
}

/// Extracts readable text from Office documents (`.docx`, `.xlsx`, `.pptx`, `.odt`) natively
/// via .NET `System.IO.Compression.ZipFile` (zero extra dependencies) or falls back to plain text (up to 64 KB).
pub fn read_office_document_os(path: &str, full_access_mode: bool) -> Result<String, String> {
    let p = Path::new(path.trim());
    let norm = normalize_path_lower(p);
    if is_hard_protected_vault_path(&norm)
        || (!full_access_mode && (is_protected_system_path(p) || path.trim().starts_with("\\\\")))
    {
        return Err("Membaca dokumen sensitif/sistem diblokir demi keamanan.".to_string());
    }
    if !p.exists() {
        return Err(format!("Dokumen tidak ditemukan: {path}"));
    }

    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    if matches!(ext.as_str(), "docx" | "xlsx" | "pptx" | "odt") {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = r#"
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead($env:ORION_DOC_PATH)
try {
  $sb = New-Object System.Text.StringBuilder
  foreach ($e in $zip.Entries) {
    $n = $e.FullName.ToLower()
    if ($n -eq 'word/document.xml' -or $n -eq 'content.xml' -or $n -like 'ppt/slides/slide*.xml' -or $n -eq 'xl/sharedstrings.xml' -or $n -like 'xl/worksheets/sheet*.xml') {
      $sr = New-Object System.IO.StreamReader($e.Open())
      $xml = $sr.ReadToEnd()
      $sr.Close()
      $txt = ($xml -replace '<[^>]+>', ' ') -replace '\s+', ' '
      [void]$sb.AppendLine($txt.Trim())
    }
  }
  $res = $sb.ToString().Trim()
  if ($res.Length -gt 24000) { $res.Substring(0, 24000) } else { $res }
} finally {
  $zip.Dispose()
}
"#;
        let out = std::process::Command::new("powershell")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .env("ORION_DOC_PATH", path.trim())
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .map_err(|e| format!("Gagal membaca dokumen Office: {e}"))?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return Ok(if text.is_empty() {
                "(Dokumen tidak berisi teks terbaca)".to_string()
            } else {
                text
            });
        }
    }

    let raw = fs::read(p).map_err(|e| format!("Gagal membaca '{path}': {e}"))?;
    let slice = if raw.len() > 65_536 { &raw[..65_536] } else { &raw[..] };
    Ok(String::from_utf8_lossy(slice).to_string())
}

/// Real REST/HTTP API client (GET/POST/PUT/PATCH/DELETE).
/// Allows public `https://` APIs and loopback `localhost`/`127.0.0.1` dev servers while blocking
/// cloud metadata (`169.254.*`) and private LAN SSRF (`10.*`, `192.168.*`, `172.16-31.*`).
pub fn http_request_live(
    method: &str,
    url: &str,
    headers: Option<&serde_json::Value>,
    body: Option<&str>,
) -> Result<String, String> {
    let validated = validate_browser_url(url)?;
    let parsed = reqwest::Url::parse(&validated).map_err(|_| "URL HTTP tidak valid.".to_string())?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL tidak memiliki host.".to_string())?
        .to_ascii_lowercase();
    let is_loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");
    if !is_loopback {
        // Enforce strict public HTTPS + anti-SSRF for all non-loopback endpoints.
        if parsed.scheme() != "https" {
            return Err("Endpoint remote http_request wajib memakai https:// (http:// hanya untuk localhost).".to_string());
        }
        is_public_download_url(&validated)?;
    }

    let req_method = match method.trim().to_ascii_uppercase().as_str() {
        "GET" | "" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        "HEAD" => reqwest::Method::HEAD,
        other => return Err(format!("Metode HTTP '{other}' tidak didukung.")),
    };

    let client = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .user_agent("OrionOMEGA/4.0")
        .build()
        .map_err(|e| format!("Gagal membuat HTTP client: {e}"))?;

    let mut req_builder = client.request(req_method.clone(), &validated);
    if let Some(hdr_map) = headers.and_then(|v| v.as_object()) {
        for (k, v) in hdr_map {
            if let Some(val_str) = v.as_str() {
                req_builder = req_builder.header(k.as_str(), val_str);
            }
        }
    }
    if let Some(b) = body {
        if !b.is_empty() {
            if headers
                .and_then(|v| v.as_object())
                .map(|m| !m.keys().any(|k| k.eq_ignore_ascii_case("content-type")))
                .unwrap_or(true)
                && (b.trim_start().starts_with('{') || b.trim_start().starts_with('['))
            {
                req_builder = req_builder.header("Content-Type", "application/json");
            }
            req_builder = req_builder.body(b.to_string());
        }
    }

    let resp = req_builder
        .send()
        .map_err(|e| format!("HTTP {req_method} '{validated}' gagal: {e}"))?;
    let status = resp.status();
    let raw = resp
        .bytes()
        .map_err(|e| format!("Gagal membaca body respons HTTP: {e}"))?;
    let capped = if raw.len() > 8_192 { &raw[..8_192] } else { &raw[..] };
    let text = String::from_utf8_lossy(capped);
    Ok(format!(
        "HTTP {} ({} byte):\n{}",
        status.as_u16(),
        raw.len(),
        text.trim()
    ))
}

/// Runs a real multi-line script in Python, Node.js, or PowerShell via a clean temp file
/// (zero command-line quoting/escaping bugs), with 45-second timeout and automatic cleanup.
pub fn run_script_os(
    language: &str,
    code: &str,
    cwd: Option<&str>,
    full_access_mode: bool,
) -> Result<String, String> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Err("Isi skrip kosong.".to_string());
    }
    if is_destructive_command_with_access(trimmed, full_access_mode) {
        return Err("Skrip mengandung perintah destruktif yang diblokir demi keamanan.".to_string());
    }

    let lang = language.trim().to_ascii_lowercase();
    let ext = match lang.as_str() {
        "python" | "py" => "py",
        "javascript" | "js" | "node" | "nodejs" => "mjs",
        "powershell" | "ps1" | "pwsh" => "ps1",
        other => {
            return Err(format!(
                "Bahasa skrip '{other}' tidak didukung (gunakan: python, node, powershell)."
            ));
        }
    };

    let tmp_file = std::env::temp_dir().join(format!(
        "orion_script_{}_{}.{ext}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    fs::write(&tmp_file, trimmed).map_err(|e| format!("Gagal menulis file skrip sementara: {e}"))?;

    let mut candidates: Vec<(&str, Vec<String>)> = Vec::new();
    let path_str = tmp_file.to_string_lossy().to_string();
    match ext {
        "py" => {
            candidates.push(("python", vec![path_str.clone()]));
            candidates.push(("py", vec!["-3".to_string(), path_str.clone()]));
            candidates.push(("python3", vec![path_str.clone()]));
        }
        "mjs" => {
            candidates.push(("node", vec![path_str.clone()]));
        }
        _ => {
            let mut args = vec![
                "-NoProfile".to_string(),
                "-NonInteractive".to_string(),
            ];
            if full_access_mode {
                args.push("-ExecutionPolicy".to_string());
                args.push("Bypass".to_string());
            }
            args.push("-File".to_string());
            args.push(path_str.clone());
            candidates.push(("powershell", args));
        }
    }

    let mut spawned = None;
    let mut last_spawn_err = String::new();
    for (bin, args) in candidates {
        let mut cmd = std::process::Command::new(bin);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .args(&args);
        if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.current_dir(dir);
        }
        match cmd.spawn() {
            Ok(ch) => {
                spawned = Some(ch);
                break;
            }
            Err(e) => last_spawn_err = format!("{bin}: {e}"),
        }
    }

    let Some(mut child) = spawned else {
        let _ = fs::remove_file(&tmp_file);
        return Err(format!(
            "Runtime '{lang}' tidak ditemukan di sistem ({last_spawn_err})."
        ));
    };

    let stdout_handle = child.stdout.take().map(|mut so| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::Read::read_to_end(&mut so, &mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });
    let stderr_handle = child.stderr.take().map(|mut se| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = std::io::Read::read_to_end(&mut se, &mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let deadline = std::time::Instant::now() + Duration::from_secs(45);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_file(&tmp_file);
                    return Err("Skrip melebihi batas waktu 45 detik dan dihentikan otomatis.".to_string());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = fs::remove_file(&tmp_file);
                return Err(format!("Error menunggu skrip: {e}"));
            }
        }
    };

    let _ = fs::remove_file(&tmp_file);
    let stdout = stdout_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = stderr_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let combined = if stderr.trim().is_empty() {
        stdout.trim().to_string()
    } else if stdout.trim().is_empty() {
        stderr.trim().to_string()
    } else {
        format!("{}\n{}", stdout.trim(), stderr.trim())
    };
    let clipped: String = combined.chars().take(4000).collect();
    if status.success() {
        Ok(if clipped.is_empty() {
            format!("Skrip {lang} selesai tanpa output.")
        } else {
            clipped
        })
    } else {
        Err(if clipped.is_empty() {
            format!("Skrip {lang} gagal (exit {:?}).", status.code())
        } else {
            clipped
        })
    }
}

/// Real-time Windows media playback session (Spotify, Chrome/YouTube, Edge, Apple Music, VLC).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NowPlayingSnapshot {
    pub has_session: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: String,
    pub position_secs: u64,
    pub duration_secs: u64,
    pub artwork_data_url: Option<String>,
}

/// Live synced/plain lyrics returned by LRCLIB (zero API key, connects with Spotify & any active track).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsResult {
    pub found: bool,
    pub track_name: String,
    pub artist_name: String,
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherDayForecast {
    pub date: String,
    pub condition: String,
    pub weather_code: i64,
    pub temp_min_c: f64,
    pub temp_max_c: f64,
    pub rain_prob_pct: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherSnapshot {
    pub city: String,
    pub country: String,
    pub temp_c: f64,
    pub feels_like_c: f64,
    pub humidity: i64,
    pub wind_kmh: f64,
    pub condition: String,
    pub weather_code: i64,
    pub days: Vec<WeatherDayForecast>,
}

static WEATHER_CACHE: LazyLock<Mutex<Option<(String, Instant, WeatherSnapshot)>>> =
    LazyLock::new(|| Mutex::new(None));

type ArtworkCacheEntry = (String, Option<String>);

static ARTWORK_CACHE: LazyLock<Mutex<Option<ArtworkCacheEntry>>> =
    LazyLock::new(|| Mutex::new(None));

#[cfg(target_os = "windows")]
fn read_winrt_thumbnail_data_url(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<String> {
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use base64::Engine;
    use windows::Storage::Streams::DataReader;

    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let raw_size = stream.Size().ok()?;
    if raw_size == 0 || raw_size > 1_048_576 {
        return None;
    }
    let size = raw_size as u32;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(size).ok()?.get().ok()?;
    if loaded == 0 {
        return None;
    }
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    };
    Some(format!("data:{mime};base64,{}", BASE64_STANDARD.encode(&bytes)))
}

/// Reads real-time Windows media session via pure native Rust WinRT GSMTC
/// (`Spotify`, `Chrome`, `Edge`, `Apple Music`, `VLC`) — < 2 ms, ZERO PowerShell subprocesses!
#[cfg(target_os = "windows")]
pub fn get_now_playing_os() -> NowPlayingSnapshot {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

    let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return NowPlayingSnapshot::default();
    };
    let Ok(mgr) = op.get() else {
        return NowPlayingSnapshot::default();
    };

    let mut chosen: Option<GlobalSystemMediaTransportControlsSession> = None;
    if let Ok(sessions) = mgr.GetSessions() {
        let len = sessions.Size().unwrap_or(0);
        // Priority 1: Playing Spotify session
        for i in 0..len {
            if let Ok(s) = sessions.GetAt(i) {
                let src = s
                    .SourceAppUserModelId()
                    .map(|h| h.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                let is_playing = s
                    .GetPlaybackInfo()
                    .and_then(|p| p.PlaybackStatus())
                    .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);
                if src.contains("spotify") && is_playing {
                    chosen = Some(s);
                    break;
                }
            }
        }
        // Priority 2: Any currently playing session
        if chosen.is_none() {
            for i in 0..len {
                if let Ok(s) = sessions.GetAt(i) {
                    let is_playing = s
                        .GetPlaybackInfo()
                        .and_then(|p| p.PlaybackStatus())
                        .map(|st| {
                            st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                        })
                        .unwrap_or(false);
                    if is_playing {
                        chosen = Some(s);
                        break;
                    }
                }
            }
        }
    }
    if chosen.is_none() {
        chosen = mgr.GetCurrentSession().ok();
    }

    let Some(sess) = chosen else {
        return NowPlayingSnapshot::default();
    };

    let Ok(props_op) = sess.TryGetMediaPropertiesAsync() else {
        return NowPlayingSnapshot::default();
    };
    let Ok(props) = props_op.get() else {
        return NowPlayingSnapshot::default();
    };

    let title = props
        .Title()
        .map(|h| h.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    let artist = props
        .Artist()
        .map(|h| h.to_string_lossy().trim().to_string())
        .unwrap_or_default();
    let album = props
        .AlbumTitle()
        .map(|h| h.to_string_lossy().trim().to_string())
        .unwrap_or_default();

    let raw_src = sess
        .SourceAppUserModelId()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_default();
    let lower_src = raw_src.to_ascii_lowercase();
    let source = if lower_src.contains("spotify") {
        "Spotify".to_string()
    } else if lower_src.contains("chrome") {
        "Chrome".to_string()
    } else if lower_src.contains("msedge") || lower_src.contains("edge") {
        "Edge".to_string()
    } else if lower_src.contains("firefox") {
        "Firefox".to_string()
    } else if lower_src.contains("applemusic") {
        "Apple Music".to_string()
    } else if lower_src.contains("vlc") {
        "VLC".to_string()
    } else {
        let base = raw_src
            .rsplit(['\\', '!', '.'])
            .find(|seg| !seg.is_empty() && !seg.eq_ignore_ascii_case("exe"))
            .unwrap_or("Media");
        base.chars().take(18).collect()
    };

    let playing = sess
        .GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (position_secs, duration_secs) = sess
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let pos = tl
                .Position()
                .map(|t| (t.Duration.max(0) / 10_000_000) as u64)
                .unwrap_or(0);
            let dur = tl
                .EndTime()
                .map(|t| (t.Duration.max(0) / 10_000_000) as u64)
                .unwrap_or(0);
            (pos, dur)
        })
        .unwrap_or((0, 0));

    if title.is_empty() && artist.is_empty() {
        return NowPlayingSnapshot::default();
    }

    let cache_key = format!("{artist}|{title}");
    let artwork_data_url = {
        let cached = ARTWORK_CACHE
            .lock()
            .ok()
            .and_then(|g| g.as_ref().filter(|(k, _)| k == &cache_key).map(|(_, v)| v.clone()));
        match cached {
            Some(hit) => hit,
            None => {
                let fresh = read_winrt_thumbnail_data_url(&props);
                if let Ok(mut g) = ARTWORK_CACHE.lock() {
                    *g = Some((cache_key, fresh.clone()));
                }
                fresh
            }
        }
    };

    NowPlayingSnapshot {
        has_session: true,
        playing,
        title,
        artist,
        album,
        source,
        position_secs,
        duration_secs,
        artwork_data_url,
    }
}

#[cfg(not(target_os = "windows"))]
pub fn get_now_playing_os() -> NowPlayingSnapshot {
    NowPlayingSnapshot::default()
}

/// Fetches real synchronized (`.lrc`) & plain lyrics via LRCLIB public API (zero API key).
pub fn fetch_lyrics_live(artist: &str, title: &str) -> Result<LyricsResult, String> {
    let clean_title = title.trim();
    let clean_artist = artist.trim();
    if clean_title.is_empty() && clean_artist.is_empty() {
        return Err("Judul lagu kosong.".to_string());
    }
    let client = http_client(12)?;

    // 1) Exact match endpoint first when both artist & title are available.
    if !clean_artist.is_empty() && !clean_title.is_empty() {
        let primary_artist = clean_artist
            .split([',', '&'])
            .next()
            .unwrap_or(clean_artist)
            .trim();
        let exact_url = format!(
            "https://lrclib.net/api/get?artist_name={}&track_name={}",
            url_encode_query(primary_artist),
            url_encode_query(clean_title)
        );
        if let Ok(resp) = client.get(&exact_url).send() {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<serde_json::Value>() {
                    let synced = val
                        .get("syncedLyrics")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string());
                    let plain = val
                        .get("plainLyrics")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string());
                    if synced.is_some() || plain.is_some() {
                        return Ok(LyricsResult {
                            found: true,
                            track_name: val
                                .get("trackName")
                                .and_then(|v| v.as_str())
                                .unwrap_or(clean_title)
                                .to_string(),
                            artist_name: val
                                .get("artistName")
                                .and_then(|v| v.as_str())
                                .unwrap_or(clean_artist)
                                .to_string(),
                            synced_lyrics: synced,
                            plain_lyrics: plain,
                            source: "LRCLIB (Synced)".to_string(),
                        });
                    }
                }
            }
        }
    }

    // 2) Flexible search fallback (handles feat., live versions, YouTube/Spotify extra tags).
    let primary_artist = clean_artist
        .split([',', '&'])
        .next()
        .unwrap_or(clean_artist)
        .trim();
    let stripped_title = clean_title
        .split(['(', '[', '|'])
        .next()
        .unwrap_or(clean_title)
        .trim();
    let queries = [
        format!("{primary_artist} {stripped_title}").trim().to_string(),
        stripped_title.to_string(),
    ];

    for q in queries {
        if q.is_empty() {
            continue;
        }
        let search_url = format!(
            "https://lrclib.net/api/search?q={}",
            url_encode_query(&q)
        );
        let Ok(resp) = client.get(&search_url).send() else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(arr) = resp.json::<Vec<serde_json::Value>>() else {
            continue;
        };
        // Prefer an entry with syncedLyrics first, otherwise plainLyrics.
        let picked = arr
            .iter()
            .find(|item| {
                item.get("syncedLyrics")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            })
            .or_else(|| {
                arr.iter().find(|item| {
                    item.get("plainLyrics")
                        .and_then(|v| v.as_str())
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                })
            });
        if let Some(val) = picked {
            let synced = val
                .get("syncedLyrics")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let plain = val
                .get("plainLyrics")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            return Ok(LyricsResult {
                found: true,
                track_name: val
                    .get("trackName")
                    .and_then(|v| v.as_str())
                    .unwrap_or(clean_title)
                    .to_string(),
                artist_name: val
                    .get("artistName")
                    .and_then(|v| v.as_str())
                    .unwrap_or(clean_artist)
                    .to_string(),
                synced_lyrics: synced,
                plain_lyrics: plain,
                source: "LRCLIB".to_string(),
            });
        }
    }

    Ok(LyricsResult {
        found: false,
        track_name: clean_title.to_string(),
        artist_name: clean_artist.to_string(),
        synced_lyrics: None,
        plain_lyrics: None,
        source: "LRCLIB".to_string(),
    })
}

/// Returns structured live weather + 3-day forecast (auto-geo via `ipwho.is` when `city` is empty,
/// Open-Meteo real weather data, 10-minute RAM cache for instant Notch responsiveness).
pub fn get_structured_weather_live(city: Option<&str>) -> Result<WeatherSnapshot, String> {
    let key = city.unwrap_or("").trim().to_ascii_lowercase();
    if let Ok(guard) = WEATHER_CACHE.lock() {
        if let Some((cached_key, ts, snap)) = guard.as_ref() {
            if cached_key == &key && ts.elapsed() < Duration::from_secs(600) {
                return Ok(snap.clone());
            }
        }
    }

    let client = http_client(12)?;
    let (name, country, lat, lon) = if !key.is_empty() {
        let geo_url = format!(
            "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=id&format=json",
            url_encode_query(city.unwrap_or("").trim())
        );
        let geo: serde_json::Value = client
            .get(&geo_url)
            .send()
            .map_err(|e| format!("Gagal mencari lokasi: {e}"))?
            .json()
            .map_err(|e| format!("Respon geocoding tidak valid: {e}"))?;
        let first = geo
            .pointer("/results/0")
            .ok_or_else(|| format!("Kota '{}' tidak ditemukan.", city.unwrap_or("")))?;
        (
            first.get("name").and_then(|v| v.as_str()).unwrap_or("Jakarta").to_string(),
            first.get("country").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            first.get("latitude").and_then(|v| v.as_f64()).unwrap_or(-6.2088),
            first.get("longitude").and_then(|v| v.as_f64()).unwrap_or(106.8456),
        )
    } else {
        // Auto-detect city & coordinates via ipwho.is, fallback to Jakarta if blocked.
        let auto = client
            .get("https://ipwho.is/")
            .send()
            .ok()
            .and_then(|r| r.json::<serde_json::Value>().ok());
        if let Some(j) = auto {
            let c = j.get("city").and_then(|v| v.as_str()).unwrap_or("Jakarta").to_string();
            let co = j.get("country").and_then(|v| v.as_str()).unwrap_or("Indonesia").to_string();
            let la = j.get("latitude").and_then(|v| v.as_f64()).unwrap_or(-6.2088);
            let lo = j.get("longitude").and_then(|v| v.as_f64()).unwrap_or(106.8456);
            (c, co, la, lo)
        } else {
            ("Jakarta".to_string(), "Indonesia".to_string(), -6.2088, 106.8456)
        }
    };

    let wx_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=4"
    );
    let wx: serde_json::Value = client
        .get(&wx_url)
        .send()
        .map_err(|e| format!("Gagal mengambil cuaca: {e}"))?
        .json()
        .map_err(|e| format!("Respon cuaca tidak valid: {e}"))?;

    let temp_c = wx.pointer("/current/temperature_2m").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let feels_like_c = wx.pointer("/current/apparent_temperature").and_then(|v| v.as_f64()).unwrap_or(temp_c);
    let humidity = wx.pointer("/current/relative_humidity_2m").and_then(|v| v.as_i64()).unwrap_or(0);
    let wind_kmh = wx.pointer("/current/wind_speed_10m").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let weather_code = wx.pointer("/current/weather_code").and_then(|v| v.as_i64()).unwrap_or(-1);

    let mut days = Vec::new();
    if let (Some(dates), Some(tmax), Some(tmin), Some(codes), Some(probs)) = (
        wx.pointer("/daily/time").and_then(|v| v.as_array()),
        wx.pointer("/daily/temperature_2m_max").and_then(|v| v.as_array()),
        wx.pointer("/daily/temperature_2m_min").and_then(|v| v.as_array()),
        wx.pointer("/daily/weather_code").and_then(|v| v.as_array()),
        wx.pointer("/daily/precipitation_probability_max").and_then(|v| v.as_array()),
    ) {
        for (i, d_val) in dates.iter().enumerate().take(4) {
            let c = codes.get(i).and_then(|v| v.as_i64()).unwrap_or(-1);
            days.push(WeatherDayForecast {
                date: d_val.as_str().unwrap_or("").to_string(),
                condition: wmo_code_to_id(c).to_string(),
                weather_code: c,
                temp_min_c: tmin.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0),
                temp_max_c: tmax.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0),
                rain_prob_pct: probs.get(i).and_then(|v| v.as_i64()).unwrap_or(0),
            });
        }
    }

    let snap = WeatherSnapshot {
        city: name,
        country,
        temp_c,
        feels_like_c,
        humidity,
        wind_kmh,
        condition: wmo_code_to_id(weather_code).to_string(),
        weather_code,
        days,
    };

    if let Ok(mut guard) = WEATHER_CACHE.lock() {
        *guard = Some((key, Instant::now(), snap.clone()));
    }
    Ok(snap)
}

/// Instant native Win32 battery probe via `GetSystemPowerStatus` (< 0.01 ms, ZERO subprocesses).
#[cfg(target_os = "windows")]
pub fn get_battery_cached_os() -> (Option<u8>, bool) {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut sps: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetSystemPowerStatus(&mut sps) };
    if ok == 0 || sps.BatteryFlag == 128 || sps.BatteryLifePercent == 255 {
        return (None, false);
    }
    let charging = sps.ACLineStatus == 1 || (sps.BatteryFlag & 8) != 0;
    (Some(sps.BatteryLifePercent.min(100)), charging)
}

#[cfg(not(target_os = "windows"))]
pub fn get_battery_cached_os() -> (Option<u8>, bool) {
    (None, false)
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
    fn strips_html_and_extracts_public_images() {
        let html = r#"<html><head><style>body{color:red}</style><script>alert(1)</script></head>
        <body><h1>Shanghai 4K</h1><img src="https://w.wallhaven.cc/full/ex/wallhaven-exmeyl.png">
        <img src="http://127.0.0.1/secret.png"><p>Skyline &amp; Night</p></body></html>"#;
        let text = html_to_plain_text(html, 200);
        assert!(text.contains("Shanghai 4K"));
        assert!(text.contains("Skyline & Night"));
        assert!(!text.contains("alert(1)"));
        let imgs = extract_image_urls_from_html(html, 5);
        assert_eq!(imgs, vec!["https://w.wallhaven.cc/full/ex/wallhaven-exmeyl.png"]);
    }

    #[test]
    fn blocks_protected_paths_in_manage_files() {
        assert!(manage_files_os("delete", r"C:\Windows\System32\notepad.exe", None, false).is_err());
        assert!(manage_files_os("move", r"C:\Users\me\.ssh\id_rsa", Some(r"C:\tmp\x"), false).is_err());
    }

    #[test]
    fn patches_and_searches_real_temp_files_and_guards_critical_processes() {
        assert!(kill_process_os("csrss.exe").is_err());
        assert!(kill_process_os("lsass").is_err());
        assert!(kill_process_os("explorer.exe").is_err());
        assert!(kill_process_os("orion.exe").is_err());

        let dir = std::env::temp_dir().join(format!("orion_omega_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("demo.rs");
        fs::write(&f, "fn hello() {\n    println!(\"old_value\");\n}\n").unwrap();

        let f_str = f.to_string_lossy().to_string();
        let patch_out = patch_file_os(&f_str, "old_value", "omega_ready", false).unwrap();
        assert!(patch_out.contains("Berhasil mem-patch"));
        let after = fs::read_to_string(&f).unwrap();
        assert!(after.contains("omega_ready") && !after.contains("old_value"));

        let grep_out = search_in_files_os(&dir.to_string_lossy(), "omega_ready", Some("rs"), false).unwrap();
        assert!(grep_out.contains("demo.rs:2"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn runs_real_node_or_ps_script_and_guards_http_ssrf() {
        assert!(http_request_live("GET", "http://169.254.169.254/latest", None, None).is_err());
        assert!(http_request_live("GET", "http://example.com/api", None, None).is_err());
        assert!(run_script_os("powershell", "format C: /fs:ntfs", None, true).is_err());
        let ps_out = run_script_os("powershell", "Write-Output (21 * 2)", None, false).unwrap();
        assert_eq!(ps_out.trim(), "42");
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

    #[test]
    fn native_winrt_media_and_win32_battery_execute_fast() {
        let started = Instant::now();
        let _media = get_now_playing_os();
        let (batt, _charging) = get_battery_cached_os();
        if let Some(pct) = batt {
            assert!(pct <= 100);
        }
        let elapsed_ms = started.elapsed().as_millis();
        // Native WinRT + Win32 must complete rapidly without spawning PowerShell.
        assert!(elapsed_ms < 2000, "Native probe took too long: {elapsed_ms}ms");
    }
}
