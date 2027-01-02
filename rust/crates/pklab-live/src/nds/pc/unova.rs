use super::{narc, pointer, settled, unique, Emulator, Game, Reader, View, BASE, PC_MISSING, SIZE};

const ID: u16 = 10090;
const START:&[u8]=b"\x1a\0\0\0\x13\xfd\x28\0\x20\x80\0\0\x28\0\x21\x80\0\0\x28\0\x22\x80\0\0\x28\0\x23\x80\0\0\x2e\0\x28\0\x24\x80\0\0";
const CALL: &[u8] = b"\x4f\x01\x29\x80\x02\0";
const END: &[u8] = b"\x30\0\x2f\0\x02\0";

pub(super) struct Layout {
    archive: &'static str,
    sizes: [u32; 4],
    pending: u32,
    request: u32,
    player: u32,
    commands: u32,
    shift: u32,
    fade: u8,
}

const FIRST: Layout = Layout {
    archive: "a/0/5/7",
    sizes: [0x50, 0x170, 0x6cc, 0x30],
    pending: 48,
    request: 0x138,
    player: 140,
    commands: 0x261,
    shift: 0,
    fade: 0xad,
};
const SEQUEL: Layout = Layout {
    archive: "a/0/5/6",
    sizes: [0x54, 0x184, 0x334, 0x30],
    pending: 52,
    request: 0x148,
    player: 148,
    commands: 0x2f3,
    shift: 12,
    fade: 0xa3,
};

pub(super) struct Plan<'a> {
    bank: &'a [u8],
    layout: &'static Layout,
}

pub(super) fn plan(rom: &[u8]) -> Option<Plan<'_>> {
    let layout = match (Game::of_title(rom)?.key, rom.get(12..15)?) {
        ("POKEMON W", b"IRA") | ("POKEMON B", b"IRB") => &FIRST,
        ("POKEMON B2", b"IRE") | ("POKEMON W2", b"IRD") => &SEQUEL,
        _ => return None,
    };
    let spans = narc::spans(rom, layout.archive).ok()?;
    let fade = layout.fade;
    let mut found = spans
        .iter()
        .filter_map(|&(a, b)| rom.get(a..b))
        .filter(|s| s.starts_with(START));
    let s = found.next()?;
    (found.next().is_none()
        && s.len() <= 0x10000
        && s.get(84..86)? == [48, 1]
        && s.get(0x3fc..0x402)? == CALL
        && s.windows(6).filter(|w| *w == CALL).count() == 1
        && s.get(0x3a7..0x3ab)? == [fade + 1, 1, fade + 4, 1]
        && s.get(0x446..0x44c)? == [49, 1, fade, 1, fade + 4, 1]
        && s.get(0x226..0x228)? == [50, 1]
        && s.get(0x23c..0x242)? == END)
        .then_some(Plan { bank: s, layout })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Field {
    gs: u32,
    field: u32,
    status: u32,
    comm: u32,
    core: u32,
    grid: u32,
    state: u32,
}

fn radio_rests(v: View, f: Field) -> bool {
    match v.words(f.comm + 4) {
        Ok([0, 0, 0, 0, 0, 0, 0]) => true,
        Ok([0x10100, 0, 0, 2, owner, beacon, 0]) => owner == f.gs && v.u8(beacon).is_ok(),
        Ok([0x10000, 0, 0, 0x105, owner, 0, 0]) => owner == f.gs,
        _ => false,
    }
}

fn idle(v: View, f: Field, l: &Layout) -> bool {
    v.u32(f.gs + 24) == Ok(0)
        && v.u32(f.gs + l.pending) == Ok(0)
        && v.u32(f.field + l.request) == Ok(0)
        && v.u32(f.status) == Ok(0)
        && v.u32(f.status + 16) == Ok(0)
        && radio_rests(v, f)
        && v.words(f.core + 16) == Ok([0, 0])
        && v.u32(f.core + 32) == Ok(0x90009)
        && matches!(
            v.words(f.core + 36),
            Ok([0, 0, 0] | [1, 0, 1] | [8, 0, 0x10000 | 0x10001])
        )
        && v.words(f.grid) == Ok([0, 1])
        && v.u32(f.state + 64) == Ok(0)
        && v.u8(f.state + 27) == Ok(0)
}

