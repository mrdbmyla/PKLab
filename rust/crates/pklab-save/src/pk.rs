use crate::bytes::{split_ivs, sum16, words, Patch, View};
use crate::data;
use crate::error::{Error, Kind, Result};
use crate::mon::{Decoded, Mon, PartyStats, PpUps};
use crate::text;

pub const PK3_BOX: usize = 80;
pub const PK45_BOX: usize = 136;
pub const PK6_BOX: usize = 232;
pub const PK6_PARTY: usize = 260;

const ORDERS: [[usize; 4]; 24] = [
    [0, 1, 2, 3],
    [0, 1, 3, 2],
    [0, 2, 1, 3],
    [0, 2, 3, 1],
    [0, 3, 1, 2],
    [0, 3, 2, 1],
    [1, 0, 2, 3],
    [1, 0, 3, 2],
    [1, 2, 0, 3],
    [1, 2, 3, 0],
    [1, 3, 0, 2],
    [1, 3, 2, 0],
    [2, 0, 1, 3],
    [2, 0, 3, 1],
    [2, 1, 0, 3],
    [2, 1, 3, 0],
    [2, 3, 0, 1],
    [2, 3, 1, 0],
    [3, 0, 1, 2],
    [3, 0, 2, 1],
    [3, 1, 0, 2],
    [3, 1, 2, 0],
    [3, 2, 0, 1],
    [3, 2, 1, 0],
];

pub type Parts = [Vec<u8>; 4];

pub struct Unpacked {
    pub head: Vec<u8>,
    pub parts: Parts,
    pub tail: Vec<u8>,
}

fn order(seed: u32) -> [usize; 4] {
    ORDERS
        .get((seed % 24) as usize)
        .copied()
        .unwrap_or([0, 1, 2, 3])
}

fn unshuffle(data: &[u8], size: usize, seed: u32) -> Parts {
    let mut parts = Parts::default();
    for (place, wanted) in order(seed).into_iter().enumerate() {
        if let Some(part) = parts.get_mut(wanted) {
            *part = data.part(size * place, size * (place + 1)).to_vec();
        }
    }
    parts
}

fn shuffle(parts: &Parts, seed: u32) -> Vec<u8> {
    order(seed)
        .into_iter()
        .filter_map(|wanted| parts.get(wanted))
        .flatten()
        .copied()
        .collect()
}

fn xor32(data: &[u8], key: u32) -> Vec<u8> {
    data.as_chunks()
        .0
        .iter()
        .flat_map(|word| (u32::from_le_bytes(*word) ^ key).to_le_bytes())
        .collect()
}

pub(crate) fn stream_xor(data: &[u8], mut seed: u32) -> Vec<u8> {
    let mut out = data.to_vec();
    for pair in out.as_chunks_mut().0 {
        seed = seed.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        *pair = (u16::from_le_bytes(*pair) ^ (seed >> 16) as u16).to_le_bytes();
    }
    out
}

fn sized(data: &[u8], size: usize) -> Result<()> {
    if data.len() == size {
        Ok(())
    } else {
        Err(Error::new(
            Kind::Struct,
            format!("unpack requires a buffer of {size} bytes"),
        ))
    }
}

pub fn is_shiny(tid: u16, sid: u16, pid: u32, threshold: u32) -> bool {
    u32::from(tid ^ sid ^ (pid >> 16) as u16 ^ pid as u16) < threshold
}

fn four(raw: &[u8], at: usize) -> Vec<u16> {
    words(raw.part(at, at + 8)).collect()
}

pub fn pk3_unpack(raw: &[u8]) -> Result<Unpacked> {
    if raw.len() < PK3_BOX {
        return Err(Error::buffer("unpack_from", 0x20, 48, raw.len()));
    }
    let (pid, otid) = (raw.peek32(0), raw.peek32(4));
    Ok(Unpacked {
        head: raw.part(0, 0x20).to_vec(),
        parts: unshuffle(&xor32(raw.part(0x20, 0x50), pid ^ otid), 12, pid),
        tail: raw.part(0x50, raw.len()).to_vec(),
    })
}

pub fn pk3_pack(pk: &Unpacked) -> Result<Vec<u8>> {
    let (pid, otid) = (pk.head.le32(0)?, pk.head.le32(4)?);
    let data = shuffle(&pk.parts, pid);
    sized(&data, 48)?;
    let mut out = pk.head.clone();
    out.put16(0x1C, sum16(&data))?;
    out.extend(xor32(&data, pid ^ otid));
    out.extend(&pk.tail);
    Ok(out)
}

