use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::sync::OnceLock;
use zip::ZipArchive;

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiscoveredAuthKey {
    pub key_hex: String,
    pub source_file_name: String,
    pub matched_field: String,
    pub related_mac: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AuthKeyScanResult {
    pub scanned_files_count: u32,
    pub candidates: Vec<DiscoveredAuthKey>,
    pub status_message: String,
    pub is_error: bool,
}

fn key_patterns() -> &'static Vec<(&'static str, Regex)> {
    static PATS: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    PATS.get_or_init(|| {
        vec![
            (
                "encrypt_key",
                Regex::new(r#"(?i)encrypt_?key["']?\s*[:=]\s*["']?(?:0x)?([0-9a-f]{32})["']?"#).unwrap(),
            ),
            (
                "auth_key",
                Regex::new(r#"(?i)auth_?key["']?\s*[:=]\s*["']?(?:0x)?([0-9a-f]{32})["']?"#).unwrap(),
            ),
            (
                "token",
                Regex::new(r#"(?i)\btoken["']?\s*[:=]\s*["']?(?:0x)?([0-9a-f]{32})["']?"#).unwrap(),
            ),
            (
                "bt_key",
                Regex::new(r#"(?i)bt_?key["']?\s*[:=]\s*["']?(?:0x)?([0-9a-f]{32})["']?"#).unwrap(),
            ),
            (
                "bind_key",
                Regex::new(r#"(?i)bind_?key["']?\s*[:=]\s*["']?(?:0x)?([0-9a-f]{32})["']?"#).unwrap(),
            ),
        ]
    })
}

fn mac_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([0-9A-Fa-f]{2}(?::[0-9A-Fa-f]{2}){5})").unwrap())
}

/// Scans a user-picked log file (`.log`, `.txt`, `.json`) or `.zip` wearable log archive
/// from iOS Files app to extract Xiaomi Mi Band Auth Keys.
pub fn scan_auth_key_bytes(file_name: &str, data: &[u8]) -> AuthKeyScanResult {
    let mut found: HashMap<String, DiscoveredAuthKey> = HashMap::new();
    let mut scanned_count = 0u32;

    if file_name.to_lowercase().ends_with(".zip") {
        let cursor = Cursor::new(data);
        if let Ok(mut archive) = ZipArchive::new(cursor) {
            let max_entries = archive.len().min(40);
            for i in 0..max_entries {
                if let Ok(entry) = archive.by_index(i) {
                    let name = entry.name().to_string();
                    let lower = name.to_lowercase();
                    if !entry.is_dir()
                        && (lower.ends_with(".log")
                            || lower.ends_with(".txt")
                            || lower.ends_with(".json")
                            || lower.contains("transfer")
                            || lower.contains("xiaomifit"))
                    {
                        let mut buf = Vec::new();
                        if entry.take(8 * 1024 * 1024).read_to_end(&mut buf).is_ok() {
                            scanned_count += 1;
                            let text = String::from_utf8_lossy(&buf);
                            let short = name.rsplit('/').next().unwrap_or(&name);
                            let label = format!("{}/{}", file_name, short);
                            scan_text(&text, &label, &mut found);
                        }
                    }
                }
            }
        }
    } else {
        scanned_count = 1;
        let cap = data.len().min(8 * 1024 * 1024);
        let text = String::from_utf8_lossy(&data[..cap]);
        scan_text(&text, file_name, &mut found);
    }

    let mut candidates: Vec<DiscoveredAuthKey> = found.into_values().collect();
    candidates.sort_by(|a, b| {
        let a_pri = matches!(a.matched_field.as_str(), "encrypt_key" | "auth_key");
        let b_pri = matches!(b.matched_field.as_str(), "encrypt_key" | "auth_key");
        b_pri.cmp(&a_pri).then_with(|| a.source_file_name.cmp(&b.source_file_name))
    });

    if candidates.is_empty() {
        AuthKeyScanResult {
            scanned_files_count: scanned_count,
            candidates,
            status_message: format!(
                "Đã quét {} tệp nhưng chưa thấy Auth Key. Hãy chọn tệp log xuất từ Mi Fitness.",
                scanned_count
            ),
            is_error: true,
        }
    } else {
        let top = &candidates[0];
        let msg = if candidates.len() == 1 {
            format!("Đã tìm thấy Auth Key ({}) trong {}", top.matched_field, top.source_file_name)
        } else {
            format!(
                "Tìm thấy {} khóa trong {} tệp · Ưu tiên từ {}",
                candidates.len(),
                scanned_count,
                top.source_file_name
            )
        };
        AuthKeyScanResult {
            scanned_files_count: scanned_count,
            candidates,
            status_message: msg,
            is_error: false,
        }
    }
}

fn scan_text(text: &str, file_name: &str, found: &mut HashMap<String, DiscoveredAuthKey>) {
    let mut last_mac: Option<String> = None;
    for line in text.lines() {
        if let Some(m) = mac_regex().find(line) {
            last_mac = Some(m.as_str().to_string());
        }
        let lower = line.to_lowercase();
        if !lower.contains("key") && !lower.contains("token") {
            continue;
        }
        for (field, regex) in key_patterns() {
            for caps in regex.captures_iter(line) {
                if let Some(m) = caps.get(1) {
                    let candidate = m.as_str().to_lowercase();
                    if is_plausible_key(&candidate) && !found.contains_key(&candidate) {
                        let line_mac = mac_regex()
                            .find(line)
                            .map(|x| x.as_str().to_string())
                            .or_else(|| last_mac.clone());
                        found.insert(
                            candidate.clone(),
                            DiscoveredAuthKey {
                                key_hex: candidate,
                                source_file_name: file_name.to_string(),
                                matched_field: (*field).to_string(),
                                related_mac: line_mac,
                            },
                        );
                    }
                }
            }
        }
    }
}

fn is_plausible_key(hex: &str) -> bool {
    if hex.len() != 32 {
        return false;
    }
    if hex.bytes().all(|b| b == b'0') || hex.bytes().all(|b| b == b'f') {
        return false;
    }
    let unique: HashSet<u8> = hex.bytes().collect();
    unique.len() >= 4
}
