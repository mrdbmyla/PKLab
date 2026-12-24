use sha2::{Digest, Sha256};

use crate::error::{refuse, Error, Result};
use crate::unicode::is_space;
use crate::value::{Dict, Value};

pub fn strip(value: &str) -> &str {
    value.trim_matches(is_space)
}

pub fn text(value: &Value, limit: usize) -> Result<String> {
    let value = strip(value.as_str().unwrap_or(""));
    if value.is_empty()
        || value.chars().count() > limit
        || value.chars().any(|c| (c as u32) < 32 || c as u32 == 127)
    {
        return refuse("invalid");
    }
    Ok(value.to_string())
}

pub fn is_lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_code(value: &str) -> bool {
    value.len() == 16
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
}

pub fn code(value: &Value) -> Result<String> {
    let value = text(value, 16)?.to_uppercase().replace('-', "");
    if is_code(&value) {
        Ok(value)
    } else {
        refuse("invalid_code")
    }
}

pub fn short_code(value: &Value) -> Option<String> {
    let kept: String = value
        .as_str()?
        .chars()
        .filter(|&c| !is_space(c) && c != '.' && c != '-')
        .collect();
    (kept.len() == 6 && kept.bytes().all(|b| b.is_ascii_digit())).then_some(kept)
}

pub fn pokemon(value: &Value) -> Result<Dict> {
    let Some(value) = value.as_dict() else {
        return refuse("invalid");
    };
    match (
        value.get("id").int_in(1, 1025),
        value.get("level").int_in(1, 100),
    ) {
        (Some(species), Some(level)) => Ok(Dict::new()
            .with("id", species)
            .with("level", level)
            .with("shiny", value.get("shiny").is_true())),
        _ => refuse("invalid"),
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(value: &str) -> Vec<u8> {
    let digit = |byte: u8| (byte as char).to_digit(16);
    let (pairs, _) = value.as_bytes().as_chunks();
    pairs
        .iter()
        .filter_map(|&[high, low]| Some((digit(high)? << 4 | digit(low)?) as u8))
        .collect()
}

pub fn sha256(value: &str) -> String {
    hex(&Sha256::digest(value.as_bytes()))
}

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Crash("random"))?;
    Ok(bytes)
}

pub fn token_code() -> Result<String> {
    Ok(hex(&random::<8>()?).to_uppercase())
}

pub fn token_link() -> Result<String> {
    Ok(hex(&random::<16>()?))
}

pub fn random_mark() -> [u8; 4] {
    random().unwrap_or([0; 4])
}

pub fn random_short() -> Result<String> {
    loop {
        let value = u32::from_le_bytes(random()?) & 0xf_ffff;
        if value < 1_000_000 {
            return Ok(format!("{value:06}"));
        }
    }
}

pub fn b64decode(value: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let fail = |reason: &str| Err(reason.to_string());
    if value.first() == Some(&b'=') {
        return fail("Leading padding not allowed");
    }
    let mut out = Vec::with_capacity(value.len() / 4 * 3);
    let (mut quad, mut pads, mut left, mut padded) = (0, 0, 0u8, false);
    for (index, &byte) in value.iter().enumerate() {
        if byte == b'=' {
            padded = true;
            if quad >= 2 {
                pads += 1;
                if quad + pads >= 4 {
                    return if index + 1 < value.len() {
                        fail("Excess data after padding")
                    } else {
                        Ok(out)
                    };
                }
            }
            continue;
        }
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return fail("Only base64 data is allowed"),
        };
        if padded {
            return fail("Discontinuous padding not allowed");
        }
        match quad {
            0 => left = digit,
            1 => {
                out.push(left << 2 | digit >> 4);
                left = digit & 15;
            }
            2 => {
                out.push(left << 4 | digit >> 2);
                left = digit & 3;
            }
            _ => out.push(left << 6 | digit),
        }
        quad = (quad + 1) % 4;
    }
    match quad {
        0 => Ok(out),
        1 => Err(format!(
            "Invalid base64-encoded string: number of data characters ({}) cannot be 1 more than a multiple of 4",
            out.len() / 3 * 4 + 1
        )),
        _ => fail("Incorrect padding"),
    }
}

pub fn b64encode(value: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in value.chunks(3) {
        let group = chunk
            .iter()
            .chain([&0, &0])
            .take(3)
            .fold(0u32, |group, &byte| group << 8 | u32::from(byte));
        for place in 0..4 {
            if place <= chunk.len() {
                out.push(DIGITS[(group >> (18 - 6 * place) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