pub fn decode_pk3(raw: &[u8]) -> Option<Decoded> {
    let pk = pk3_unpack(raw).ok()?;
    let (pid, otid) = (raw.peek32(0), raw.peek32(4));
    if pid == 0 && otid == 0 {
        return None;
    }
    let [growth, attacks, effort, misc] = &pk.parts;
    let sum = pk
        .parts
        .iter()
        .fold(0u16, |sum, part| sum.wrapping_add(sum16(part)));
    if sum != raw.peek16(0x1C) {
        return Some(Decoded::Bad {
            pid: Some(pid),
            species: None,
        });
    }
    let species = growth.peek16(0);
    let origins = misc.peek16(2);
    let iv_word = misc.peek32(4);
    let (tid, sid) = (otid as u16, (otid >> 16) as u16);
    let party = raw.len() >= 100;
    Some(Decoded::Good(Box::new(Mon {
        gen: 3,
        pid,
        tid,
        sid,
        nickname: text::gen3(raw.part(8, 18)),
        ot: text::gen3(raw.part(20, 27)),
        species: data::gen3_national(species),
        species_raw: species,
        item: growth.peek16(2),
        exp: growth.peek32(4),
        friendship: growth.peek8(9),
        moves: four(attacks, 0),
        pp: attacks.part(8, 12).to_vec(),
        pp_ups: PpUps::Packed(growth.peek8(8)),
        evs: effort.part(0, 6).iter().map(|ev| u16::from(*ev)).collect(),
        ivs: split_ivs(iv_word),
        egg: iv_word >> 30 & 1 == 1,
        ability_slot: (iv_word >> 31) as u8,
        nature: Some((pid % 25) as u8),
        met_location: misc.peek8(1),
        ball: (origins >> 11 & 0xF) as u8,
        met_level: (origins & 0x7F) as u8,
        language: raw.peek8(18),
        shiny: is_shiny(tid, sid, pid, 8),
        level: party.then(|| raw.peek8(0x54)),
        party: party.then(|| PartyStats {
            hp: raw.peek16(0x56),
            hp_max: raw.peek16(0x58),
            stats: words(raw.part(0x5A, 0x64)).collect(),
        }),
        ..Mon::default()
    })))
}

fn pk45_seed(pid: u32) -> u32 {
    (pid & 0x3E000) >> 13
}

pub fn pk45_unpack(raw: &[u8]) -> Result<Unpacked> {
    if raw.len() < PK45_BOX {
        return Err(Error::buffer("unpack_from", 8, 128, raw.len()));
    }
    let pid = raw.peek32(0);
    let data = stream_xor(raw.part(8, PK45_BOX), u32::from(raw.peek16(6)));
    Ok(Unpacked {
        head: raw.part(0, 8).to_vec(),
        parts: unshuffle(&data, 32, pk45_seed(pid)),
        tail: stream_xor(raw.part(PK45_BOX, raw.len()), pid),
    })
}

pub fn pk45_pack(pk: &Unpacked) -> Result<Vec<u8>> {
    let pid = pk.head.le32(0)?;
    let data = shuffle(&pk.parts, pk45_seed(pid));
    sized(&data, 128)?;
    let sum = sum16(&data);
    let mut out = pk.head.clone();
    out.put16(6, sum)?;
    out.extend(stream_xor(&data, u32::from(sum)));
    out.extend(stream_xor(&pk.tail, pid));
    Ok(out)
}

pub fn decode_pk45(raw: &[u8], gen: u8) -> Option<Decoded> {
    if raw.len() < PK45_BOX {
        return None;
    }
    let (pid, sum) = (raw.peek32(0), raw.peek16(6));
    if pid == 0 && sum == 0 {
        return None;
    }
    let data = stream_xor(raw.part(8, PK45_BOX), u32::from(sum));
    if sum16(&data) != sum {
        return Some(Decoded::Bad {
            pid: Some(pid),
            species: None,
        });
    }
    let [a, b, c, d] = &unshuffle(&data, 32, pk45_seed(pid));
    let iv_word = b.peek32(16);
    let (tid, sid) = (a.peek16(4), a.peek16(6));
    let extra = (raw.len() >= 220).then(|| {
        let end = if raw.len() >= 236 { 236 } else { 220 };
        stream_xor(raw.part(PK45_BOX, end), pid)
    });
    Some(Decoded::Good(Box::new(Mon {
        gen,
        pid,
        species: Some(u32::from(a.peek16(0))),
        item: a.peek16(2),
        tid,
        sid,
        exp: a.peek32(8),
        friendship: a.peek8(12),
        ability: a.peek8(13),
        evs: a.part(16, 22).iter().map(|ev| u16::from(*ev)).collect(),
        moves: four(b, 0),
        pp: b.part(8, 12).to_vec(),
        pp_ups: PpUps::Slots(b.part(12, 16).to_vec()),
        ivs: split_ivs(iv_word),
        egg: iv_word >> 30 & 1 == 1,
        nature: Some(if gen == 5 {
            b.peek8(0x19)
        } else {
            (pid % 25) as u8
        }),
        form: b.peek8(0x18) >> 3,
        nickname: text::gen45(c.part(0, 22), gen),
        ot: text::gen45(d.part(0, 16), gen),
        shiny: is_shiny(tid, sid, pid, 8),
        level: extra.as_ref().map(|extra| extra.peek8(4)),
        party: extra.map(|extra| PartyStats {
            hp: extra.peek16(6),
            hp_max: extra.peek16(8),
            stats: words(extra.part(10, 20)).collect(),
        }),
        ..Mon::default()
    })))
}

