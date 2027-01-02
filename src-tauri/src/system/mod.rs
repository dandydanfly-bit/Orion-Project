//! System Specs Reader & Local AI Auto-Discovery (`v2.0`).
//! Strictly read-only & local: scans OS/CPU/RAM/Disk/GPU and probes ONLY localhost AI servers
//! (`Ollama`, `LM Studio`, `LocalAI`, `Jan`, `vLLM`, `llama.cpp`) with tight timeouts.

pub mod sensors;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};

use crate::state::ProviderKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSpecsSnapshot {
    pub os_name: String,
    pub os_version: String,
    pub arch: String,
    pub hostname: String,
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub total_ram_gb: f64,
    pub available_ram_gb: f64,
    pub used_ram_pct: f64,
    pub disk_total_gb: f64,
    pub disk_free_gb: f64,
    pub gpu_name: Option<String>,
    pub recommended_local_tier: String,
    pub recommended_model: String,
    pub summary_line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalModelInfo {
    pub name: String,
    pub size_gb: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalAiInstance {
    pub id: String,
    pub label: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub installed_on_disk: bool,
    pub running: bool,
    pub models: Vec<LocalModelInfo>,
    pub install_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalAiDiscoveryReport {
    pub system: SystemSpecsSnapshot,
    pub local_ais: Vec<LocalAiInstance>,
    pub scanned_at_unix: u64,
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn recommend_local_model(total_ram_gb: f64) -> (String, String) {
    if total_ram_gb >= 30.0 {
        ("14B–32B".to_string(), "qwen2.5-coder:14b".to_string())
    } else if total_ram_gb >= 15.0 {
        ("7B–8B".to_string(), "qwen2.5-coder:7b".to_string())
    } else if total_ram_gb >= 7.5 {
        ("3B–4B".to_string(), "llama3.2:3b".to_string())
    } else {
        ("1B–2B".to_string(), "llama3.2:1b".to_string())
    }
}

#[cfg(target_os = "windows")]
pub fn detect_gpu_name() -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
    };

    static GPU_CACHE: OnceLock<Option<String>> = OnceLock::new();
    GPU_CACHE
        .get_or_init(|| {
            let mut names: Vec<String> = Vec::new();
            let val_name: Vec<u16> = "DriverDesc\0".encode_utf16().collect();
            for idx in 0..8u32 {
                let subkey = format!(
                    "SYSTEM\\CurrentControlSet\\Control\\Class\\{{4d36e968-e325-11ce-bfc1-08002be10318}}\\{idx:04}\0"
                );
                let subkey_w: Vec<u16> = subkey.encode_utf16().collect();
                let mut hkey: HKEY = std::ptr::null_mut();
                let status = unsafe {
                    RegOpenKeyExW(
                        HKEY_LOCAL_MACHINE,
                        subkey_w.as_ptr(),
                        0,
                        KEY_READ,
                        &mut hkey,
                    )
                };
                if status != 0 || hkey.is_null() {
                    continue;
                }
                let mut reg_type: u32 = 0;
                let mut buf = vec![0u16; 256];
                let mut byte_len = (buf.len() * 2) as u32;
                let q = unsafe {
                    RegQueryValueExW(
                        hkey,
                        val_name.as_ptr(),
                        std::ptr::null_mut(),
                        &mut reg_type,
                        buf.as_mut_ptr() as *mut u8,
                        &mut byte_len,
                    )
                };
                unsafe {
                    RegCloseKey(hkey);
                }
                if q == 0 && reg_type == REG_SZ && byte_len >= 2 {
                    let units = (byte_len as usize / 2).min(buf.len());
                    let s = String::from_utf16_lossy(&buf[..units])
                        .trim_end_matches('\0')
                        .trim()
                        .to_string();
                    let lower = s.to_ascii_lowercase();
                    if !s.is_empty()
                        && !lower.contains("microsoft basic")
                        && !names.iter().any(|existing| existing.eq_ignore_ascii_case(&s))
                    {
                        names.push(s);
                    }
                }
            }
            if names.is_empty() {
                None
            } else {
                Some(names.join(" / "))
            }
        })
        .clone()
}

#[cfg(not(target_os = "windows"))]
pub fn detect_gpu_name() -> Option<String> {
    None
}

/// Reads current hardware & OS specifications without admin rights or heavy process scans.
pub fn collect_system_specs() -> SystemSpecsSnapshot {
    let mut sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_memory(MemoryRefreshKind::everything())
            .with_cpu(CpuRefreshKind::nothing().with_cpu_usage()),
    );
    sys.refresh_memory();
    sys.refresh_cpu_list(CpuRefreshKind::nothing());

    let os_name = System::name().unwrap_or_else(|| std::env::consts::OS.to_string());
    let os_version = System::os_version().unwrap_or_default();
    let arch = std::env::consts::ARCH.to_string();
    let hostname = System::host_name().unwrap_or_else(|| "desktop".to_string());

    let cpu_brand = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown CPU".to_string());
    let cpu_cores = sys.cpus().len().max(1);

    let total_ram_gb = round1(sys.total_memory() as f64 / 1_073_741_824.0);
    let available_ram_gb = round1(sys.available_memory() as f64 / 1_073_741_824.0);
    let used_ram_pct = if total_ram_gb > 0.0 {
        round1(((total_ram_gb - available_ram_gb).max(0.0) / total_ram_gb) * 100.0)
    } else {
        0.0
    };

    let disks = Disks::new_with_refreshed_list();
    let (disk_total_gb, disk_free_gb) = disks
        .iter()
        .max_by_key(|d| d.total_space())
        .map(|d| {
            (
                round1(d.total_space() as f64 / 1_073_741_824.0),
                round1(d.available_space() as f64 / 1_073_741_824.0),
            )
        })
        .unwrap_or((0.0, 0.0));

    let gpu_name = detect_gpu_name();
    let (recommended_local_tier, recommended_model) = recommend_local_model(total_ram_gb);

    let gpu_part = gpu_name
        .as_deref()
        .map(|g| format!(", GPU {g}"))
        .unwrap_or_default();
    let summary_line = format!(
        "{os_name} {os_version} ({arch}), CPU {cpu_brand} ({cpu_cores} core), RAM {total_ram_gb:.1} GB (tersedia {available_ram_gb:.1} GB), Disk kosong {disk_free_gb:.1} GB{gpu_part}. Rekomendasi AI lokal: {recommended_local_tier} ({recommended_model})."
    );

    SystemSpecsSnapshot {
        os_name,
        os_version,
        arch,
        hostname,
        cpu_brand,
        cpu_cores,
        total_ram_gb,
        available_ram_gb,
        used_ram_pct,
        disk_total_gb,
        disk_free_gb,
        gpu_name,
        recommended_local_tier,
        recommended_model,
        summary_line,
    }
}

fn user_home() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn has_dir(rel: &str) -> bool {
    user_home()
        .map(|h| h.join(rel).exists())
        .unwrap_or(false)
}

fn count_ollama_manifest_models() -> Vec<LocalModelInfo> {
    let Some(base) = user_home().map(|h| h.join(".ollama").join("models").join("manifests")) else {
        return Vec::new();
    };
    if !base.exists() {
        return Vec::new();
    }
    let mut found = Vec::new();
    fn walk(root: &std::path::Path, dir: &std::path::Path, depth: usize, out: &mut Vec<LocalModelInfo>) {
        if depth > 8 || out.len() >= 128 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if out.len() >= 128 {
                break;
            }
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, depth + 1, out);
            } else if let Ok(rel) = path.strip_prefix(root) {
                let parts: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect();
                // Typical manifest path: registry.ollama.ai/library/<model>/<tag>
                if parts.len() >= 2 {
                    let tag = &parts[parts.len() - 1];
                    let model = &parts[parts.len() - 2];
                    let name = if tag == "latest" {
                        model.clone()
                    } else {
                        format!("{model}:{tag}")
                    };
                    if !out.iter().any(|m| m.name == name) {
                        out.push(LocalModelInfo {
                            name,
                            size_gb: None,
                        });
                    }
                }
            }
        }
    }
    walk(&base, &base, 0, &mut found);
    found
}

