use crate::bytes::{clip, count, find_all, part, put, u16_at, u32_at, u8_at};
use crate::error::{refuse, Res, RomError};
use crate::gba::{blank_runs, call_target, once, once_bytes, target, GBA};
use crate::level_cap_ds::steps;
use crate::tables::gen3::*;
use std::collections::HashMap;

const MAGIC: &[u8] = b"PKLVLCAP";
const BANK: usize = 0x4000;
const CAPS3: usize = 12;
const CODE3: usize = MAGIC.len() + CAPS3;
const NOP: [u8; 2] = [0xC0, 0x46];

type Edits = Vec<(usize, Vec<u8>)>;

pub fn is_gen2(game: &str) -> bool {
    matches!(game, "GOLD" | "SILVER" | "CRYSTAL")
}

pub fn is_gen3(game: &str) -> bool {
    matches!(
        game,
        "RUBY" | "SAPPHIRE" | "EMERALD" | "FIRERED" | "LEAFGREEN"
    )
}

pub fn title_of(game: &str) -> &'static str {
    TITLES.iter().find(|(k, _)| *k == game).map_or("", |t| t.1)
}

pub fn game_of(title: &str) -> Option<&'static str> {
    TITLES.iter().find(|(_, t)| *t == title).map(|(k, _)| *k)
}

fn checked(caps: &[u8], game: &str) -> Res<Vec<u8>> {
    let wanted = steps(game).map_or(0, <[_]>::len);
    if caps.len() != wanted {
        return refuse(format!("{} plafonds au lieu de {wanted}", caps.len()));
    }
    if caps.iter().any(|c| !(2..=100).contains(c)) {
        return refuse("plafond hors de 2 à 100");
    }
    let mut top = 0;
    Ok(caps
        .iter()
        .map(|c| {
            top = top.max(*c);
            top
        })
        .collect())
}

fn previous(rom: &[u8], code_at: usize, jump: impl Fn(usize) -> Vec<u8>) -> Res<Option<usize>> {
    match find_all(rom, MAGIC)[..] {
        [] => Ok(None),
        [at] if count(rom, &jump(at + code_at)) == 1 => Ok(Some(at)),
        _ => refuse("ancien plafond illisible"),
    }
}

#[derive(Default)]
struct Asm2 {
    out: Vec<u8>,
    labels: HashMap<&'static str, usize>,
    jumps: Vec<(usize, &'static str)>,
}

impl Asm2 {
    fn raw(&mut self, bytes: &[u8]) {
        self.out.extend(bytes);
    }

    fn word(&mut self, op: u8, value: u16) {
        let [lo, hi] = value.to_le_bytes();
        self.out.extend([op, lo, hi]);
    }

    fn label(&mut self, name: &'static str) {
        self.labels.insert(name, self.out.len());
    }

    fn jump(&mut self, op: u8, name: &'static str) {
        self.out.extend([op, 0]);
        self.jumps.push((self.out.len(), name));
    }

