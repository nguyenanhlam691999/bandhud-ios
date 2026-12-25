use crate::routes_api::BandHudError;
use aes::cipher::{KeyIvInit, StreamCipher};
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::Mutex;
use zip::ZipArchive;

type HmacSha256 = Hmac<Sha256>;
type Aes128Ctr = ctr::Ctr128BE<aes::Aes128>;

pub const MAGIC_BYTE: u8 = 0xA5;
pub const L1_HEADER_SIZE: usize = 8;
pub const L1_TYPE_NAK: u8 = 0x00;
pub const L1_TYPE_ACK: u8 = 0x01;
pub const L1_TYPE_CMD: u8 = 0x02;
pub const L1_TYPE_DATA: u8 = 0x03;

pub const L2_CHANNEL_PROTOBUF: u8 = 0x01;
pub const L2_CHANNEL_MASS: u8 = 0x02;
pub const L2_OPCODE_PLAIN: u8 = 0x01;
pub const L2_OPCODE_ENCRYPTED: u8 = 0x02;

pub const WEAR_TYPE_ACCOUNT: u64 = 1;
pub const WEAR_TYPE_APP_OTA: u64 = 17;
pub const ACCOUNT_ID_VERIFY: u64 = 26;
pub const ACCOUNT_ID_CONFIRM: u64 = 27;
const FIELD_APP_VERIFY: u32 = 30;
const FIELD_DEVICE_VERIFY: u32 = 31;
const FIELD_APP_CONFIRM: u32 = 32;

#[derive(Debug, Clone, Serialize, Deserialize, uniffi::Record)]
pub struct RpkPackageInfo {
    pub file_name: String,
    pub size_bytes: u64,
    pub md5_hex: String,
    pub crc32_hex: String,
    pub package_name: String,
    pub app_name: String,
    pub version_name: String,
    pub version_code: i32,
    pub min_platform_version: i32,
    pub entry_count: u32,
    pub has_manifest: bool,
    pub has_signature: bool,
    pub is_built_in_default: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct WearV3L1Frame {
    pub ctrl_type: u8,
    pub frame_type: u8,
    pub seq: u8,
    pub payload: Vec<u8>,
    pub crc_valid: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct WearV3HandshakeStart {
    pub session_config_frame: Vec<u8>,
    pub app_verify_frame: Vec<u8>,
}

/// Validates and sanitizes a 32-char hex Xiaomi Auth Key.
pub fn sanitize_auth_key(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .replace([':', '-', ' '], "")
        .to_lowercase()
}

pub fn is_valid_auth_key(raw: &str) -> bool {
    let clean = sanitize_auth_key(raw);
    clean.len() == 32 && clean.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn auth_key_to_bytes(raw: &str) -> Result<[u8; 16], BandHudError> {
    let clean = sanitize_auth_key(raw);
    if clean.len() != 32 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BandHudError::InvalidAuthKey);
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16)
            .map_err(|_| BandHudError::InvalidAuthKey)?;
    }
    Ok(out)
}

