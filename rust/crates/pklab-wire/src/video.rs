use crate::error::{refuse, Result};
use crate::text::pokemon;
use crate::value::{Dict, Value};

pub const VIDEO_LIMIT: usize = 96 * 1024;
const VIDEO_WIDTH: usize = 2560;
const VIDEO_HEIGHT: usize = 1440;
const TYPES: [&str; 18] = [
    "Normal", "Combat", "Vol", "Poison", "Sol", "Roche", "Insecte", "Spectre", "Acier", "Feu",
    "Eau", "Plante", "Electrik", "Psy", "Glace", "Dragon", "Tenebres", "Fee",
];
const STATUSES: [&str; 6] = ["slp", "frz", "tox", "psn", "brn", "par"];

pub fn jpeg_size_ok(jpeg: &[u8], max_width: usize, max_height: usize) -> bool {
    if !jpeg.starts_with(&[0xff, 0xd8]) || !jpeg.ends_with(&[0xff, 0xd9]) {
        return false;
    }
    let mut rest = &jpeg[2..];
    while let [0xff, marker, high, low, ..] = *rest {
        let size = usize::from(high) << 8 | usize::from(low);
        if size < 2 || size + 2 > rest.len() {
            return false;
        }
        if matches!(marker, 0xc0 | 0xc2) && size >= 8 {
            let height = usize::from(rest[5]) << 8 | usize::from(rest[6]);
            let width = usize::from(rest[7]) << 8 | usize::from(rest[8]);
            return (16..=max_width).contains(&width) && (16..=max_height).contains(&height);
        }
        if marker == 0xda {
            return false;
        }
        rest = &rest[size + 2..];
    }
    false
}

pub fn battle_mon(value: &Value) -> Result<Dict> {
    let mut result = pokemon(value)?;
    let Some(value) = value.as_dict() else {
        return refuse("invalid");
    };
    if let (Some(hp), Some(most)) = (
        value.get("hpCur").int_in(0, 999),
        value.get("hpMax").int_in(1, 999),
    ) {
        if hp <= most {
            result.set("hpCur", hp);
            result.set("hpMax", most);
        }
    }
    for (key, allowed) in [
        ("type1", &TYPES[..]),
        ("type2", &TYPES[..]),
        ("status", &STATUSES[..]),
    ] {
        if let Some(detail) = value.get(key).as_str().filter(|d| allowed.contains(d)) {
            result.set(key, detail);
        }
    }
    if let Some(ability) = value.get("abilityId").int_in(1, 255) {
        result.set("abilityId", ability);
    }
    let nature = value.get("nature");
    let length = match nature {
        Value::Str(text) => text.chars().count(),
        Value::Odd(points) => points.len(),
        _ => 0,
    };
    if (1..=24).contains(&length) {
        result.set("nature", nature.clone());
    }
    for (key, limit) in [("moves", 1000), ("pp", 64), ("ppMaxMoves", 64)] {
        let list = value.get(key);
        let valid = list.as_list().is_some_and(|items| {
            items.len() <= 4 && items.iter().all(|item| item.int_in(0, limit).is_some())
        });
        if valid {
            result.set(key, list.clone());
        }
    }
    Ok(result)
}

pub fn video_frame_valid(frame: &[u8]) -> bool {
    if !frame.starts_with(b"RIFF") {
        return jpeg_size_ok(frame, VIDEO_WIDTH, VIDEO_HEIGHT);
    }
    let word = |at: usize| {
        frame
            .get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, u32::from_le_bytes)
    };
    if frame.len() < 25
        || &frame[8..16] != b"WEBPVP8L"
        || frame[20] != 0x2f
        || word(4) as usize + 8 != frame.len()
    {
        return false;
    }
    let size = word(21) as usize;
    let (width, height) = ((size & 16383) + 1, (size >> 14 & 16383) + 1);
    (16..=VIDEO_WIDTH).contains(&width) && (16..=VIDEO_HEIGHT).contains(&height)
}
