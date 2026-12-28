use keyring::{Entry, Error as KeyringError};

const SERVICE_NAME: &str = "dev.orion.companion";

fn entry_for(provider_id: &str) -> Result<Entry, String> {
    let account = format!("api_key:{provider_id}");
    Entry::new(SERVICE_NAME, &account).map_err(|e| format!("Keychain error: {e}"))
}

/// Stores an API key securely inside the OS Credential Manager / Keychain.
/// Never written to plaintext files or localStorage.
pub fn store_api_key(provider_id: &str, api_key: &str) -> Result<String, String> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        return Err("API key tidak boleh kosong.".to_string());
    }
    let entry = entry_for(provider_id)?;
    entry
        .set_password(trimmed)
        .map_err(|e| format!("Gagal menyimpan API key ke OS Keychain: {e}"))?;
    Ok(mask_api_key(trimmed))
}

/// Reads an API key strictly inside the Rust backend for outbound AI calls.
pub fn load_api_key(provider_id: &str) -> Result<Option<String>, String> {
    let entry = entry_for(provider_id)?;
    match entry.get_password() {
        Ok(key) => {
            if key.trim().is_empty() {
                Ok(None)
            } else {
                Ok(Some(key))
            }
        }
        Err(KeyringError::NoEntry) => Ok(None),
        Err(e) => Err(format!("Gagal membaca API key dari OS Keychain: {e}")),
    }
}

pub fn delete_api_key(provider_id: &str) -> Result<(), String> {
    let entry = entry_for(provider_id)?;
    match entry.delete_credential() {
        Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
        Err(e) => Err(format!("Gagal menghapus API key dari OS Keychain: {e}")),
    }
}

pub fn has_api_key(provider_id: &str) -> bool {
    matches!(load_api_key(provider_id), Ok(Some(_)))
}

pub fn get_masked_api_key(provider_id: &str) -> Option<String> {
    load_api_key(provider_id)
        .ok()
        .flatten()
        .map(|k| mask_api_key(&k))
}

/// Produces a safe masked display string like `AIza••••••9xK`.
pub fn mask_api_key(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 3..].iter().collect();
    format!("{prefix}••••••{suffix}")
}

#[cfg(test)]
mod tests {
    use super::mask_api_key;

    #[test]
    fn masks_long_key_without_exposing_secret() {
        let masked = mask_api_key("AIzaSyABCDEF123456789xK");
        assert_eq!(masked, "AIza••••••9xK");
    }

    #[test]
    fn masks_short_key_completely() {
        assert_eq!(mask_api_key("secret"), "••••••••");
    }
}