fn field_at(v: View, gs: u32, data: u32, l: &Layout) -> Option<Field> {
    let field = pointer(v, gs + 32)?;
    let status = pointer(v, data + 440)?;
    let comm = pointer(v, gs + 36)?;
    let player = pointer(v, field + l.player)?;
    let core = pointer(v, player + 4)?;
    let grid = pointer(v, player + 8)?;
    let state = data + 276;
    let provider = v.u32(gs + 16).ok().filter(|p| p & 1 == 1)?;
    let global = pointer(v, gs + 4)? - 8;
    let f = Field {
        gs,
        field,
        status,
        comm,
        core,
        grid,
        state,
    };
    if v.u32(global).ok()? != gs
        || v.u32(gs).ok()? != 3
        || v.u32(gs + 12).ok()? != 1
        || v.u32(gs + 20).ok()? != field
        || v.words(field).ok()? != [21, gs, data]
        || v.u32(comm).ok()? != data
        || v.u32(player).ok()? != field
        || v.u32(player + 12).ok()? != 0
        || v.words(core + 4).ok()? != [gs, field, state]
        || v.words(grid + 12).ok()? != [core, field]
        || v.u8(data + 448).ok()? != 0
        || v.u32(pointer(v, core + 28)? + 8).ok()? != 255
        || v.bytes(provider - 1, 8).ok()? != [248, 181, 130, 176, 5, 28, 14, 28]
        || v.bytes(provider + 23, 8).ok()? != [40, 28, 49, 28, 1, 170, 0, 171]
        || !idle(v, f, l)
    {
        return None;
    }
    for (p, size) in [gs, field, data, status].into_iter().zip(l.sizes) {
        if v.words(p - 44).ok()? != [0x5544, size] {
            return None;
        }
    }
    Some(f)
}

pub(super) fn code_is_known(v: View) -> bool {
    let Ok(code) = v.bytes(BASE, 0x80000) else {
        return false;
    };
    unique(code, b"\x80\x79\x70\x47\x01\x81\x70\x47\0\x89\x70\x47\x41\x82\x70\x47\x40\x8a\x70\x47\x42\x7c\x41\x74\x10\x1c\x70\x47\x40\x7c\x70\x47").is_some()
        && unique(code, b"\x6e\x21\x89\0\x40\x58\x70\x47").is_some()
}

pub(super) fn locate(ram: &[u8], rom: &[u8], l: &Layout) -> Option<Field> {
    let v = View::new(ram);
    if v.bytes(0x23ffe00, 16).ok()? != rom.get(..16)? {
        return None;
    }
    let game = Game::detect(ram)?;
    let reader = Reader::locate(ram, game, 8)?;
    let party = reader.anchor();
    let place = reader.location(ram, party)?;
    if !storage_allowed(place.zone, game.is_sequel()) {
        return None;
    }
    if !reader.is_player(v, party, false) {
        return None;
    }
    if !code_is_known(v) {
        return None;
    }
    let mut found = v.addresses_of(party - 8).filter_map(|at| {
        let data = at - 0x194;
        if v.words(data - 44) != Ok([0x5544, l.sizes[2]]) {
            return None;
        }
        let mut systems = v
            .addresses_of(data)
            .filter_map(|p| field_at(v, p - 28, data, l));
        let f = systems.next()?;
        systems.next().is_none().then_some(f)
    });
    let f = found.next()?;
    (found.next().is_none()
        && v.u16(f.state).ok()? == place.zone
        && v.u32(f.state + 4).ok()? >> 16 == u32::from(place.x)
        && v.u32(f.state + 12).ok()? >> 16 == u32::from(place.y))
    .then_some(f)
}

