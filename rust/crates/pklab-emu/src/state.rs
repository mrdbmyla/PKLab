use crate::Error;
use std::borrow::Cow;
use std::io::Read;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const LIMIT: u64 = 4 << 20;

pub fn unwrap_state(data: &[u8]) -> Result<Cow<'_, [u8]>, Error> {
    let Some(mut rest) = data.strip_prefix(PNG) else {
        return Ok(Cow::Borrowed(data));
    };
    while rest.len() >= 12 {
        let size = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let body = &rest[8..];
        if body.len() < size + 4 {
            return Err(Error::BadState("truncated PNG"));
        }
        if &rest[4..8] == b"gbAs" {
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(&body[..size])
                .take(LIMIT)
                .read_to_end(&mut out)
                .map_err(|_| Error::BadState("corrupt PNG chunk"))?;
            return Ok(Cow::Owned(out));
        }
        rest = &body[size + 4..];
    }
    Err(Error::BadState("PNG without mGBA state"))
}
