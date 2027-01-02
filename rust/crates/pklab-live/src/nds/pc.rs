use super::{
    ram::{is_pointer, View},
    Battle, Game, Reader, BASE, SIZE,
};
use crate::request::{PC_BUSY, PC_MISSING};
use pklab_emu::Emulator;
use pklab_rom::nds::narc;
mod unova;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edition {
    Platinum,
    Diamond,
    SoulSilver,
}

impl Edition {
    fn commands(self) -> u32 {
        match self {
            Self::Diamond => 0x2d2,
            Self::Platinum => 0x348,
            Self::SoulSilver => 0x355,
        }
    }
    fn id(self) -> u16 {
        if self == Self::SoulSilver {
            2010
        } else {
            PC_ID
        }
    }
    fn storage(self) -> &'static [u8] {
        if self == Self::SoulSilver {
            &[
                96, 0, 234, 2, 174, 0, 6, 0, 1, 0, 0, 0, 0, 0, 175, 0, 158, 0, 2, 150, 0, 174, 0,
                6, 0, 1, 0, 1, 0, 0, 0, 175, 0, 235, 2, 97, 0, 2, 0,
            ]
        } else {
            STORAGE
        }
    }
}
const PC_ID: u16 = 2018;
const TRIGGER: [u8; 14] = [
    1,
    1,
    0,
    0,
    0,
    0,
    1,
    0,
    1,
    0,
    PC_ID as u8,
    (PC_ID >> 8) as u8,
    0,
    0,
];
const STORAGE: &[u8] = &[
    188, 0, 6, 0, 1, 0, 0, 0, 0, 0, 189, 0, 171, 0, 2, 161, 0, 188, 0, 6, 0, 1, 0, 1, 0, 0, 0, 189,
    0, 97, 0, 2, 0,
];

fn pointer(v: View, addr: u32) -> Option<u32> {
    v.u32(addr).ok().filter(|&p| is_pointer(p))
}

fn field_allocation(v: View, address: u32, size: u32) -> bool {
    v.words(address - 32) == Ok([0x5544, size])
        && v.u8(address - 4) == Ok(11)
        && v.bytes(address, size as usize).is_ok()
}

fn storage_allowed(zone: u32, edition: Edition) -> bool {
    if edition == Edition::SoulSilver {
        matches!(zone, 6..=539)
            && !matches!(zone, 96 | 109 | 173 | 174 | 207 | 265..=278 | 281..=287 | 343..=357 | 412 | 413 | 487 | 516)
    } else {
        matches!(zone, 3..=592)
            && !matches!(zone, 28 | 118 | 223 | 251 | 326..=333 | 466 | 493 | 504..=509 | 558 | 562..=568 | 573..=583 | 586)
    }
}

fn free(v: View, field: u32, party: u32, edition: Edition) -> bool {
    let (avatar_at, object_at, place, save_delta, running, field_size, avatar_size, move_at) =
        match edition {
            Edition::Platinum => (60, 48, 4576, 0xb4, 104, 0xdc, 0x50, 20),
            Edition::Diamond => (56, 44, 4512, 0x2ac, 100, 0xc8, 0x4c, 16),
            Edition::SoulSilver => (64, 48, 4508, 0xa8, 108, 0x138, 0x50, 16),
        };
    let (Some(process), Some(events), Some(avatar)) = (
        pointer(v, field),
        pointer(v, field + 20),
        pointer(v, field + avatar_at),
    ) else {
        return false;
    };
    let Some(object) = pointer(v, avatar + object_at) else {
        return false;
    };
    let location = party + place;
    let Ok([zone, _, x, y, _]) = v.words(location) else {
        return false;
    };
    let johto = edition == Edition::SoulSilver;
    let allowed = if johto {
        storage_allowed(zone, edition)
            && pointer(v, field + 116).is_some()
            && v.u32(field + 172) == Ok(0)
    } else {
        storage_allowed(zone, edition) && v.u32(field + running + 8) == Ok(0)
    };
    allowed
        && v.u32(field + 12) == Ok(party - save_delta)
        && v.u32(field + 16) == Ok(0)
        && v.u32(field + if johto { 32 } else { 28 }) == Ok(location)
        && v.words(field + running) == Ok([1, 0])
        && v.words(field + running + 20) == Ok([0, 0, 0, 0])
        && (edition != Edition::Platinum || v.u32(field + 184) == Ok(0))
        && pointer(v, process).is_some()
        && v.words(process + 4) == Ok([0, 0, 0])
        && field_allocation(v, field, field_size)
        && field_allocation(v, process, 0x20)
        && field_allocation(v, avatar, avatar_size)
        && field_allocation(v, events, if johto { 0x9f4 } else { 0xad8 })
        && v.words(avatar + move_at) == Ok([0, 0, 0])
        && v.u32(avatar + 4) == Ok(0)
        && v.u32(avatar).is_ok_and(|flags| flags & !0x12 == 0)
        && v.u32(object + 8) == Ok(255)
        && v.u32(object + 88) == Ok(x)
        && v.u32(object + 100) == Ok(x)
        && v.u32(object + 96) == Ok(y)
        && v.u32(object + 108) == Ok(y)
}