pub(super) fn can_open(ram: &[u8], rom: &[u8]) -> bool {
    plan(rom).is_some_and(|plan| locate(ram, rom, plan.layout).is_some())
}

fn storage_allowed(zone: u16, sequel: bool) -> bool {
    !matches!(zone, 66..=78 | 147..=151 | 279..=288 | 422)
        && if sequel {
            zone <= 614
                && !matches!(zone, 191..=193 | 478..=487 | 490..=493 | 566..=568 | 574 | 586 | 606)
        } else {
            zone <= 426
        }
}

fn paused(v: View, f: Field, p: &Plan) -> Option<u32> {
    let child = pointer(v, f.gs + 24)?;
    let event = pointer(v, child)?;
    let data = pointer(v, event + 12)?;
    let work = pointer(v, data)?;
    let supervisor = pointer(v, data + 4)?;
    let vm = pointer(v, supervisor + 4)?;
    let shift = p.layout.shift;
    let script = pointer(v, vm + 44 + shift)?;
    let fresh = if shift == 0 {
        true
    } else {
        v.words(vm + 12) == Ok([0, 0, 1000])
    };
    if v.u32(child + 16).ok()? != f.gs
        || v.u32(event + 16).ok()? != f.gs
        || v.u32(event).ok()? != 0
        || v.u32(work).ok()? != 0x3643f
        || v.u16(work + 4).ok()? != ID
        || v.words(work + 16).ok()? != [f.gs, event]
        || v.u32(work + 28).ok()? != f.field
        || v.u32(supervisor).ok()? != 0x10004
        || v.u32(vm).ok()? != 0x400100
        || v.u32(vm + 8).ok()? != p.layout.commands
        || v.u32(vm + 40 + shift).ok()? != f.gs
        || !fresh
        || v.words(vm + 12 + shift).ok()?
            != [0x100, 0, script + 86, vm + 304 + shift, vm + 48 + shift]
        || v.bytes(script, p.bank.len()).ok()? != p.bank
        || v.u16(f.status + 18).ok()? != 0
    {
        return None;
    }
    Some(script + 86)
}

