//! Lapisan 1 Auto-Privacy Protect: Active Window & Context Guard.
//! Checks active window title + process/app name BEFORE capturing/sending frames.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveWindowInfo {
    pub title: String,
    pub app_name: String,
    pub process_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrivacyVerdict {
    pub is_sensitive: bool,
    pub matched_reason: Option<String>,
}

const SENSITIVE_APPS: &[&str] = &[
    "1password",
    "bitwarden",
    "keepass",
    "dashlane",
    "lastpass",
    "whatsapp",
    "telegram",
    "signal",
];

const SENSITIVE_TITLE_KEYWORDS: &[&str] = &[
    "inprivate",
    "incognito",
    "private browsing",
    "internet banking",
    "mobile banking",
    "sign in",
    "login",
    "checkout",
    "otp",
    "one-time password",
    "verification code",
    "kode verifikasi",
    "password manager",
    "bitwarden",
    "1password",
    "keepass",
    "dashlane",
];

/// Evaluates whether an active window should pause auto-capture while Auto-Privacy Protect is ON.
pub fn evaluate_window_privacy(info: &ActiveWindowInfo, custom_apps: &[String]) -> PrivacyVerdict {
    let app_lower = info.app_name.to_ascii_lowercase();
    let path_lower = info.process_path.to_ascii_lowercase();
    let title_lower = info.title.to_ascii_lowercase();

    for app in SENSITIVE_APPS {
        if app_lower.contains(app) || path_lower.contains(app) {
            return PrivacyVerdict {
                is_sensitive: true,
                matched_reason: Some(format!("Aplikasi sensitif: {}", info.app_name)),
            };
        }
    }

    for custom in custom_apps {
        let needle = custom.trim().to_ascii_lowercase();
        if !needle.is_empty()
            && (app_lower.contains(&needle)
                || path_lower.contains(&needle)
                || title_lower.contains(&needle))
        {
            return PrivacyVerdict {
                is_sensitive: true,
                matched_reason: Some(format!("Filter privasi kustom: {custom}")),
            };
        }
    }

    for kw in SENSITIVE_TITLE_KEYWORDS {
        if title_lower.contains(kw) {
            return PrivacyVerdict {
                is_sensitive: true,
                matched_reason: Some(format!("Konteks sensitif terdeteksi ({kw})")),
            };
        }
    }

    PrivacyVerdict {
        is_sensitive: false,
        matched_reason: None,
    }
}

/// Reads the current foreground window metadata via `active-win-pos-rs`.
pub fn current_active_window() -> Option<ActiveWindowInfo> {
    let win = active_win_pos_rs::get_active_window().ok()?;
    Some(ActiveWindowInfo {
        title: win.title,
        app_name: win.app_name,
        process_path: win.process_path.to_string_lossy().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_password_managers_and_incognito() {
        let win = ActiveWindowInfo {
            title: "Bank Login - InPrivate".to_string(),
            app_name: "msedge.exe".to_string(),
            process_path: "C:\\Edge\\msedge.exe".to_string(),
        };
        assert!(evaluate_window_privacy(&win, &[]).is_sensitive);
    }

    #[test]
    fn allows_normal_coding_window() {
        let win = ActiveWindowInfo {
            title: "main.rs - ORION - Visual Studio Code".to_string(),
            app_name: "Code.exe".to_string(),
            process_path: "C:\\VSCode\\Code.exe".to_string(),
        };
        assert!(!evaluate_window_privacy(&win, &[]).is_sensitive);
    }

    #[test]
    fn honors_custom_sensitive_app_list() {
        let win = ActiveWindowInfo {
            title: "Internal Dashboard".to_string(),
            app_name: "MyFinanceApp.exe".to_string(),
            process_path: "C:\\Apps\\MyFinanceApp.exe".to_string(),
        };
        assert!(evaluate_window_privacy(&win, &["MyFinanceApp".to_string()]).is_sensitive);
    }
}