fn unique(code: &[u8], pattern: &[u8]) -> Option<u32> {
    let mut hits = code
        .windows(pattern.len())
        .enumerate()
        .step_by(4)
        .filter(|(_, w)| *w == pattern);
    let (i, _) = hits.next()?;
    hits.next().is_none().then_some(BASE + i as u32)
}

fn offline_and_visible(v: View, edition: Edition) -> Option<()> {
    let code = v.bytes(BASE, 0x80000).ok()?;
    let fade = unique(
        code,
        b"\x03\x48\x80\x89\x00\x28\x01\xd1\x01\x20\x70\x47\x00\x20\x70\x47",
    )?;
    let (comm, call, global, slot) = match edition {
        Edition::Diamond => (
            unique(code, b"\x08\xb5\x06\x48\x40\x68\x00\x28\x05\xd0")?,
            22,
            28,
            4,
        ),
        Edition::Platinum | Edition::SoulSilver => (
            unique(code, b"\x08\xb5\x07\x48\x80\x68\x00\x28\x07\xd0")?,
            26,
            32,
            8,
        ),
    };
    let hi = v.u16(comm + call).ok()?;
    let lo = v.u16(comm + call + 2).ok()?;
    if hi & 0xf800 != 0xf000 || lo & 0xf800 != 0xf800 {
        return None;
    }
    let distance = ((i32::from(hi & 2047) << 21) >> 9) + i32::from(lo & 2047) * 2;
    let server = (comm + call + 4).checked_add_signed(distance)?;
    if v.bytes(server, 16).ok()?
        != b"\x03\x48\x80\x68\x00\x28\x01\xd0\x01\x20\x70\x47\x00\x20\x70\x47"
    {
        return None;
    }
    (v.u16(pointer(v, fade + 16)? + 12).ok()? == 0
        && v.u32(pointer(v, comm + global)? + slot).ok()? == 0
        && v.u32(pointer(v, server + 16)? + 8).ok()? == 0)
        .then_some(())
}

struct Plan<'a> {
    edition: Edition,
    common: &'a [u8],
    offset: usize,
}

fn plan(rom: &[u8]) -> Option<Plan<'_>> {
    let (edition, path, member) = match (Game::of_title(rom)?.key, rom.get(12..15)?) {
        ("POKEMON PL", b"CPU") => (Edition::Platinum, "fielddata/script/scr_seq.narc", 211),
        ("POKEMON SS", b"IPG") | ("POKEMON HG", b"IPK") => (Edition::SoulSilver, "a/0/1/2", 3),
        ("POKEMON D", b"ADA") | ("POKEMON P", b"APA") => (
            Edition::Diamond,
            "fielddata/script/scr_seq_release.narc",
            205,
        ),
        _ => return None,
    };
    let (a, b) = *narc::spans(rom, path).ok()?.get(member)?;
    common_script(rom.get(a..b)?, edition)
}