/// Inspects a `.rpk` (ZIP + manifest.json) binary payload.
pub fn inspect_rpk_bytes(
    file_name: &str,
    raw_bytes: &[u8],
    is_built_in_default: bool,
) -> Result<RpkPackageInfo, BandHudError> {
    const MAX_RPK_BYTES: usize = 16 * 1024 * 1024;
    if raw_bytes.len() < 22 {
        return Err(BandHudError::InvalidRpk {
            message: "Tệp quá nhỏ, không phải gói .rpk hợp lệ".to_string(),
        });
    }
    if raw_bytes.len() > MAX_RPK_BYTES {
        return Err(BandHudError::InvalidRpk {
            message: "Tệp vượt quá giới hạn 16 MB cho Mi Band".to_string(),
        });
    }

    let md5_hex = format!("{:x}", Md5::digest(raw_bytes));
    let crc32_hex = format!("{:08x}", crc32fast::hash(raw_bytes));

    let cursor = Cursor::new(raw_bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|e| BandHudError::InvalidRpk {
        message: format!("Không có cấu trúc nén ZIP/RPK hợp lệ: {}", e),
    })?;

    if archive.is_empty() {
        return Err(BandHudError::InvalidRpk {
            message: "Gói .rpk rỗng".to_string(),
        });
    }

    let mut manifest_json: Option<serde_json::Value> = None;
    let mut has_signature = false;
    let entry_count = archive.len() as u32;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| BandHudError::InvalidRpk {
            message: format!("Lỗi đọc mục ZIP: {}", e),
        })?;
        let normalized = entry.name().to_lowercase();
        if normalized == "manifest.json" || normalized.ends_with("/manifest.json") {
            let mut text = String::new();
            if entry.read_to_string(&mut text).is_ok() {
                manifest_json = serde_json::from_str(&text).ok();
            }
        }
        if normalized.starts_with("meta-inf/")
            && (normalized.ends_with(".rsa")
                || normalized.ends_with(".sf")
                || normalized.contains("cert")
                || normalized.contains("sig"))
        {
            has_signature = true;
        }
    }

    let fallback_pkg = file_name
        .trim_end_matches(".rpk")
        .trim_end_matches(".RPK")
        .to_string();

    let package_name = manifest_json
        .as_ref()
        .and_then(|v| v.get("package").and_then(|x| x.as_str()))
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or(fallback_pkg);

    let app_name = manifest_json
        .as_ref()
        .and_then(|v| v.get("name").and_then(|x| x.as_str()))
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| package_name.clone());

    let version_name = manifest_json
        .as_ref()
        .and_then(|v| v.get("versionName").and_then(|x| x.as_str()))
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| "1.0.0".to_string());

    let version_code = manifest_json
        .as_ref()
        .and_then(|v| v.get("versionCode").and_then(|x| x.as_i64()))
        .unwrap_or(1) as i32;

    let min_platform_version = manifest_json
        .as_ref()
        .and_then(|v| v.get("minPlatformVersion").and_then(|x| x.as_i64()))
        .unwrap_or(1000) as i32;

    Ok(RpkPackageInfo {
        file_name: file_name.to_string(),
        size_bytes: raw_bytes.len() as u64,
        md5_hex,
        crc32_hex,
        package_name,
        app_name,
        version_name,
        version_code,
        min_platform_version,
        entry_count,
        has_manifest: manifest_json.is_some(),
        has_signature,
        is_built_in_default,
    })
}

/// Parses characteristic `0x0050` version bytes (e.g. `03 00 41` -> `"Xiaomi Wear v3 (03.00.41)"`).
pub fn describe_protocol_info(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "Xiaomi Wear v3".to_string();
    }
    let major = bytes[0];
    let hex_dot = bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(".");
    format!("Xiaomi Wear v{} ({})", major, hex_dot)
}