fn pk6_seed(ec: u32) -> u32 {
    ec >> 13 & 31
}

pub fn pk6_decrypt(raw: &[u8]) -> Vec<u8> {
    let ec = raw.peek32(0);
    let body = stream_xor(raw.part(8, PK6_BOX), ec);
    let mut out = raw.part(0, 8).to_vec();
    out.extend(unshuffle(&body, 56, pk6_seed(ec)).concat());
    out
}

pub fn pk6_encrypt(pk: &[u8]) -> Result<Vec<u8>> {
    let mut pk = pk.part(0, PK6_BOX).to_vec();
    if pk.len() < PK6_BOX {
        return Err(Error::buffer("unpack_from", 8, 224, pk.len()));
    }
    let sum = sum16(pk.part(8, PK6_BOX));
    pk.put16(6, sum)?;
    let ec = pk.peek32(0);
    let plain = [0, 1, 2, 3].map(|slot| pk.part(8 + 56 * slot, 64 + 56 * slot).to_vec());
    let mut out = pk.part(0, 8).to_vec();
    out.extend(stream_xor(&shuffle(&plain, pk6_seed(ec)), ec));
    Ok(out)
}

pub fn pk6_sum_ok(pk: &[u8]) -> bool {
    pk.len() >= PK6_BOX && sum16(pk.part(8, PK6_BOX)) == pk.peek16(6)
}

pub fn decode_pk6(raw: &[u8]) -> Option<Decoded> {
    if raw.len() < PK6_BOX || raw.part(0, PK6_BOX).iter().all(|byte| *byte == 0) {
        return None;
    }
    let pk = pk6_decrypt(raw);
    if !pk6_sum_ok(&pk) {
        return Some(Decoded::Bad {
            pid: Some(0),
            species: None,
        });
    }
    let species = pk.peek16(8);
    if species == 0 {
        return None;
    }
    let (ec, pid, iv_word) = (pk.peek32(0), pk.peek32(0x18), pk.peek32(0x74));
    let (tid, sid) = (pk.peek16(0x0C), pk.peek16(0x0E));
    let stats = (raw.len() >= PK6_PARTY).then(|| stream_xor(raw.part(PK6_BOX, PK6_PARTY), ec));
    Some(Decoded::Good(Box::new(Mon {
        gen: 6,
        pid,
        ec,
        species: Some(u32::from(species)),
        item: pk.peek16(0x0A),
        tid,
        sid,
        exp: pk.peek32(0x10),
        ability: pk.peek8(0x14),
        ability_slot: pk.peek8(0x15),
        nature: Some(pk.peek8(0x1C)),
        form: pk.peek8(0x1D) >> 3,
        evs: pk
            .part(0x1E, 0x24)
            .iter()
            .map(|ev| u16::from(*ev))
            .collect(),
        moves: four(&pk, 0x5A),
        pp: pk.part(0x62, 0x66).to_vec(),
        pp_ups: PpUps::Slots(pk.part(0x66, 0x6A).to_vec()),
        ivs: split_ivs(iv_word),
        egg: iv_word >> 30 & 1 == 1,
        friendship: pk.peek8(if pk.peek8(0x93) != 0 { 0xA2 } else { 0xCA }),
        nickname: text::gen6(pk.part(0x40, 0x5A)),
        ot: text::gen6(pk.part(0xB0, 0xCA)),
        shiny: is_shiny(tid, sid, pid, 16),
        level: stats.as_ref().map(|stats| stats.peek8(4)),
        party: stats.map(|stats| PartyStats {
            hp: stats.peek16(8),
            hp_max: stats.peek16(10),
            stats: words(stats.part(0xC, 0x16)).collect(),
        }),
        ..Mon::default()
    })))
}
