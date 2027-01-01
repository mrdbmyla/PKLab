pub fn hex(raw: &[u8]) -> String {
    raw.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text
        .chars()
        .map(|c| c.to_digit(16).map(|digit| digit as u8))
        .collect();
    let digits = digits?;
    if digits.len() % 2 != 0 {
        return None;
    }
    let (pairs, _) = digits.as_chunks::<2>();
    Some(pairs.iter().map(|[high, low]| high << 4 | low).collect())
}

pub fn array<const N: usize>(raw: &[u8], at: usize) -> Option<[u8; N]> {
    raw.get(at..at.checked_add(N)?)?.try_into().ok()
}

pub fn u16_at(raw: &[u8], at: usize) -> Option<u16> {
    array(raw, at).map(u16::from_le_bytes)
}

pub fn u32_at(raw: &[u8], at: usize) -> Option<u32> {
    array(raw, at).map(u32::from_le_bytes)
}

pub fn find(raw: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let tail = raw.get(from..)?;
    let found = tail.windows(needle.len()).position(|part| part == needle)?;
    Some(from + found)
}

pub(crate) fn mask(code: &str) -> Vec<Option<u8>> {
    let digits: Vec<char> = code.chars().filter(|c| !c.is_whitespace()).collect();
    let (pairs, _) = digits.as_chunks::<2>();
    let byte = |[high, low]: &[char; 2]| Some(high.to_digit(16)? << 4 | low.to_digit(16)?);
    pairs
        .iter()
        .map(|pair| byte(pair).map(|byte| byte as u8))
        .collect()
}

pub(crate) fn find_only(raw: &[u8], pattern: &[Option<u8>]) -> Option<usize> {
    let first = find_masked(raw, pattern)?;
    let rest = raw.get(first + 1..)?;
    find_masked(rest, pattern).is_none().then_some(first)
}

pub fn find_masked(raw: &[u8], pattern: &[Option<u8>]) -> Option<usize> {
    raw.windows(pattern.len()).position(|part| {
        let mut pairs = part.iter().zip(pattern);
        pairs.all(|(byte, wanted)| wanted.is_none_or(|wanted| wanted == *byte))
    })
}
