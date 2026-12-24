use crate::bytes::View;
use crate::error::{Error, Result};
use num_bigint::BigUint;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::sync::OnceLock;

const DER: [u8; 126] = [
    0x30, 0x7c, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05,
    0x00, 0x03, 0x6b, 0x00, 0x30, 0x68, 0x02, 0x61, 0x00, 0xb6, 0x1e, 0x19, 0x20, 0x91, 0xf9, 0x0a,
    0x8f, 0x76, 0xa6, 0xea, 0xaa, 0x9a, 0x3c, 0xe5, 0x8c, 0x86, 0x3f, 0x39, 0xae, 0x25, 0x3f, 0x03,
    0x78, 0x16, 0xf5, 0x97, 0x58, 0x54, 0xe0, 0x7a, 0x9a, 0x45, 0x66, 0x01, 0xe7, 0xc9, 0x4c, 0x29,
    0x75, 0x9f, 0xe1, 0x55, 0xc0, 0x64, 0xed, 0xdf, 0xa1, 0x11, 0x44, 0x3f, 0x81, 0xef, 0x1a, 0x42,
    0x8c, 0xf6, 0xcd, 0x32, 0xf9, 0xda, 0xc9, 0xd4, 0x8e, 0x94, 0xcf, 0xb3, 0xf6, 0x90, 0x12, 0x0e,
    0x8e, 0x6b, 0x91, 0x11, 0xad, 0xda, 0xf1, 0x1e, 0x7c, 0x96, 0x20, 0x8c, 0x37, 0xc0, 0x14, 0x3f,
    0xf2, 0xbf, 0x3d, 0x7e, 0x83, 0x11, 0x41, 0xa9, 0x73, 0x02, 0x03, 0x01, 0x00, 0x01,
];
const PRIVATE: [u8; 97] = [
    0x00, 0x77, 0x54, 0x55, 0x66, 0x8f, 0xff, 0x3c, 0xba, 0x30, 0x26, 0xc2, 0xd0, 0xb2, 0x6b, 0x80,
    0x85, 0x89, 0x59, 0x58, 0x34, 0x11, 0x57, 0xae, 0xb0, 0x3b, 0x6b, 0x04, 0x95, 0xee, 0x57, 0x80,
    0x3e, 0x21, 0x86, 0xeb, 0x6c, 0xb2, 0xeb, 0x62, 0xa7, 0x1d, 0xf1, 0x8a, 0x3c, 0x9c, 0x65, 0x79,
    0x07, 0x76, 0x70, 0x96, 0x1b, 0x3a, 0x61, 0x02, 0xda, 0xbe, 0x5a, 0x19, 0x4a, 0xb5, 0x8c, 0x32,
    0x50, 0xae, 0xd5, 0x97, 0xfc, 0x78, 0x97, 0x8a, 0x32, 0x6d, 0xb1, 0xd7, 0xb2, 0x8d, 0xcc, 0xcb,
    0x2a, 0x3e, 0x01, 0x4e, 0xdb, 0xd3, 0x97, 0xad, 0x33, 0xb8, 0xf2, 0x8c, 0xd5, 0x25, 0x05, 0x42,
    0x51,
];
const SIGNATURE: usize = 0x60;
const SIGNED: usize = 0x80;

type Block = [u8; 16];

pub fn signature_place(len: usize) -> Option<(usize, usize)> {
    match len {
        0x6BE00 => Some((0x6BA00 + 0x100, 0x140)),
        0x6CC00 => Some((0x6C000 + 0x100, 0x150)),
        _ => None,
    }
}

struct Boxes {
    forward: [u8; 256],
    inverse: [u8; 256],
}