fn common_script(common: &[u8], edition: Edition) -> Option<Plan<'_>> {
    let (start, storage): (&[u8], _) = if edition == Edition::SoulSilver {
        (
            &[97, 2, 96, 0, 73, 0, 11, 6, 26, 0, 14, 0, 0, 0],
            [158, 0, 2, 150, 0],
        )
    } else {
        (&[0x60, 0, 0x49, 0, 12, 6, 26, 0], [171, 0, 2, 161, 0])
    };
    let end = usize::from(edition.id() - 2000) * 4 + 4;
    let offset = end + crate::bytes::u32_at(common, end - 4)? as usize;
    if common.len() > 0x10000
        || !common
            .get(offset..offset + 2 + edition.storage().len())?
            .starts_with(start)
        || common.windows(start.len()).filter(|w| *w == start).count() != 1
        || common
            .windows(storage.len())
            .filter(|w| *w == storage)
            .count()
            != 1
    {
        return None;
    }
    Some(Plan {
        common,
        offset,
        edition,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Field {
    field: u32,
    init: u32,
}

fn locate(ram: &[u8], rom: &[u8], edition: Edition) -> Option<Field> {
    let game = Game::detect(ram)?;
    let v = View::new(ram);
    if v.bytes(0x023f_fe00, 16).ok()? != rom.get(..16)? {
        return None;
    }
    let reader = Reader::locate(ram, game, 8)?;
    let root = pointer(v, reader.anchor())?;
    let Battle::Pointed { flag, .. } = game.battle else {
        return None;
    };
    if v.u32(root + flag).ok()? != 0 {
        return None;
    }
    let party = root + game.party;
    if !reader.is_player(v, party, false) {
        return None;
    }
    offline_and_visible(v, edition)?;
    let mut found = v
        .addresses_of(party + game.place.0 as u32)
        .map(|p| {
            p - if edition == Edition::SoulSilver {
                32
            } else {
                28
            }
        })
        .filter(|&f| free(v, f, party, edition));
    let field = found.next()?;
    if found.next().is_some() {
        return None;
    }
    Some(Field {
        field,
        init: pointer(v, field + 20)? + 0x820,
    })
}

pub fn supports(rom: &[u8]) -> bool {
    if Game::of_title(rom).is_some_and(|game| game.gen == 5) {
        return unova::plan(rom).is_some();
    }
    plan(rom).is_some()
}

#[cfg(test)]
pub(crate) fn code_is_known(rom: &[u8]) -> bool {
    let (code, _) = pklab_rom::nds::code::arm9_read(rom).unwrap();
    let mut ram = vec![0; SIZE];
    let start = u32::from_le_bytes(rom[0x28..0x2C].try_into().unwrap());
    let start = (start - BASE) as usize;
    ram[start..start + code.len()].copy_from_slice(&code);
    let v = View::new(&ram);
    match plan(rom) {
        Some(plan) => offline_and_visible(v, plan.edition).is_some(),
        None => unova::code_is_known(v),
    }
}

pub fn can_open(ram: &[u8], rom: &[u8]) -> bool {
    if Game::of_title(rom).is_some_and(|g| g.gen == 5) {
        return unova::can_open(ram, rom);
    }
    plan(rom)
        .and_then(|p| locate(ram, rom, p.edition))
        .is_some()
}

fn paused_script(v: View, field: u32, p: &Plan) -> Option<u32> {
    let task = pointer(v, field + 16)?;
    let manager = pointer(v, task + 12)?;
    let ctx = pointer(v, manager + 56)?;
    let scripts = pointer(v, ctx + 124)?;
    let pos = scripts + p.offset as u32 + 2;
    if v.u32(task).ok()? != 0
        || v.u32(task + 24).ok()? != field
        || v.u32(manager).ok()? != 0x3643f
        || v.u16(manager + 10).ok()? != p.edition.id()
        || v.u16(ctx).ok()? != 0x100
        || v.u32(ctx + 96).ok()? != p.edition.commands()
        || v.u32(ctx + 116).ok()? != task
        || v.u32(ctx + 128).ok()? != field
        || v.u32(ctx + 8).ok()? != pos
        || v.bytes(scripts, p.common.len()).ok()? != p.common
    {
        return None;
    }
    Some(pos)
}

fn settled<C: Emulator + ?Sized, T>(
    core: &mut C,
    ram: &mut [u8],
    find: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    (0..4).find_map(|_| {
        core.read(BASE, ram);
        let found = find(ram);
        if found.is_none() {
            core.run_frame(0);
        }
        found
    })
}

pub fn open<C: Emulator + ?Sized>(
    core: &mut C,
    rom: &[u8],
    rest: impl Fn(&mut C) -> bool,
) -> Result<(), &'static str> {
    if Game::of_title(rom).is_some_and(|g| g.gen == 5) {
        return unova::open(core, rom, rest).map_err(|e| e.unwrap_or(PC_BUSY));
    }
    let plan = plan(rom).ok_or(PC_MISSING)?;
    let mut ram = vec![0; SIZE];
    let field = settled(core, &mut ram, |ram| locate(ram, rom, plan.edition)).ok_or(PC_BUSY)?;
    let before = core
        .save_state()
        .map_err(|_| "Impossible de sécuriser l’ouverture du PC.")?;
    let rested = (0..4).any(|_| rest(core));
    core.read(BASE, &mut ram);
    if !rested || locate(&ram, rom, plan.edition) != Some(field) {
        return Err(PC_BUSY);
    }
    let mut original = [0; 14];
    core.read(field.init, &mut original);
    let mut trigger = TRIGGER;
    trigger[10..12].copy_from_slice(&plan.edition.id().to_le_bytes());
    core.write(field.init, &trigger);
    for _ in 0..8 {
        core.run_frame(0);
        let rested = rest(core);
        core.read(BASE, &mut ram);
        let v = View::new(&ram);
        if v.bytes(field.init, 14) != Ok(&trigger[..])
            || pointer(v, field.field + 20) != Some(field.init - 0x820)
        {
            break;
        }
        let context = pointer(v, field.field + 16)
            .and_then(|task| pointer(v, task + 12))
            .and_then(|manager| pointer(v, manager + 56));
        if context.is_some() && rested {
            let Some(pos) = paused_script(v, field.field, &plan) else {
                break;
            };
            core.write(field.init, &original);
            let storage = plan.edition.storage();
            core.write(pos, storage);
            let mut check = vec![0; storage.len()];
            core.read(pos, &mut check);
            let mut restored = [0; 14];
            core.read(field.init, &mut restored);
            if check == storage && restored == original {
                return Ok(());
            }
            break;
        }
    }
    core.load_state(&before)
        .map_err(|_| "Échec de restauration de l’état DS.")?;
    Err(PC_BUSY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nds::BASE;

    fn put(ram: &mut [u8], addr: u32, value: u32) {
        let i = (addr - BASE) as usize;
        ram[i..i + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn only_a_stationary_walker_in_a_free_field_can_open_storage() {
        let party = BASE + 0x200000;
        let field = BASE + 0x230000;
        let process = field + 0x200;
        let events = field + 0x2000;
        let avatar = field + 0x4000;
        let object = avatar + 0x200;
        let location = party + 4576;
        let mut ram = vec![0; SIZE];
        for (addr, size) in [(field, 0xdc), (process, 0x20), (avatar, 0x50)] {
            put(&mut ram, addr - 32, 0x5544);
            put(&mut ram, addr - 28, size);
            put(&mut ram, addr - 4, 11);
        }
        for (addr, v) in [
            (field, process),
            (process, field + 0x400),
            (field + 12, party - 0xb4),
            (field + 20, events),
            (field + 28, location),
            (field + 60, avatar),
            (field + 104, 1),
            (events - 32, 0x5544),
            (events - 28, 0xad8),
            (events - 4, 11),
            (location, 343),
            (avatar + 48, object),
            (object + 8, 255),
            (object + 88, 20),
            (object + 100, 20),
            (object + 96, 21),
            (object + 108, 21),
            (location + 8, 20),
            (location + 12, 21),
        ] {
            put(&mut ram, addr, v);
        }
        let ready = |b: &[u8]| free(View::new(b), field, party, Edition::Platinum);
        assert!(ready(&ram));
        for (addr, v) in [
            (process + 4, field),
            (process + 8, 1),
            (process + 12, 1),
            (field + 16, field),
            (field + 104, 0),
            (field + 112, 1),
            (field + 124, field),
            (location, 504),
            (location, 251),
            (avatar + 20, 1),
            (avatar + 24, 2),
            (avatar + 28, 1),
            (avatar + 28, 2),
            (object + 88, 19),
            (events - 28, 0),
            (field + 20, 0xffff_fffc),
        ] {
            let old = View::new(&ram).u32(addr).unwrap();
            put(&mut ram, addr, v);
            assert!(!ready(&ram), "{addr:x}");
            put(&mut ram, addr, old);
        }
        assert!(!ready(&ram[..32]));
        for (addr, value) in [
            (field - 28, 0x138),
            (field + 12, party - 0xa8),
            (field + 32, party + 4508),
            (field + 64, avatar),
            (field + 108, 1),
            (field + 116, BASE + 0x80000),
            (events - 28, 0x9f4),
            (avatar - 4, 0xffffff0b),
            (party + 4508, 33),
            (party + 4516, 20),
            (party + 4520, 21),
        ] {
            put(&mut ram, addr, value);
        }
        let ready = |b: &[u8]| free(View::new(b), field, party, Edition::SoulSilver);
        assert!(ready(&ram));
        for (addr, value) in [
            (field + 16, field),
            (field + 112, 1),
            (field + 172, 1),
            (avatar + 16, 1),
            (avatar + 24, 2),
            (party + 4508, 343),
            (party + 4508, 265),
            (party + 4508, 271),
            (party + 4508, 284),
        ] {
            let old = View::new(&ram).u32(addr).unwrap();
            put(&mut ram, addr, value);
            assert!(!ready(&ram));
            put(&mut ram, addr, old);
        }
    }

    #[test]
    fn refuses_places_with_a_borrowed_team_or_other_players() {
        for (edition, refused, allowed) in [
            (
                Edition::SoulSilver,
                &[
                    2, 3, 4, 5, 96, 109, 173, 207, 265, 266, 271, 272, 278, 281, 287, 343, 357,
                    412, 413, 487, 516, 540,
                ][..],
                &[
                    6, 33, 61, 153, 264, 279, 280, 288, 342, 358, 411, 414, 515, 517, 539,
                ][..],
            ),
            (
                Edition::Platinum,
                &[
                    0, 1, 2, 28, 118, 223, 251, 326, 333, 466, 493, 504, 509, 558, 562, 568, 573,
                    583, 586, 593,
                ][..],
                &[
                    3, 27, 117, 222, 325, 343, 419, 557, 559, 561, 569, 572, 584, 592,
                ][..],
            ),
        ] {
            for &zone in refused {
                assert!(!storage_allowed(zone, edition), "{zone}");
            }
            for &zone in allowed {
                assert!(storage_allowed(zone, edition), "{zone}");
            }
        }
    }

    #[test]
    fn refuses_ambiguous_or_damaged_script_banks() {
        let mut bank = [0u8; 256];
        bank[72..76].copy_from_slice(&52u32.to_le_bytes());
        bank[128..136].copy_from_slice(&[96, 0, 73, 0, 12, 6, 26, 0]);
        bank[168..173].copy_from_slice(&[171, 0, 2, 161, 0]);
        assert_eq!(common_script(&bank, Edition::Platinum).unwrap().offset, 128);
        assert_eq!(common_script(&bank, Edition::Diamond).unwrap().offset, 128);
        assert!(common_script(&bank[..169], Edition::Platinum).is_none());
        bank.copy_within(128..136, 176);
        assert!(common_script(&bank, Edition::Diamond).is_none());
        bank[176] = 0;
        bank[72..76].fill(255);
        assert!(common_script(&bank, Edition::Platinum).is_none());
        assert!(!can_open(&[], &[]));
    }

    #[test]
    fn accepts_only_the_pc_context_paused_immediately_after_lock_all() {
        let mut ram = vec![0; 4096];
        let field = BASE + 128;
        let task = BASE + 512;
        let manager = BASE + 768;
        let ctx = BASE + 1024;
        let scripts = BASE + 2048;
        let plan = Plan {
            edition: Edition::Platinum,
            common: &[96, 0, 73, 0],
            offset: 0,
        };
        for (addr, value) in [
            (field + 16, task),
            (task + 12, manager),
            (task + 24, field),
            (manager, 0x3643f),
            (manager + 8, u32::from(PC_ID) << 16),
            (manager + 56, ctx),
            (ctx, 0x100),
            (ctx + 8, scripts + 2),
            (ctx + 96, 0x348),
            (ctx + 116, task),
            (ctx + 124, scripts),
            (ctx + 128, field),
        ] {
            put(&mut ram, addr, value);
        }
        ram[2048..2052].copy_from_slice(plan.common);
        let check = |bytes: &[u8]| paused_script(View::new(bytes), field, &plan);
        assert_eq!(check(&ram), Some(scripts + 2));
        for addr in [
            task,
            task + 24,
            manager,
            manager + 10,
            ctx + 8,
            ctx + 96,
            ctx + 116,
            ctx + 128,
            scripts + 2,
        ] {
            let i = (addr - BASE) as usize;
            ram[i] ^= 1;
            assert!(check(&ram).is_none());
            ram[i] ^= 1;
        }
    }

    #[test]
    fn blocks_fades_and_both_wireless_managers() {
        let mut ram = vec![0; 0x80000];
        ram[0..16]
            .copy_from_slice(b"\x03\x48\x80\x89\x00\x28\x01\xd1\x01\x20\x70\x47\x00\x20\x70\x47");
        ram[64..74].copy_from_slice(b"\x08\xb5\x07\x48\x80\x68\x00\x28\x07\xd0");
        ram[90..94].copy_from_slice(&[0, 240, 17, 248]);
        ram[128..144]
            .copy_from_slice(b"\x03\x48\x80\x68\x00\x28\x01\xd0\x01\x20\x70\x47\x00\x20\x70\x47");
        for (i, p) in [(16, 256), (96, 512), (144, 768)] {
            put(&mut ram, BASE + i, BASE + p);
        }
        assert!(offline_and_visible(View::new(&ram), Edition::Platinum).is_some());
        assert!(offline_and_visible(View::new(&ram), Edition::Diamond).is_none());
        for i in [268, 520, 776] {
            ram[i] = 1;
            assert!(offline_and_visible(View::new(&ram), Edition::Platinum).is_none());
            ram[i] = 0;
        }
        ram.copy_within(0..16, 1024);
        assert!(offline_and_visible(View::new(&ram), Edition::Platinum).is_none());
    }
}