fn scan_lmstudio_gguf_models() -> Vec<LocalModelInfo> {
    let candidates = [
        ".lmstudio/models",
        ".cache/lm-studio/models",
    ];
    let mut found = Vec::new();
    for rel in candidates {
        let Some(dir) = user_home().map(|h| h.join(rel)) else {
            continue;
        };
        if !dir.exists() {
            continue;
        }
        fn walk_gguf(dir: &std::path::Path, depth: usize, out: &mut Vec<LocalModelInfo>) {
            if depth > 8 || out.len() >= 128 {
                return;
            }
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                if out.len() >= 128 {
                    break;
                }
                let path = entry.path();
                if path.is_dir() {
                    walk_gguf(&path, depth + 1, out);
                } else if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                    if ext.eq_ignore_ascii_case("gguf") {
                        let name = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("local-model")
                            .to_string();
                        let size_gb = std::fs::metadata(&path)
                            .ok()
                            .map(|m| round1(m.len() as f64 / 1_073_741_824.0));
                        if !out.iter().any(|m| m.name == name) {
                            out.push(LocalModelInfo { name, size_gb });
                        }
                    }
                }
            }
        }
        walk_gguf(&dir, 0, &mut found);
    }
    found
}

async fn probe_ollama_api(client: &reqwest::Client) -> Option<Vec<LocalModelInfo>> {
    let res = client
        .get("http://127.0.0.1:11434/api/tags")
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let val: Value = res.json().await.ok()?;
    let models = val
        .get("models")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let name = item.get("name")?.as_str()?.to_string();
                    let size_gb = item
                        .get("size")
                        .and_then(|v| v.as_u64())
                        .map(|b| round1(b as f64 / 1_073_741_824.0));
                    Some(LocalModelInfo { name, size_gb })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(models)
}