/// CRC-16/ARC (`poly = 0xA001`, `init = 0x0000`) over L1 payload bytes.
pub fn crc16_arc(data: &[u8]) -> u16 {
    let mut crc: u16 = 0x0000;
    for &b in data {
        crc ^= b as u16;
        for _ in 0..8 {
            if (crc & 0x0001) != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn encode_l1_frame(frame_type: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
    let crc = crc16_arc(payload);
    let len = (payload.len() as u16).to_le_bytes();
    let crc_le = crc.to_le_bytes();
    let mut out = Vec::with_capacity(L1_HEADER_SIZE + payload.len());
    out.push(MAGIC_BYTE);
    out.push(MAGIC_BYTE);
    out.push(frame_type);
    out.push(seq);
    out.extend_from_slice(&len);
    out.extend_from_slice(&crc_le);
    out.extend_from_slice(payload);
    out
}

pub fn encode_l1_ack(seq: u8) -> Vec<u8> {
    encode_l1_frame(L1_TYPE_ACK, seq, &[])
}

pub fn encode_l1_session_config(seq: u8, mtu: u16, window_size: u8) -> Vec<u8> {
    let mut cfg = Vec::with_capacity(4);
    cfg.extend_from_slice(&mtu.to_le_bytes());
    cfg.push(window_size);
    cfg.push(0x03); // Xiaomi Wear v3 flag
    encode_l1_frame(L1_TYPE_CMD, seq, &cfg)
}

pub fn decode_l1_frame(raw: &[u8]) -> Option<WearV3L1Frame> {
    let start = find_magic_offset(raw)?;
    if raw.len() - start < L1_HEADER_SIZE {
        return None;
    }
    let ctrl_type = raw[start + 2];
    let seq = raw[start + 3];
    let len = u16::from_le_bytes([raw[start + 4], raw[start + 5]]) as usize;
    let expected_crc = u16::from_le_bytes([raw[start + 6], raw[start + 7]]);
    if start + L1_HEADER_SIZE + len > raw.len() {
        return None;
    }
    let payload = raw[start + L1_HEADER_SIZE..start + L1_HEADER_SIZE + len].to_vec();
    let crc_valid = crc16_arc(&payload) == expected_crc;
    Some(WearV3L1Frame {
        ctrl_type,
        frame_type: ctrl_type & 0x0F,
        seq,
        payload,
        crc_valid,
    })
}

fn find_magic_offset(buf: &[u8]) -> Option<usize> {
    buf.windows(2)
        .position(|w| w[0] == MAGIC_BYTE && w[1] == MAGIC_BYTE)
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

struct SessionCrypto {
    dec_key: [u8; 16],
    enc_key: [u8; 16],
    dec_nonce_prefix: [u8; 4],
    enc_nonce_prefix: [u8; 4],
    tx_counter: u32,
    rx_counter: u32,
}

impl SessionCrypto {
    fn derive(auth_key: &[u8; 16], phone_nonce: &[u8], watch_nonce: &[u8]) -> Self {
        let mut salt = Vec::with_capacity(phone_nonce.len() + watch_nonce.len());
        salt.extend_from_slice(phone_nonce);
        salt.extend_from_slice(watch_nonce);

        let prk = hmac_sha256(&salt, auth_key);
        let info = b"miwear-auth";
        let mut okm = Vec::with_capacity(64);
        let mut prev = Vec::new();
        let mut counter: u8 = 1;
        while okm.len() < 64 {
            let mut input = Vec::with_capacity(prev.len() + info.len() + 1);
            input.extend_from_slice(&prev);
            input.extend_from_slice(info);
            input.push(counter);
            prev = hmac_sha256(&prk, &input);
            okm.extend_from_slice(&prev);
            counter += 1;
        }

        let mut dec_key = [0u8; 16];
        let mut enc_key = [0u8; 16];
        let mut dec_nonce_prefix = [0u8; 4];
        let mut enc_nonce_prefix = [0u8; 4];
        dec_key.copy_from_slice(&okm[0..16]);
        enc_key.copy_from_slice(&okm[16..32]);
        dec_nonce_prefix.copy_from_slice(&okm[32..36]);
        enc_nonce_prefix.copy_from_slice(&okm[36..40]);

        Self {
            dec_key,
            enc_key,
            dec_nonce_prefix,
            enc_nonce_prefix,
            tx_counter: 0,
            rx_counter: 0,
        }
    }

    fn encrypt_ctr(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let iv = build_ctr_iv(&self.enc_nonce_prefix, self.tx_counter);
        self.tx_counter = self.tx_counter.wrapping_add(1);
        let mut buf = plaintext.to_vec();
        let mut cipher = Aes128Ctr::new((&self.enc_key).into(), (&iv).into());
        cipher.apply_keystream(&mut buf);
        buf
    }

    #[allow(dead_code)]
    fn decrypt_ctr(&mut self, ciphertext: &[u8]) -> Vec<u8> {
        let iv = build_ctr_iv(&self.dec_nonce_prefix, self.rx_counter);
        self.rx_counter = self.rx_counter.wrapping_add(1);
        let mut buf = ciphertext.to_vec();
        let mut cipher = Aes128Ctr::new((&self.dec_key).into(), (&iv).into());
        cipher.apply_keystream(&mut buf);
        buf
    }
}

fn build_ctr_iv(prefix4: &[u8; 4], counter: u32) -> [u8; 16] {
    let mut iv = [0u8; 16];
    iv[0..4].copy_from_slice(prefix4);
    iv[8..12].copy_from_slice(&counter.to_le_bytes());
    iv
}

struct WearV3Inner {
    auth_key: [u8; 16],
    phone_nonce: [u8; 16],
    session: Option<SessionCrypto>,
    l1_seq: u8,
    rx_buffer: Vec<u8>,
}

/// Stateful Xiaomi Wear v3 BLE Session exported to Swift CoreBluetoothDriver via UniFFI.
#[derive(uniffi::Object)]
pub struct XiaomiWearV3Session {
    inner: Mutex<WearV3Inner>,
}

#[uniffi::export]
impl XiaomiWearV3Session {
    #[uniffi::constructor]
    pub fn new(auth_key_hex: String) -> Result<Self, BandHudError> {
        let auth_key = auth_key_to_bytes(&auth_key_hex)?;
        let mut phone_nonce = [0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut phone_nonce);
        Ok(Self {
            inner: Mutex::new(WearV3Inner {
                auth_key,
                phone_nonce,
                session: None,
                l1_seq: 0,
                rx_buffer: Vec::new(),
            }),
        })
    }

    /// Generates Step 1 frames: L1 SessionConfig + L1 AppVerify[30].
    pub fn build_handshake_start(&self, mtu: u16) -> WearV3HandshakeStart {
        let mut guard = self.inner.lock().unwrap();
        let cfg = encode_l1_session_config(0, mtu.max(23), 4);
        let app_verify_proto = encode_app_verify(&guard.phone_nonce);
        let l2 = encode_l2_plaintext(L2_CHANNEL_PROTOBUF, &app_verify_proto);
        let app_verify_frame = encode_l1_frame(L1_TYPE_DATA, 0, &l2);
        guard.l1_seq = 1;
        WearV3HandshakeStart {
            session_config_frame: cfg,
            app_verify_frame,
        }
    }

    /// Feeds incoming BLE notification bytes into the L1 stream reassembler.
    pub fn feed_rx_chunk(&self, chunk: Vec<u8>) -> Vec<WearV3L1Frame> {
        let mut guard = self.inner.lock().unwrap();
        if chunk.is_empty() {
            return Vec::new();
        }
        guard.rx_buffer.extend_from_slice(&chunk);
        let mut frames = Vec::new();
        while guard.rx_buffer.len() >= L1_HEADER_SIZE {
            let Some(start) = find_magic_offset(&guard.rx_buffer) else {
                if guard.rx_buffer.last() == Some(&MAGIC_BYTE) {
                    guard.rx_buffer = vec![MAGIC_BYTE];
                } else {
                    guard.rx_buffer.clear();
                }
                break;
            };
            if start > 0 {
                guard.rx_buffer.drain(0..start);
            }
            if guard.rx_buffer.len() < L1_HEADER_SIZE {
                break;
            }
            let len = u16::from_le_bytes([guard.rx_buffer[4], guard.rx_buffer[5]]) as usize;
            let total_len = L1_HEADER_SIZE + len;
            if total_len > 16_384 {
                guard.rx_buffer.drain(0..2);
                continue;
            }
            if guard.rx_buffer.len() < total_len {
                break;
            }
            let raw_frame: Vec<u8> = guard.rx_buffer.drain(0..total_len).collect();
            if let Some(frame) = decode_l1_frame(&raw_frame) {
                frames.push(frame);
            }
        }
        frames
    }

    pub fn build_ack_frame(&self, seq: u8) -> Vec<u8> {
        encode_l1_ack(seq)
    }

    /// Processes DeviceVerify[31] L1 payload, derives HKDF session keys, and builds AppConfirm[32].
    pub fn process_device_verify_and_build_confirm(
        &self,
        l1_payload: Vec<u8>,
    ) -> Result<Vec<u8>, BandHudError> {
        if l1_payload.len() < 2 {
            return Err(BandHudError::ProtocolError {
                message: "Khung L2 DeviceVerify quá ngắn".to_string(),
            });
        }
        let body = &l1_payload[2..];
        let watch_nonce = parse_device_verify_nonce(body).ok_or_else(|| {
            BandHudError::ProtocolError {
                message: "Không tách được WatchNonce từ gói DeviceVerify".to_string(),
            }
        })?;

        let mut guard = self.inner.lock().unwrap();
        let mut session = SessionCrypto::derive(&guard.auth_key, &guard.phone_nonce, &watch_nonce);
        let mut sig_input = Vec::with_capacity(watch_nonce.len() + guard.phone_nonce.len());
        sig_input.extend_from_slice(&watch_nonce);
        sig_input.extend_from_slice(&guard.phone_nonce);
        let app_sign = hmac_sha256(&session.enc_key, &sig_input);

        // Minimal CompanionDevice info payload (os_type = iOS (1)) encrypted with AES-128-CTR
        let companion_plain = proto_varint_field(1, 1);
        let enc_device_info = session.encrypt_ctr(&companion_plain);

        let mut confirm_body = Vec::new();
        confirm_body.extend_from_slice(&proto_bytes_field(1, &app_sign));
        confirm_body.extend_from_slice(&proto_bytes_field(2, &enc_device_info));
        let account_msg = proto_bytes_field(FIELD_APP_CONFIRM, &confirm_body);
        let wear_pkt = encode_wear_packet(WEAR_TYPE_ACCOUNT, ACCOUNT_ID_CONFIRM, &account_msg);

        let seq = guard.l1_seq;
        guard.l1_seq = guard.l1_seq.wrapping_add(1);
        guard.session = Some(session);

        let l2 = encode_l2_plaintext(L2_CHANNEL_PROTOBUF, &wear_pkt);
        Ok(encode_l1_frame(L1_TYPE_DATA, seq, &l2))
    }

    /// Encodes encrypted PrepareRpk command over L2 AES-128-CTR.
    pub fn build_prepare_rpk_frame(&self, pkg: RpkPackageInfo) -> Result<Vec<u8>, BandHudError> {
        let mut guard = self.inner.lock().unwrap();
        let mut body = Vec::new();
        body.extend_from_slice(&proto_string_field(1, &pkg.package_name));
        body.extend_from_slice(&proto_varint_field(2, pkg.size_bytes));
        body.extend_from_slice(&proto_string_field(3, &pkg.md5_hex));
        body.extend_from_slice(&proto_string_field(4, &pkg.version_name));
        body.extend_from_slice(&proto_varint_field(5, pkg.version_code.max(1) as u64));
        let wear_pkt = encode_wear_packet(WEAR_TYPE_APP_OTA, 2, &body);

        let seq = guard.l1_seq;
        guard.l1_seq = guard.l1_seq.wrapping_add(1);

        let l2 = if let Some(session) = guard.session.as_mut() {
            let cipher = session.encrypt_ctr(&wear_pkt);
            let mut out = Vec::with_capacity(2 + cipher.len());
            out.push(L2_CHANNEL_PROTOBUF);
            out.push(L2_OPCODE_ENCRYPTED);
            out.extend_from_slice(&cipher);
            out
        } else {
            encode_l2_plaintext(L2_CHANNEL_PROTOBUF, &wear_pkt)
        };
        Ok(encode_l1_frame(L1_TYPE_DATA, seq, &l2))
    }

    /// Encodes all MassData L1 frames for streaming a `.rpk` payload across BLE GATT.
    pub fn build_mass_data_frames(&self, rpk_bytes: Vec<u8>, max_chunk_payload: u32) -> Vec<Vec<u8>> {
        let mut guard = self.inner.lock().unwrap();
        let chunk_size = (max_chunk_payload as usize).clamp(16, 460);
        let total_chunks = rpk_bytes.len().div_ceil(chunk_size);
        let mut out = Vec::with_capacity(total_chunks);
        for (idx, slice) in rpk_bytes.chunks(chunk_size).enumerate() {
            let seq = guard.l1_seq;
            guard.l1_seq = guard.l1_seq.wrapping_add(1);
            let mass_chunk = encode_mass_data_chunk(idx as u16, total_chunks as u16, slice);
            let l2 = encode_l2_plaintext(L2_CHANNEL_MASS, &mass_chunk);
            out.push(encode_l1_frame(L1_TYPE_DATA, seq, &l2));
        }
        out
    }
}

fn encode_l2_plaintext(channel: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + body.len());
    out.push(channel);
    out.push(L2_OPCODE_PLAIN);
    out.extend_from_slice(body);
    out
}

fn encode_app_verify(phone_nonce: &[u8]) -> Vec<u8> {
    let app_verify = proto_bytes_field(1, phone_nonce);
    let account = proto_bytes_field(FIELD_APP_VERIFY, &app_verify);
    encode_wear_packet(WEAR_TYPE_ACCOUNT, ACCOUNT_ID_VERIFY, &account)
}

fn encode_wear_packet(pkt_type: u64, id: u64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&proto_varint_field(1, pkt_type));
    out.extend_from_slice(&proto_varint_field(2, id));
    out.extend_from_slice(&proto_bytes_field(3, payload));
    out
}

fn encode_mass_data_chunk(seq: u16, total_chunks: u16, payload: &[u8]) -> Vec<u8> {
    let crc = crc32fast::hash(payload);
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(&0x5AA5_u16.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&total_chunks.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn parse_device_verify_nonce(wear_packet: &[u8]) -> Option<Vec<u8>> {
    let top = parse_length_delimited_fields(wear_packet);
    let account = top.get(&3).map(Vec::as_slice).unwrap_or(wear_packet);
    let account_fields = parse_length_delimited_fields(account);
    let dv = account_fields
        .get(&FIELD_DEVICE_VERIFY)
        .or_else(|| account_fields.get(&1))
        .map(Vec::as_slice)
        .unwrap_or(account);
    let dv_fields = parse_length_delimited_fields(dv);
    dv_fields
        .get(&1)
        .cloned()
        .or_else(|| top.values().next().cloned())
}

fn parse_length_delimited_fields(raw: &[u8]) -> HashMap<u32, Vec<u8>> {
    let mut map = HashMap::new();
    let mut idx = 0;
    while idx < raw.len() {
        let Some((tag, next_idx)) = read_varint(raw, idx) else {
            break;
        };
        idx = next_idx;
        let field_num = (tag >> 3) as u32;
        let wire_type = (tag & 0x07) as u8;
        match wire_type {
            0 => {
                let Some((_, n)) = read_varint(raw, idx) else { break };
                idx = n;
            }
            1 => {
                if idx + 8 > raw.len() {
                    break;
                }
                idx += 8;
            }
            2 => {
                let Some((len, n)) = read_varint(raw, idx) else { break };
                idx = n;
                let len = len as usize;
                if idx + len > raw.len() {
                    break;
                }
                map.insert(field_num, raw[idx..idx + len].to_vec());
                idx += len;
            }
            5 => {
                if idx + 4 > raw.len() {
                    break;
                }
                idx += 4;
            }
            _ => break,
        }
    }
    map
}

fn proto_varint_field(field_number: u32, value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(&mut out, ((field_number as u64) << 3) | 0);
    write_varint(&mut out, value);
    out
}

fn proto_string_field(field_number: u32, value: &str) -> Vec<u8> {
    proto_bytes_field(field_number, value.as_bytes())
}

fn proto_bytes_field(field_number: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(&mut out, ((field_number as u64) << 3) | 2);
    write_varint(&mut out, data.len() as u64);
    out.extend_from_slice(data);
    out
}

fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    while (v & !0x7F) != 0 {
        out.push(((v & 0x7F) | 0x80) as u8);
        v >>= 7;
    }
    out.push((v & 0x7F) as u8);
}

fn read_varint(buf: &[u8], mut idx: usize) -> Option<(u64, usize)> {
    let mut result: u64 = 0;
    let mut shift = 0;
    while idx < buf.len() && shift < 64 {
        let b = buf[idx];
        idx += 1;
        result |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some((result, idx));
        }
        shift += 7;
    }
    None
}
