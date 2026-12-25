use crate::Error;
use std::borrow::Cow;
use std::io::Read;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const LIMIT: u64 = 4 << 20;

const SAVE: u32 = 2;
const ENTRY: usize = 16;

pub struct Kept<'a> {
    pub state: Cow<'a, [u8]>,
    pub save: Option<Cow<'a, [u8]>>,
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn unpacked(data: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data)
        .take(LIMIT)
        .read_to_end(&mut out)
        .map_err(|_| Error::BadState("corrupt PNG chunk"))?;
    Ok(out)
}

fn appended(data: &[u8], mut at: usize) -> Result<Option<&[u8]>, Error> {
    while let Some(tag) = word(data, at).filter(|tag| *tag != 0) {
        if tag == SAVE {
            let found = || {
                let size = word(data, at + 4)? as usize;
                let start = word(data, at + 8)? as usize;
                let high = word(data, at + 12)?;
                data.get(start..start.checked_add(size)?)
                    .filter(|_| high == 0)
            };
            return found().map(Some).ok_or(Error::BadState("truncated state"));
        }
        at += ENTRY;
    }
    Ok(None)
}

pub fn append_save(state: &mut Vec<u8>, save: &[u8]) {
    let start = state.len() + 2 * ENTRY;
    for value in [SAVE, save.len() as u32, start as u32, 0, 0, 0, 0, 0] {
        state.extend(value.to_le_bytes());
    }
    state.extend(save);
}

pub fn open_state(data: &[u8], size: usize, save_size: usize) -> Result<Kept<'_>, Error> {
    let kept = unwrap_state(data, size)?;
    if kept
        .save
        .as_ref()
        .is_some_and(|save| save.len() < save_size)
    {
        return Err(Error::BadState("truncated save"));
    }
    Ok(kept)
}

fn unwrap_state(data: &[u8], size: usize) -> Result<Kept<'_>, Error> {
    let Some(mut rest) = data.strip_prefix(PNG) else {
        return Ok(Kept {
            state: Cow::Borrowed(data),
            save: appended(data, size)?.map(Cow::Borrowed),
        });
    };
    let (mut state, mut save) = (None, None);
    while rest.len() >= 12 {
        let size = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let body = &rest[8..];
        if body.len() < size + 4 {
            return Err(Error::BadState("truncated PNG"));
        }
        match &rest[4..8] {
            b"gbAs" => state = Some(unpacked(&body[..size])?),
            b"gbAx" if word(&body[..size], 0) == Some(SAVE) => {
                save = Some(unpacked(body[..size].get(8..).unwrap_or_default())?);
            }
            _ => {}
        }
        rest = &body[size + 4..];
    }
    let state = state.ok_or(Error::BadState("PNG without mGBA state"))?;
    Ok(Kept {
        state: Cow::Owned(state),
        save: save.map(Cow::Owned),
    })
}