async fn probe_openai_models_api(client: &reqwest::Client, url: &str) -> Option<Vec<LocalModelInfo>> {
    let res = client.get(url).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let val: Value = res.json().await.ok()?;
    let models = val
        .get("data")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let name = item.get("id")?.as_str()?.to_string();
                    Some(LocalModelInfo {
                        name,
                        size_gb: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(models)
}

/// Scans hardware specs and concurrently probes local AI servers (`1.2s` tight timeout).
pub async fn discover_local_ai() -> LocalAiDiscoveryReport {
    let system = tokio::task::spawn_blocking(collect_system_specs)
        .await
        .unwrap_or_else(|_| SystemSpecsSnapshot {
            os_name: std::env::consts::OS.to_string(),
            os_version: String::new(),
            arch: std::env::consts::ARCH.to_string(),
            hostname: "desktop".to_string(),
            cpu_brand: "Unknown".to_string(),
            cpu_cores: 1,
            total_ram_gb: 0.0,
            available_ram_gb: 0.0,
            used_ram_pct: 0.0,
            disk_total_gb: 0.0,
            disk_free_gb: 0.0,
            gpu_name: None,
            recommended_local_tier: "1B–3B".to_string(),
            recommended_model: "llama3.2:1b".to_string(),
            summary_line: "Info sistem tidak tersedia.".to_string(),
        });

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_millis(800))
        .timeout(Duration::from_millis(1200))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let (ollama_live, lmstudio_live, llamacpp_live, jan_live, vllm_live) = tokio::join!(
        probe_ollama_api(&client),
        probe_openai_models_api(&client, "http://127.0.0.1:1234/v1/models"),
        probe_openai_models_api(&client, "http://127.0.0.1:8080/v1/models"),
        probe_openai_models_api(&client, "http://127.0.0.1:1337/v1/models"),
        probe_openai_models_api(&client, "http://127.0.0.1:8000/v1/models"),
    );

    let ollama_disk = has_dir(".ollama");
    let lmstudio_disk = has_dir(".lmstudio") || has_dir(".cache/lm-studio");
    let jan_disk = has_dir("jan");

    let ollama_models = ollama_live.clone().unwrap_or_else(count_ollama_manifest_models);
    let lmstudio_models = lmstudio_live.clone().unwrap_or_else(scan_lmstudio_gguf_models);

    let local_ais = vec![
        LocalAiInstance {
            id: "ollama".to_string(),
            label: "Ollama (Local)".to_string(),
            kind: ProviderKind::Ollama,
            base_url: "http://localhost:11434/v1".to_string(),
            installed_on_disk: ollama_disk || ollama_live.is_some(),
            running: ollama_live.is_some(),
            models: ollama_models,
            install_hint: if ollama_disk {
                "Terdeteksi di disk — jalankan 'ollama serve' untuk mengaktifkan.".to_string()
            } else {
                "Gratis & offline: install di https://ollama.com".to_string()
            },
        },
        LocalAiInstance {
            id: "lmstudio".to_string(),
            label: "LM Studio (Local)".to_string(),
            kind: ProviderKind::Ollama,
            base_url: "http://localhost:1234/v1".to_string(),
            installed_on_disk: lmstudio_disk || lmstudio_live.is_some(),
            running: lmstudio_live.is_some(),
            models: lmstudio_models,
            install_hint: if lmstudio_disk {
                "Terdeteksi di disk — nyalakan Local Server (port 1234) di LM Studio.".to_string()
            } else {
                "Install GUI lokal gratis di https://lmstudio.ai".to_string()
            },
        },
        LocalAiInstance {
            id: "llamacpp".to_string(),
            label: "llama.cpp / LocalAI".to_string(),
            kind: ProviderKind::Ollama,
            base_url: "http://localhost:8080/v1".to_string(),
            installed_on_disk: llamacpp_live.is_some(),
            running: llamacpp_live.is_some(),
            models: llamacpp_live.unwrap_or_default(),
            install_hint: "Jalankan server OpenAI-compatible di port 8080.".to_string(),
        },
        LocalAiInstance {
            id: "jan".to_string(),
            label: "Jan AI (Local)".to_string(),
            kind: ProviderKind::Ollama,
            base_url: "http://localhost:1337/v1".to_string(),
            installed_on_disk: jan_disk || jan_live.is_some(),
            running: jan_live.is_some(),
            models: jan_live.unwrap_or_default(),
            install_hint: "Aktifkan Local API Server Jan di port 1337.".to_string(),
        },
        LocalAiInstance {
            id: "vllm".to_string(),
            label: "vLLM (Local)".to_string(),
            kind: ProviderKind::Ollama,
            base_url: "http://localhost:8000/v1".to_string(),
            installed_on_disk: vllm_live.is_some(),
            running: vllm_live.is_some(),
            models: vllm_live.unwrap_or_default(),
            install_hint: "Jalankan vLLM OpenAI-compatible server di port 8000.".to_string(),
        },
    ];

    let scanned_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    LocalAiDiscoveryReport {
        system,
        local_ais,
        scanned_at_unix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommends_sensible_local_model_tiers() {
        assert_eq!(recommend_local_model(32.0).0, "14B–32B");
        assert_eq!(recommend_local_model(16.0).0, "7B–8B");
        assert_eq!(recommend_local_model(8.0).0, "3B–4B");
        assert_eq!(recommend_local_model(4.0).0, "1B–2B");
    }

    #[test]
    fn collects_real_system_specs_safely() {
        let specs = collect_system_specs();
        assert!(!specs.os_name.is_empty());
        assert!(specs.cpu_cores >= 1);
        assert!(specs.total_ram_gb > 0.0);
        assert!(!specs.summary_line.is_empty());
    }
}
