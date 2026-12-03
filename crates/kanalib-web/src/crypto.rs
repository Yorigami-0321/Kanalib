//! 私网写路由共用的签名与哈希工具。

use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// 签名允许的时钟偏移。
///
/// # 重放威胁模型
///
/// 批次签名规范串是 `POST\n{path}\n{batch_id}\n{timestamp}\n{sha256(body)}`，
/// 路径与批次 id 都在签名内，所以：
///
/// - 换路径重放：签名不匹配，直接 401；
/// - 换 body 重放：body 哈希不匹配，直接 401；
/// - 原样重放同一个批次：时间戳落在 ±`MAX_CLOCK_SKEW_SECS` 内会通过验签，
///   但 `db::apply_ingest_batch` 以 `push_batches.batch_id` 去重，重复批次直接返回
///   `duplicate: true`，不产生任何写入；
/// - 超出窗口重放：401。
///
/// 因此不需要额外的 nonce 缓存：唯一允许通过的重复请求在数据层是幂等的。
/// 若将来引入非幂等写路由（例如「删除所有」），必须给它单独的批次 id 或补 nonce。
pub const MAX_CLOCK_SKEW_SECS: i64 = 300;

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(input: &str) -> Option<Vec<u8>> {
    let input = input.trim();
    if !input.len().is_multiple_of(2) {
        return None;
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for index in (0..bytes.len()).step_by(2) {
        let high = hex_value(bytes[index])?;
        let low = hex_value(bytes[index + 1])?;
        out.push((high << 4) | low);
    }
    Some(out)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_lower(&Sha256::digest(data))
}

pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> Option<String> {
    let mut mac = HmacSha256::new_from_slice(key).ok()?;
    mac.update(data);
    Some(hex_lower(&mac.finalize().into_bytes()))
}

/// 常量时间校验；签名可带 `sha256=` 前缀。
pub fn hmac_sha256_verify(key: &[u8], data: &[u8], signature: &str) -> bool {
    let signature = signature
        .trim()
        .strip_prefix("sha256=")
        .unwrap_or(signature.trim());
    let Some(expected) = hex_decode(signature) else {
        return false;
    };
    let Ok(mut mac) = HmacSha256::new_from_slice(key) else {
        return false;
    };
    mac.update(data);
    mac.verify_slice(&expected).is_ok()
}
