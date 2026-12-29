//! Lapisan 2 Auto-Privacy Protect: Local PII Detection & Redaction.
//! Runs strictly on-device via `regex` before any text leaves for cloud LLM APIs.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionReport {
    pub redacted_text: String,
    pub total_redactions: usize,
    pub categories: Vec<String>,
}

static RE_API_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:sk-[a-zA-Z0-9_-]{20,}|gsk_[a-zA-Z0-9_-]{20,}|xai-[a-zA-Z0-9_-]{20,}|hf_[a-zA-Z0-9]{20,}|AIza[0-9A-Za-z\-_]{30,}|ghp_[a-zA-Z0-9]{30,}|github_pat_[a-zA-Z0-9_]{20,}|Bearer\s+[A-Za-z0-9\-._~+/]+=*)")
        .expect("valid api key regex")
});

static RE_CARD_CANDIDATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:\d[ -]*?){13,19}\b").expect("valid card regex"));

static RE_SENSITIVE_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(rekening|norek|pin|cvv|otp|kode\s*otp|verification\s*code)\b(\s*[:=-]?\s*)(\d{4,18})")
        .expect("valid sensitive keyword regex")
});

static RE_NIK_16: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d{16}\b").expect("valid NIK regex"));

static RE_PHONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:\+62|\+63|\+86|\+1|08)\d[\d\s-]{7,13}\d").expect("valid phone regex")
});

static RE_EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}\b").expect("valid email regex")
});

/// Standard Luhn checksum validation for credit/debit card numbers.
pub fn is_valid_luhn(digits: &str) -> bool {
    let nums: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if nums.len() < 13 || nums.len() > 19 {
        return false;
    }
    let mut sum = 0;
    let mut double = false;
    for &d in nums.iter().rev() {
        let val = if double {
            let x = d * 2;
            if x > 9 { x - 9 } else { x }
        } else {
            d
        };
        sum += val;
        double = !double;
    }
    sum % 10 == 0
}

/// Redacts sensitive secrets & PII locally before outbound API transmission.
pub fn redact_pii(input: &str, redact_emails: bool) -> RedactionReport {
    let mut text = input.to_string();
    let mut total = 0usize;
    let mut categories = Vec::new();

    let count_api = RE_API_KEY.find_iter(&text).count();
    if count_api > 0 {
        text = RE_API_KEY
            .replace_all(&text, "[REDACTED_API_KEY]")
            .into_owned();
        total += count_api;
        categories.push("API_KEY".to_string());
    }

    let mut card_hits = 0usize;
    text = RE_CARD_CANDIDATE
        .replace_all(&text, |caps: &regex::Captures<'_>| {
            let raw = &caps[0];
            let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
            if is_valid_luhn(&digits) {
                card_hits += 1;
                "[REDACTED_CARD]".to_string()
            } else {
                raw.to_string()
            }
        })
        .into_owned();
    if card_hits > 0 {
        total += card_hits;
        categories.push("CARD".to_string());
    }

    let count_sens = RE_SENSITIVE_NUMBER.find_iter(&text).count();
    if count_sens > 0 {
        text = RE_SENSITIVE_NUMBER
            .replace_all(&text, |caps: &regex::Captures<'_>| {
                format!("{}{}[REDACTED_SECRET_NUM]", &caps[1], &caps[2])
            })
            .into_owned();
        total += count_sens;
        categories.push("OTP_BANK".to_string());
    }

    let count_nik = RE_NIK_16.find_iter(&text).count();
    if count_nik > 0 {
        text = RE_NIK_16.replace_all(&text, "[REDACTED_NIK]").into_owned();
        total += count_nik;
        categories.push("NIK".to_string());
    }

    let count_phone = RE_PHONE.find_iter(&text).count();
    if count_phone > 0 {
        text = RE_PHONE.replace_all(&text, "[REDACTED_PHONE]").into_owned();
        total += count_phone;
        categories.push("PHONE".to_string());
    }

    if redact_emails {
        let count_email = RE_EMAIL.find_iter(&text).count();
        if count_email > 0 {
            text = RE_EMAIL.replace_all(&text, "[REDACTED_EMAIL]").into_owned();
            total += count_email;
            categories.push("EMAIL".to_string());
        }
    }

    RedactionReport {
        redacted_text: text,
        total_redactions: total,
        categories,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_api_keys_otp_nik_phone_and_luhn_card() {
        let sample = "Key sk-abcdefghijklmnopqrstuvwxyz1234 OTP: 482910 NIK 3174012345678901 HP +6281234567890 Card 4532-0151-1283-0366 email test@example.com";
        let report = redact_pii(sample, true);
        assert!(report.redacted_text.contains("[REDACTED_API_KEY]"));
        assert!(report.redacted_text.contains("[REDACTED_SECRET_NUM]"));
        assert!(report.redacted_text.contains("[REDACTED_NIK]"));
        assert!(report.redacted_text.contains("[REDACTED_PHONE]"));
        assert!(report.redacted_text.contains("[REDACTED_CARD]"));
        assert!(report.redacted_text.contains("[REDACTED_EMAIL]"));
        assert!(!report.redacted_text.contains("482910"));
        assert!(report.total_redactions >= 6);
    }

    #[test]
    fn keeps_non_luhn_numbers_and_ordinary_code_intact() {
        let code = "let port = 1420; let sum = 1234567890123;";
        let report = redact_pii(code, false);
        assert_eq!(report.total_redactions, 0);
        assert_eq!(report.redacted_text, code);
    }

    #[test]
    fn redacts_groq_xai_and_hf_keys() {
        let sample = "gsk_1234567890abcdefghij1234 xai-1234567890abcdefghij1234 hf_1234567890abcdefghij1234";
        let report = redact_pii(sample, false);
        assert_eq!(report.total_redactions, 3);
        assert!(!report.redacted_text.contains("gsk_"));
        assert!(!report.redacted_text.contains("xai-"));
        assert!(!report.redacted_text.contains("hf_"));
    }
}