    fn done(mut self) -> Res<Vec<u8>> {
        for (at, name) in self.jumps {
            let to = self.labels.get(name).ok_or(RomError::Truncated)?;
            let Ok(step) = i8::try_from(*to as i64 - at as i64) else {
                return refuse("saut trop long");
            };
            self.out[at - 1] = step as u8;
        }
        Ok(self.out)
    }
}

fn in_bank(at: usize) -> u16 {
    (at % BANK + BANK) as u16
}

fn bank_free(rom: &[u8], bank: usize) -> Res<(usize, i64)> {
    let zone = part(rom, bank * BANK, BANK)?;
    let empty = zone.iter().rev().take_while(|b| **b == 0).count();
    Ok(((bank + 1) * BANK - empty + 16, empty as i64 - 16))
}

fn jump2(at: usize) -> Vec<u8> {
    let [lo, hi] = in_bank(at).to_le_bytes();
    vec![0x3E, (at / BANK) as u8, 0x21, lo, hi, 0xCF, 0, 0, 0, 0]
}

fn patch2(rom: &[u8], caps: Vec<u8>) -> Res<Edits> {
    if let Some(old) = previous(rom, MAGIC.len() + caps.len(), jump2)? {
        return Ok(vec![(old + MAGIC.len(), caps)]);
    }
    let all = (0, rom.len());
    let m = once(&G2_SITE, rom, "calcul de l'expérience", all)?;
    let zone = (m.start, m.start + 220);
    let e = once(&G2_EXP, rom, "calcul du niveau maximal", zone)?;
    let badges = u16_at(
        once(&G2_JOHTO, rom, "badges de Johto", all)?.bytes("g1")?,
        0,
    )?;
    let ([a, b], [c, d]) = (badges.wrapping_add(1).to_le_bytes(), badges.to_le_bytes());
    once_bytes(
        &[0xFA, a, b, 0x47, 0xFA, c, d, 0x4F],
        rom,
        "badges de Kanto",
    )?;
    let (s0, s1) = (u16_at(m.bytes("s0")?, 0)?, u16_at(m.bytes("s1")?, 0)?);
    let q3 = m.byte("q3")?;
    if u32::from(s1) != u32::from(s0) + 1 || Some(m.byte("q2")?) != q3.checked_sub(1) || q3 < 2 {
        return refuse("calcul de l'expérience inattendu");
    }
    let (param, exp_bank) = (m.bytes("param")?, e.byte("bank")?);
    let code = |at: usize| -> Res<Vec<u8>> {
        let mut asm = Asm2::default();
        asm.raw(&[0xF0, q3]);
        asm.word(0xEA, s1);
        asm.raw(&[0xF0, q3 - 1]);
        asm.word(0xEA, s0);
        asm.word(0xFA, badges);
        asm.raw(&[0x67]);
        asm.word(0xFA, badges.wrapping_add(1));
        asm.raw(&[0x6F, 0x01, 0x00, 0x10]);
        asm.label("bit");
        asm.raw(&[0x29, 0x79, 0xCE, 0x00, 0x4F, 0x05]);
        asm.jump(0x20, "bit");
        asm.word(0x21, in_bank(at + MAGIC.len()));
        asm.raw(&[0x09, 0x7E, 0xFE, 0x64, 0xD0, 0x57, 0xD5, 0xAF, 0xCD]);
        asm.raw(param);
        asm.raw(&[0x7E, 0xEA]);
        asm.raw(e.bytes("species")?);
        asm.raw(&[0xCD]);
        asm.raw(e.bytes("base")?);
        asm.raw(&[0xD1, 0x21]);
        asm.raw(e.bytes("exp")?);
        asm.raw(&[0x3E, exp_bank, 0xCF, 0x3E, 0x0A, 0xCD]);
        asm.raw(param);
        asm.raw(&[0xF0, q3, 0x96, 0x5F, 0x2B, 0xF0, q3 - 1, 0x9E, 0x57, 0x2B]);
        asm.raw(&[0xF0, q3 - 2, 0x9E]);
        asm.jump(0x38, "zero");
        asm.raw(&[0xC0]);
        asm.word(0x21, s1);
        asm.raw(&[0x7E, 0x93, 0x2B, 0x7E, 0x9A, 0xD8]);
        asm.jump(0x18, "set");
        asm.label("zero");
        asm.raw(&[0x11, 0x00, 0x00]);
        asm.label("set");
        asm.word(0x21, s0);
        asm.raw(&[0x7A, 0x22, 0x73, 0xC9]);
        asm.done()
    };
    let need = (MAGIC.len() + caps.len() + code(0)?.len()) as i64;
    let mut others = (1..rom.len() / BANK)
        .map(|b| Ok((b, bank_free(rom, b)?.1)))
        .collect::<Res<Vec<_>>>()?;
    others.sort_by_key(|(_, room)| -room);
    let near = [m.start / BANK, usize::from(exp_bank)].map(|b| (b, 0));
    let banks = near.into_iter().chain(others.iter().map(|o| (o.0, 0x400)));
    for (bank, spare) in banks {
        let (at, room) = bank_free(rom, bank)?;
        if room >= need + spare {
            let body = [MAGIC, &caps, &code(at)?].concat();
            let jump = jump2(at + MAGIC.len() + caps.len());
            return Ok(vec![(at, body), (m.at("site")?, jump)]);
        }
    }
    refuse("pas de place libre dans la ROM")
}

#[derive(Clone, Copy)]
enum Op {
    Code(u16),
    Label(&'static str),
    Load(u16, u32),
    Call(&'static str),
    Jump(u16, &'static str),
}

fn asm3(mut items: Vec<Op>) -> Res<Vec<u8>> {
    let (mut labels, mut size) = (HashMap::new(), 0_i64);
    for item in &items {
        match item {
            Op::Label(name) => {
                labels.insert(*name, size);
            }
            Op::Call(_) => size += 4,
            _ => size += 2,
        }
    }
    if size % 4 != 0 {
        items.push(Op::Code(0x46C0));
        size += 2;
    }
    let to = |name: &str| labels.get(name).copied().ok_or(RomError::Truncated);
    let (mut out, mut words) = (Vec::<u16>::new(), Vec::<u32>::new());
    for item in items {
        let here = 2 * out.len() as i64;
        match item {
            Op::Label(_) => {}
            Op::Code(code) => out.push(code),
            Op::Load(reg, value) => {
                let at = words.iter().position(|w| *w == value).unwrap_or_else(|| {
                    words.push(value);
                    words.len() - 1
                });
                let step = size + 4 * at as i64 - ((here + 4) & !3);
                out.push(0x4800 | reg << 8 | (step >> 2) as u16);
            }
            Op::Call(name) => {
                let step = to(name)? - here - 4;
                out.push((0xF000 | step >> 12 & 0x7FF) as u16);
                out.push((0xF800 | step >> 1 & 0x7FF) as u16);
            }
            Op::Jump(code, name) => {
                let step = to(name)? - here - 4;
                out.push(code | (step >> 1 & 0xFF) as u16);
            }
        }
    }
    let mut raw = crate::bytes::pack16(&out);
    raw.extend(crate::bytes::pack32(&words));
    Ok(raw)
}

fn literal(rom: &[u8], at: usize, reg: Option<u16>) -> Res<u32> {
    let code = u16_at(rom, at)?;
    if code >> 11 != 9 || reg.is_some_and(|r| code >> 8 & 7 != r) {
        return refuse("code de l'expérience inattendu");
    }
    u32_at(rom, ((at + 4) & !3) + 4 * usize::from(code & 0xFF))
}

fn jump3(code: usize) -> Vec<u8> {
    let word = (GBA + code as u32) | 1;
    [&[0x00, 0x48, 0x00, 0x47][..], &word.to_le_bytes()].concat()
}

struct Places3 {
    game: &'static str,
    flag: usize,
    holder: u32,
    party: u32,
    mon: usize,
    species: u32,
    exp: usize,
    damage: u32,
    battle: u32,
    site: usize,
}

impl Places3 {
    fn code(&self, caps: u32) -> Res<Vec<u8>> {
        use Op::{Call, Code, Jump, Label, Load};
        let rs = matches!(self.game, "RUBY" | "SAPPHIRE");
        let flags = FLAGS3.iter().find(|(k, _)| *k == self.game);
        let (badge, clear) = flags.map(|f| f.1).ok_or(RomError::Truncated)?;
        let thumb = |at: usize| (GBA + at as u32) | 1;
        let (flag, mon) = (thumb(self.flag), thumb(self.mon));
        let codes = |list: &[u16]| list.iter().map(|c| Code(*c)).collect::<Vec<Op>>();
        let mut items = vec![Code(0xB4FC), Load(0, clear), Load(3, flag), Call("far")];
        items.extend([
            Code(0x2800),
            Jump(0xD100, "out"),
            Code(0x2400),
            Code(0x2500),
        ]);
        items.extend([Label("badge"), Load(0, badge), Code(0x1940), Load(3, flag)]);
        items.push(Call("far"));
        items.extend(codes(&[0x1824, 0x3501, 0x2D08]));
        items.extend([Jump(0xD100, "badge"), Load(1, caps)]);
        items.extend(codes(&[0x5D0C, 0x2C64]));
        items.extend([Jump(0xD200, "out"), Load(0, self.holder)]);
        items.extend(codes(if rs { &[0x7800] } else { &[0x6800, 0x7C00] }));
        items.extend(codes(&[0x2164, 0x4348]));
        items.push(Load(1, self.party));
        items.extend(codes(&[0x1845, 0x1C28, 0x210B]));
        items.extend([Load(3, mon), Call("far")]);
        items.extend(codes(&[0x211C, 0x4348]));
        items.push(Load(1, self.species));
        items.extend(codes(&[0x1840, 0x7CC0]));
        items.extend([Load(1, 404), Code(0x4348), Load(1, GBA + self.exp as u32)]);
        items.extend(codes(&[0x1840, 0x00A1, 0x5846, 0x1C28, 0x2119]));
        items.extend([Load(3, mon), Call("far"), Code(0x1A36)]);
        items.extend([Jump(0xD200, "room"), Code(0x2600), Label("room")]);
        items.push(Load(1, self.damage));
        items.extend(codes(&[0x6808, 0x42B0]));
        items.extend([Jump(0xD900, "out"), Code(0x600E), Label("out")]);
        items.extend([Code(0xBCFC), Load(0, self.battle)]);
        items.extend(codes(if rs {
            &[0x8800, 0x2101, 0x4001]
        } else {
            &[0x6801, 0x2001, 0x4001]
        }));
        items.push(Load(0, thumb(self.site + 10)));
        items.extend(codes(&[0x2900, 0x4700]));
        items.extend([Label("far"), Code(0x4718)]);
        asm3(items)
    }
}

fn places3(rom: &[u8], game: &'static str) -> Res<Places3> {
    let s = once_bytes(G3_LOOP, clip(rom, 0, 0x8_0000), "calcul de l'expérience")?;
    let rs = matches!(game, "RUBY" | "SAPPHIRE");
    let zone = (s + 0x100, s + 0x180);
    let lv = once(&G3_LEVEL, rom, "test du niveau 100", zone)?;
    let mon = call_target(rom, lv.at("g1")?)?;
    let party = literal(rom, lv.start - 4, Some(1))?;
    let pattern = if rs { &G3_SITE_RS } else { &G3_SITE };
    let m = once(pattern, rom, "calcul du gain", (s + 0x200, s + 0x320))?;
    let site = m.at("site")?;
    let damage = literal(rom, m.start - 2, None)?;
    let battle = literal(rom, site, Some(0))?;
    let species = literal(rom, s + 0xC, Some(3))?;
    let holder = if rs {
        let more = literal(rom, lv.start - 14, Some(1))?;
        let base = literal(rom, s + 0x110, Some(5))?;
        base.checked_add(more).unwrap_or(0)
    } else {
        let holder = literal(rom, s + 0x104, Some(5))?;
        if u16_at(rom, lv.start - 10)? != 0x7C01 {
            return refuse("code de l'expérience inattendu");
        }
        holder
    };
    let memory =
        |a: &u32| (0x200_0000..0x204_0000).contains(a) || (0x300_0000..0x300_8000).contains(a);
    if ![party, damage, battle, holder].iter().all(memory) {
        return refuse("adresses inattendues");
    }
    let start = target(species).filter(|at| *at > 0 && at + 28 * 412 < rom.len());
    let growth = |at: usize| (1..412).all(|i| u8_at(rom, at + 28 * i + 0x13).is_ok_and(|v| v <= 5));
    if !start.is_some_and(growth) {
        return refuse("table des espèces inattendue");
    }
    let flag = once(&G3_FLAG, rom, "lecture des badges", (0, rom.len()))?.start;
    let top = |t: &usize| {
        let last = (0..6).map(|i| u32_at(rom, t + 404 * i + 400).ok());
        last.eq(EXP_TOP.iter().map(|v| Some(*v)))
    };
    let first = crate::bytes::pack32(&[0, 1, 8, 27, 64, 125]);
    let tables: Vec<usize> = find_all(rom, &first).into_iter().filter(top).collect();
    let [exp] = tables[..] else {
        return refuse("table d'expérience introuvable");
    };
    Ok(Places3 {
        game,
        flag,
        holder,
        party,
        mon,
        species,
        exp,
        damage,
        battle,
        site,
    })
}

fn patch3(rom: &[u8], game: &'static str, mut caps: Vec<u8>) -> Res<Edits> {
    caps.resize(CAPS3, 0);
    if let Some(old) = previous(rom, CODE3, jump3)? {
        return Ok(vec![(old + MAGIC.len(), caps)]);
    }
    let places = places3(rom, game)?;
    let need = CODE3 + places.code(0)?.len();
    let runs = blank_runs(rom).into_iter().filter(|r| r.0 >= 4096);
    let (size, start) = runs.max().unwrap_or((0, 0));
    let at = (start + 0x1003) & !3;
    if at + need + 0x100 > start + size {
        return refuse("pas de place libre dans la ROM");
    }
    let code = places.code(GBA + (at + MAGIC.len()) as u32)?;
    let jump = jump3(at + CODE3);
    let jump = if places.site % 4 != 0 {
        [&NOP[..], &jump].concat()
    } else {
        [&jump[..], &NOP].concat()
    };
    Ok(vec![
        (at, [MAGIC, &caps, &code].concat()),
        (places.site, jump),
    ])
}

pub fn fix_checksum(rom: &mut [u8]) -> Res<()> {
    let sum = rom.iter().fold(0_u16, |a, b| a.wrapping_add(u16::from(*b)));
    let old = u16::from(u8_at(rom, 0x14E)?) + u16::from(u8_at(rom, 0x14F)?);
    put(rom, 0x14E, &sum.wrapping_sub(old).to_be_bytes())
}

fn try_patch(rom: &mut [u8], game: &str, caps: &[u8]) -> Res<Vec<u8>> {
    let title = title_of(game);
    let Some(game) = game_of(title).filter(|_| !title.is_empty()) else {
        return refuse(format!("jeu non géré : {game}"));
    };
    let caps = checked(caps, game)?;
    let head = if is_gen2(game) { 0x134 } else { 0xA0 };
    if clip(rom, head, head + title.len()) != title.as_bytes() {
        return refuse("la ROM n'est pas celle du jeu annoncé");
    }
    let edits = if is_gen2(game) {
        patch2(rom, caps.clone())?
    } else {
        patch3(rom, game, caps.clone())?
    };
    for (at, data) in edits {
        put(rom, at, &data)?;
    }
    if is_gen2(game) {
        fix_checksum(rom)?;
    }
    Ok(caps)
}

pub fn patch(rom: &mut [u8], game: &str, caps: &[u8], log: &mut Vec<String>) -> bool {
    let caps = match try_patch(rom, game, caps) {
        Ok(caps) => caps,
        Err(error) => {
            log.push(format!("Level cap : NON appliqué ({error})"));
            return false;
        }
    };
    let rows = caps.iter().enumerate();
    let rows: Vec<String> = rows.map(|(k, c)| format!("{k} → niv. {c}")).collect();
    let end = if is_gen3(game) {
        " ; aucun plafond après le titre de Maître"
    } else {
        ""
    };
    log.push(format!(
        "Level cap : plafond selon les badges : {}{end} (Super Bonbon et pension non concernés)",
        rows.join(", ")
    ));
    true
}
