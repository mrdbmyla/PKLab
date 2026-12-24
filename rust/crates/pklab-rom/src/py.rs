use serde_json::Value;

pub fn round(value: f64) -> i64 {
    value.round_ties_even() as i64
}

pub fn scaled_level(level: i64, percent: i64) -> u8 {
    round(level as f64 * (1.0 + percent as f64 / 100.0)).clamp(1, 100) as u8
}

pub fn first_max<T, K: PartialOrd>(items: &[T], key: impl Fn(&T) -> K) -> Option<usize> {
    let mut best: Option<(usize, K)> = None;
    for (i, item) in items.iter().enumerate() {
        let value = key(item);
        if best.as_ref().is_none_or(|(_, top)| value > *top) {
            best = Some((i, value));
        }
    }
    best.map(|(i, _)| i)
}

pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

pub fn int(value: &Value) -> Option<i128> {
    match value {
        Value::Bool(flag) => Some(i128::from(*flag)),
        Value::Number(number) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from))
            .or_else(|| number.as_f64().filter(|f| f.is_finite()).map(|f| f as i128)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

pub fn or_first<T>(items: Vec<T>, other: impl FnOnce() -> Vec<T>) -> Vec<T> {
    if items.is_empty() {
        other()
    } else {
        items
    }
}

pub fn signed(value: i64) -> String {
    format!("{value:+}")
}