fn boxes() -> &'static Boxes {
    static BOXES: OnceLock<Boxes> = OnceLock::new();
    BOXES.get_or_init(|| {
        let mut out = Boxes {
            forward: [0; 256],
            inverse: [0; 256],
        };
        for value in 0..=255u8 {
            let inverse = (0..=255u8)
                .find(|other| multiply(value, *other) == 1)
                .unwrap_or(0);
            let mixed = (1..5).fold(inverse, |mixed, turn| mixed ^ inverse.rotate_left(turn));
            let coded = mixed ^ 0x63;
            if let Some(cell) = out.forward.get_mut(usize::from(value)) {
                *cell = coded;
            }
            if let Some(cell) = out.inverse.get_mut(usize::from(coded)) {
                *cell = value;
            }
        }
        out
    })
}

fn double(value: u8) -> u8 {
    value << 1 ^ if value & 0x80 != 0 { 0x1B } else { 0 }
}

fn multiply(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0;
    while b != 0 {
        if b & 1 == 1 {
            out ^= a;
        }
        a = double(a);
        b >>= 1;
    }
    out
}

fn substitute(value: u8) -> u8 {
    boxes().forward.peek8(usize::from(value))
}

fn restore(value: u8) -> u8 {
    boxes().inverse.peek8(usize::from(value))
}

fn xor(a: Block, b: Block) -> Block {
    std::array::from_fn(|i| a.peek8(i) ^ b.peek8(i))
}

fn mix(block: Block, [a, b, c, d]: [u8; 4]) -> Block {
    let rows = [[a, b, c, d], [d, a, b, c], [c, d, a, b], [b, c, d, a]];
    std::array::from_fn(|i| {
        let column = i / 4 * 4;
        rows.get(i % 4)
            .into_iter()
            .flatten()
            .enumerate()
            .fold(0, |sum, (k, factor)| {
                sum ^ multiply(block.peek8(column + k), *factor)
            })
    })
}

struct Aes {
    keys: [Block; 11],
}

impl Aes {
    fn new(payload: &[u8]) -> Self {
        let digest = Sha1::new()
            .chain_update(DER)
            .chain_update(payload)
            .finalize();
        let mut key: Block = std::array::from_fn(|i| digest.peek8(i));
        let mut round = 1;
        let keys = std::array::from_fn(|index| {
            if index > 0 {
                let mut next = key;
                let turned = [key[13], key[14], key[15], key[12]].map(substitute);
                let mut carry = [turned[0] ^ round, turned[1], turned[2], turned[3]];
                for word in next.as_chunks_mut::<4>().0 {
                    for (byte, carry) in word.iter_mut().zip(&mut carry) {
                        *byte ^= *carry;
                        *carry = *byte;
                    }
                }
                round = double(round);
                key = next;
            }
            key
        });
        Self { keys }
    }

    fn encrypt(&self, block: Block) -> Block {
        let mut state = xor(block, self.keys[0]);
        for (round, key) in self.keys.iter().enumerate().skip(1) {
            let coded = state.map(substitute);
            state = std::array::from_fn(|i| coded.peek8((i + 4 * (i % 4)) % 16));
            if round < 10 {
                state = mix(state, [2, 3, 1, 1]);
            }
            state = xor(state, *key);
        }
        state
    }

    fn decrypt(&self, block: Block) -> Block {
        let mut state = xor(block, self.keys[10]);
        for (round, key) in self.keys.iter().enumerate().take(10).rev() {
            let shifted: Block = std::array::from_fn(|i| state.peek8((i + 16 - 4 * (i % 4)) % 16));
            state = xor(shifted.map(restore), *key);
            if round > 0 {
                state = mix(state, [14, 11, 13, 9]);
            }
        }
        state
    }
}

fn subkey(block: Block) -> Block {
    let mut out: Block = std::array::from_fn(|i| {
        let next = if i < 15 { block.peek8(i + 1) >> 7 } else { 0 };
        block.peek8(i) << 1 | next
    });
    if block[0] & 0x80 != 0 {
        out[15] ^= 0x87;
    }
    out
}