pub(super) fn open<C: Emulator + ?Sized>(
    core: &mut C,
    rom: &[u8],
    rest: impl Fn(&mut C) -> bool,
) -> Result<(), Option<&'static str>> {
    let plan = plan(rom).ok_or(Some(PC_MISSING))?;
    let mut ram = vec![0; SIZE];
    let f = settled(core, &mut ram, |ram| locate(ram, rom, plan.layout)).ok_or(None)?;
    let before = core
        .save_state()
        .map_err(|_| Some("Impossible de sécuriser l’ouverture du PC."))?;
    let rested = (0..4).any(|_| rest(core));
    core.read(BASE, &mut ram);
    if !rested || locate(&ram, rom, plan.layout) != Some(f) {
        return Err(None);
    }
    core.write(f.status + 18, &ID.to_le_bytes());
    for _ in 0..8 {
        core.run_frame(0);
        if !rest(core) {
            continue;
        }
        core.read(BASE, &mut ram);
        if let Some(pos) = paused(View::new(&ram), f, &plan) {
            let fade = plan.layout.fade;
            let commands = [
                50,
                1,
                1,
                0,
                fade + 1,
                1,
                fade + 4,
                1,
                79,
                1,
                41,
                128,
                2,
                0,
                fade,
                1,
                fade + 4,
                1,
                48,
                0,
                47,
                0,
                2,
                0,
            ];
            core.write(pos, &commands);
            let mut check = [0; 24];
            core.read(pos, &mut check);
            if commands == check {
                return Ok(());
            }
            break;
        }
    }
    core.load_state(&before)
        .map_err(|_| Some("Échec de restauration de l’état DS."))?;
    Err(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_places_where_the_team_is_not_the_players() {
        for zone in [66, 76, 78, 147, 151, 279, 288, 422, 427, u16::MAX] {
            assert!(!storage_allowed(zone, false), "{zone}");
        }
        for zone in [2, 28, 65, 79, 146, 152, 278, 289, 317, 390, 421, 423, 426] {
            assert!(storage_allowed(zone, false), "{zone}");
        }
        for zone in [
            66, 78, 151, 279, 288, 422, 191, 193, 478, 487, 490, 491, 492, 493, 566, 568, 574, 586,
            606, 615,
        ] {
            assert!(!storage_allowed(zone, true), "{zone}");
        }
        for zone in [2, 28, 190, 194, 427, 437, 438, 477, 488, 489, 494, 565, 614] {
            assert!(storage_allowed(zone, true), "{zone}");
        }
        assert!(plan(&[]).is_none());
        assert!(locate(&[], &[], &FIRST).is_none());
        assert!(locate(&[], &[], &SEQUEL).is_none());
    }

    #[test]
    fn only_a_resting_field_is_free_with_the_c_gear_on_or_off() {
        for layout in [&FIRST, &SEQUEL] {
            refuses_activity(layout);
        }
    }

    fn refuses_activity(layout: &Layout) {
        let mut bytes = vec![0u8; 4096];
        let gs = BASE + 512;
        let field = BASE + 1024;
        let status = BASE + 1536;
        let comm = BASE + 2048;
        let core = BASE + 2560;
        let grid = BASE + 3072;
        let state = BASE + 3584;
        let put = |b: &mut [u8], addr: u32, x: u32| {
            let i = (addr - BASE) as usize;
            b[i..i + 4].copy_from_slice(&x.to_le_bytes());
        };
        put(&mut bytes, core + 32, 0x90009);
        put(&mut bytes, grid + 4, 1);
        let check = |bytes: &[u8]| {
            idle(
                View::new(bytes),
                Field {
                    gs,
                    field,
                    status,
                    comm,
                    core,
                    grid,
                    state,
                },
                layout,
            )
        };
        assert!(check(&bytes));
        for at in [
            gs + 24,
            gs + layout.pending,
            field + layout.request,
            status,
            status + 16,
            comm + 4,
            comm + 12,
            core + 16,
            core + 20,
            core + 36,
            core + 40,
            grid,
            state + 64,
        ] {
            put(&mut bytes, at, 1);
            assert!(!check(&bytes), "{at:x}");
            put(&mut bytes, at, 0);
        }
        for (asked, done, walks) in [
            (1, 1, true),
            (8, 0x10000, true),
            (8, 0x10001, true),
            (2, 1, false),
            (4, 1, false),
            (0x20, 0, false),
            (8, 0, false),
        ] {
            put(&mut bytes, core + 36, asked);
            put(&mut bytes, core + 44, done);
            assert_eq!(check(&bytes), walks, "{asked:x}");
            put(&mut bytes, state + 64, 1);
            assert!(!check(&bytes));
            put(&mut bytes, state + 64, 0);
        }
        put(&mut bytes, core + 36, 0);
        put(&mut bytes, core + 44, 0);
        for (words, rests) in [
            ([0x10100, 0, 0, 2, gs, BASE + 0xcc, 0], true),
            ([0x10000, 0, 0, 0x105, gs, 0, 0], true),
            ([0x100, 0, 0, 0, gs, 0, 0], false),
            ([0x10100, 0, 0, 0x101, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 0, 1, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 1, 1, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 1, 0x102, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 0, 0x103, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 0, 0x104, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 0, 4, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 0, 2, gs, 0, 0], false),
            ([0x10100, 0, 0, 2, field, BASE + 0xcc, 0], false),
            ([0x10200, 0, 0, 2, gs, BASE + 0xcc, 0], false),
            ([0x10100, 0, 0, 2, gs, BASE + 0xcc, 1], false),
            ([0x10000, 0, 0, 0x105, field, 0, 0], false),
        ] {
            for (at, word) in (comm + 4..).step_by(4).zip(words) {
                put(&mut bytes, at, word);
            }
            assert_eq!(check(&bytes), rests, "{words:x?}");
        }
        assert!(!check(&bytes[..1000]));
    }
}