fn blocks_of(signature: &[u8]) -> [Block; 6] {
    std::array::from_fn(|k| std::array::from_fn(|i| signature.peek8(16 * k + i)))
}

fn aes_encrypt(payload: &[u8], signature: &[u8]) -> Vec<u8> {
    let aes = Aes::new(payload);
    let mut blocks = blocks_of(signature);
    let mut last = [0; 16];
    for block in &mut blocks {
        *block = aes.encrypt(xor(*block, last));
        last = *block;
    }
    let mask = subkey(xor(last, blocks[0]));
    let mut last = [0; 16];
    for block in blocks.iter_mut().rev() {
        let kept = xor(*block, mask);
        *block = xor(aes.encrypt(kept), last);
        last = kept;
    }
    blocks.concat()
}

fn aes_decrypt(payload: &[u8], signature: &[u8]) -> Vec<u8> {
    let aes = Aes::new(payload);
    let mut blocks = blocks_of(signature);
    let mut last = [0; 16];
    for block in blocks.iter_mut().rev() {
        last = aes.decrypt(xor(last, *block));
        *block = last;
    }
    let mask = subkey(xor(last, blocks[5]));
    let mut last = [0; 16];
    for block in &mut blocks {
        let kept = xor(*block, mask);
        *block = xor(aes.decrypt(kept), last);
        last = kept;
    }
    blocks.concat()
}

fn power(signature: &[u8], exponent: &[u8]) -> Vec<u8> {
    let number = BigUint::from_bytes_be(signature).modpow(
        &BigUint::from_bytes_be(exponent),
        &BigUint::from_bytes_be(DER.part(0x18, 0x18 + 0x61)),
    );
    let digits = number.to_bytes_be();
    let mut out = vec![0; SIGNATURE.saturating_sub(digits.len())];
    out.extend(digits);
    out
}

pub fn verify(data: &[u8]) -> Option<Vec<u8>> {
    let split = data.len().checked_sub(SIGNATURE)?;
    let (payload, signature) = (data.part(0, split), data.part(split, data.len()));
    let message = power(signature, DER.part(0x7B, 0x7E));
    [0, 0x80].into_iter().find_map(|top| {
        let mut signature = message.clone();
        if let Some(first) = signature.first_mut() {
            *first |= top;
        }
        let mut out = payload.to_vec();
        out.extend(aes_decrypt(payload, &signature));
        let body = out.len() - 8;
        let digest = Sha1::digest(out.part(0, body));
        (digest.part(0, 8) == out.part(body, body + 8)).then_some(out)
    })
}

pub fn sign(data: &[u8]) -> Vec<u8> {
    let split = data.len().saturating_sub(SIGNATURE);
    let mut out = data.part(0, data.len().saturating_sub(8)).to_vec();
    let digest = Sha1::digest(&out);
    out.extend(digest.part(0, 8));
    let payload = out.part(0, split).to_vec();
    let mut signature = aes_encrypt(&payload, out.part(split, out.len()));
    if let Some(first) = signature.first_mut() {
        *first &= 0x7F;
    }
    let mut out = payload;
    out.extend(power(&signature, &PRIVATE));
    out
}

pub fn resign_save(raw: &mut [u8]) -> Result<()> {
    let len = raw.len();
    let Some((at, size)) = signature_place(len) else {
        return Err(Error::value("sauvegarde 7G : taille inconnue"));
    };
    let mut data = Sha256::digest(raw.part(len - 0x200, len - 0x200 + size)).to_vec();
    data.resize(SIGNED, 0);
    crate::bytes::Patch::store(raw, at, &sign(&data))
}

pub fn check_save(raw: &[u8]) -> bool {
    let len = raw.len();
    signature_place(len).is_some_and(|(at, size)| {
        let table = Sha256::digest(raw.part(len - 0x200, len - 0x200 + size));
        verify(raw.part(at, at + SIGNED)).is_some_and(|out| *out.part(0, 0x20) == *table)
    })
}
