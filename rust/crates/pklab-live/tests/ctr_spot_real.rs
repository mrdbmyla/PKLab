use pklab_emu::ctr::{native, Nintendo3Ds, Options};
use pklab_emu::{key, Emulator};
use pklab_live::ctr::camera::View;
use pklab_live::ctr::{Game, Memory, Reader, Span, Spot};
use std::path::{Path, PathBuf};
use std::{fs::File, io::BufWriter};
use tempfile::TempDir;

fn boot_keys(frame: u32) -> u32 {
    if (600..608).contains(&frame) {
        key::START
    } else if (1_200..1_208).contains(&frame) || (1_800..1_808).contains(&frame) {
        key::A
    } else {
        0
    }
}

fn probe_boot_keys(frame: u32, key_name: &str) -> u32 {
    if key_name == "POKEMON Y" && (2_400..4_080).contains(&frame) && (frame - 2_400) % 120 < 8 {
        key::B
    } else {
        boot_keys(frame)
    }
}

#[test]
fn boot_input_is_seen_across_sampling_phases() {
    for step in 2..=4 {
        for phase in 0..step {
            assert!(
                (600 + phase..608)
                    .step_by(step as usize)
                    .any(|frame| boot_keys(frame) & key::START != 0),
                "start, step {step}, phase {phase}"
            );
            assert!(
                (phase..1_800)
                    .step_by(step as usize)
                    .any(|frame| boot_keys(frame) & key::A != 0),
                "step {step}, phase {phase}"
            );
        }
    }
}

#[test]
fn title_gets_time_to_render_before_start_input() {
    assert!((0..600).all(|frame| boot_keys(frame) == 0));
    assert!((600..608).all(|frame| boot_keys(frame) == key::START));
    assert!((608..1_200).all(|frame| boot_keys(frame) == 0));
    assert!((1_200..1_208).all(|frame| boot_keys(frame) == key::A));
    assert!((1_208..1_800).all(|frame| boot_keys(frame) == 0));
    assert!((1_800..1_808).all(|frame| boot_keys(frame) == key::A));
    assert!((1_808..2_400).all(|frame| boot_keys(frame) == 0));
}

const ROOT: &str = r"C:\pkmn\_3dstest\exe2m\ctr23";
const Y_TITLE: u64 = 0x0004_0000_0005_5E00;
const OR_TITLE: u64 = 0x0004_0000_0011_C400;
const OR_TEXT_PADDING: u32 = 0x0057_9604;
const OR_TEXT_PADDING_SIZE: usize = 0x9FC;

fn heap_field(base: u32, offset: i32, size: u32) -> Option<u32> {
    let heap = 0x0800_0000..0x1000_0000;
    let at = base.checked_add_signed(offset)?;
    let end = at.checked_add(size)?;
    (base.is_multiple_of(4) && heap.contains(&base) && heap.contains(&at) && end <= heap.end)
        .then_some(at)
}

const CANDIDATE_STRIDE: u32 = 0xAB0;

fn table_size(base: u32, count: u16) -> Option<usize> {
    if !(1..=64).contains(&count) {
        return None;
    }
    let bytes = u32::from(count).checked_mul(CANDIDATE_STRIDE)?;
    heap_field(base, 0, bytes)?;
    usize::try_from(bytes).ok()
}

#[test]
fn or_table_needs_a_bounded_capacity_and_a_complete_heap_span() {
    let base = 0x0800_0000;
    assert_eq!(table_size(base, 1), Some(0xAB0));
    assert_eq!(table_size(base, 64), Some(0x2_AC00));
    assert_eq!(table_size(0x1000_0000 - 0xAB0, 1), Some(0xAB0));
    for (address, count) in [
        (base, 0),
        (base, 65),
        (base, u16::MAX),
        (0, 1),
        (base + 2, 1),
        (0x1000_0000 - 0xAB0, 2),
        (0xFFFF_FFFC, 1),
    ] {
        assert_eq!(table_size(address, count), None);
    }
}

#[test]
fn or_pair_needs_movement_in_one_zone_even_if_raw_does_not_change() {
    let mut trace = OrTrace::default();
    let mut spot = Spot {
        zone: 14,
        point: [675.0, 20.0, 495.0],
        is_girl: false,
    };
    trace.record(1, spot, 1, "idle");
    spot.zone = 266;
    spot.point = [279.0, 2.8, 441.0];
    trace.record(2, spot, 0, "LEFT");
    assert!(!trace.paired);
    trace.record(3, spot, 1, "idle");
    assert!(!trace.paired);
    spot.point[0] += 18.0;
    trace.record(4, spot, 1, "RIGHT");
    assert!(trace.paired);
    assert!(!trace.opposite);
    spot.point[0] -= 18.0;
    trace.record(5, spot, 1, "LEFT");
    spot.point[0] += 1.0;
    trace.record(6, spot, 1, "idle");
    assert!(!trace.opposite);
    spot.point[0] += 17.0;
    trace.record(7, spot, 1, "RIGHT");
    assert!(trace.opposite);
}

#[test]
fn or_heap_fields_require_aligned_pointers_and_a_complete_span() {
    assert_eq!(heap_field(0x08C6_A894, -0xE2, 2), Some(0x08C6_A7B2));
    assert_eq!(heap_field(0x0FFF_FFFC, 0, 4), Some(0x0FFF_FFFC));
    for (base, offset, size) in [
        (0, 0, 4),
        (0x0800_0002, 0, 4),
        (0x0800_0000, -2, 2),
        (0x1000_0000, -4, 4),
        (0x0FFF_FFFC, 2, 4),
        (0x0800_0000, i32::MIN, 4),
        (0x0800_0000, 0, u32::MAX),
    ] {
        assert_eq!(heap_field(base, offset, size), None);
    }
}

struct Live<'a>(&'a mut Nintendo3Ds);

impl Memory for Live<'_> {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        spans
            .iter()
            .map(|(address, size)| {
                if !self.0.is_mapped(*address, *size) {
                    return None;
                }
                let mut raw = vec![0; *size];
                Emulator::read(self.0, *address, &mut raw);
                Some(raw)
            })
            .collect()
    }

    fn write(&mut self, _: u32, _: &[u8]) -> bool {
        false
    }
}

fn save(root: &Path, title: u64) -> PathBuf {
    let id = format!("{:08x}", title as u32);
    root.join("azahar/user/sdmc/Nintendo 3DS")
        .join("00000000000000000000000000000000")
        .join("00000000000000000000000000000000")
        .join("title/00040000")
        .join(id)
        .join("data/00000001/main")
}

fn mapped<const N: usize>(core: &mut Nintendo3Ds, at: u32) -> [u8; N] {
    assert!(core.is_mapped(at, N), "unmapped: {at:#010X} size {N}");
    let mut bytes = [0; N];
    Emulator::read(core, at, &mut bytes);
    bytes
}

fn field(base: u32, offset: i32, size: u32) -> u32 {
    heap_field(base, offset, size)
        .unwrap_or_else(|| panic!("invalid heap field: {base:#010X} {offset:+} size {size}"))
}

fn pointer(core: &mut Nintendo3Ds, name: &str, at: u32) -> u32 {
    assert!(
        core.is_mapped(at, 4),
        "unmapped pointer location: {at:#010X}"
    );
    let value = u32::from_le_bytes(mapped(core, at));
    println!("{name}={value:#010X}");
    assert!(core.is_mapped(value, 4), "unmapped {name}: {value:#010X}");
    value
}

fn mapped_field(core: &Nintendo3Ds, base: u32, offset: i32, size: usize) -> u32 {
    let at = base
        .checked_add_signed(offset)
        .unwrap_or_else(|| panic!("invalid mapped field: {base:#010X} {offset:+}"));
    assert!(
        core.is_mapped(at, size),
        "unmapped field: {at:#010X} size {size}"
    );
    at
}

#[test]
fn gen6_camera_requires_the_owner_and_relocated_field_vtable() {
    for (title, global, stub, entry, slot, member, vtable) in [
        (
            OR_TITLE, 0x62F7C4, 0x19C354, 0x8EE38, 0x100, 0xAA0, 0x1075EC,
        ),
        (Y_TITLE, 0x5E9E90, 0x19AA50, 0x89A4C, 0xF0, 0xAB4, 0x105A8C),
    ] {
        let (gs, fm, owner, camera, dll) =
            (0x08001000u32, 0x08002000, 0x08003000, 0x14C01000, 0x920000);
        let mut words = std::collections::BTreeMap::<u32, u32>::from([
            (global, gs),
            (gs, 0),
            (gs + 0x48, fm),
            (fm, 0),
            (fm + slot, owner),
            (owner, 0),
            (owner + 0x14, gs),
            (owner + member, camera),
            (camera, dll + vtable),
            (stub, dll + entry),
            (dll, 0),
            (dll + entry, 0),
            (dll + vtable, 0),
        ]);
        let mut fields = [0f32; 31];
        fields[..3].copy_from_slice(&[441., 2., 2385.]);
        fields[26..29].copy_from_slice(&[0.524, 32., 2000.]);
        let probe = |words: &std::collections::BTreeMap<u32, u32>, len: usize| {
            gen6_camera(title, |at, size| {
                if at == camera + 0xBC {
                    assert_eq!(size, 0x7C);
                    let mut raw = fields.map(f32::to_le_bytes).as_flattened().to_vec();
                    raw.resize(len, 0);
                    return Some(raw);
                }
                assert_eq!(size, 4);
                Some(words.get(&at)?.to_le_bytes().to_vec())
            })
        };
        assert_eq!(probe(&words, 124).unwrap(), fields);
        assert!(probe(&words, 123).is_none());
        assert!(probe(&words, 125).is_none());
        words.insert(dll + vtable + 4, 0);
        words.insert(dll + entry + 4, 0);
        words.insert(camera + 2, dll + vtable);
        words.insert(0xFFFF_FFFC, 0);
        for at in [gs, fm, owner, dll, dll + entry, dll + vtable] {
            let value = words.remove(&at).unwrap();
            assert!(probe(&words, 124).is_none());
            words.insert(at, value);
        }
        for (at, bad) in [
            (owner + 0x14, fm),
            (camera, dll + vtable + 4),
            (stub, dll + entry + 4),
            (stub, 4),
            (owner + member, camera + 2),
            (global, 0xFFFF_FFFC),
        ] {
            let value = words.insert(at, bad).unwrap();
            assert!(probe(&words, 124).is_none());
            words.insert(at, value);
        }
    }
}

fn gen6_camera(
    title: u64,
    mut read: impl FnMut(u32, usize) -> Option<Vec<u8>>,
) -> Option<[f32; 31]> {
    let (global, stub, entry, slot, member, vtable) = match title {
        OR_TITLE => (0x62F7C4, 0x19C354, 0x8EE38, 0x100, 0xAA0, 0x1075EC),
        Y_TITLE => (0x5E9E90, 0x19AA50, 0x89A4C, 0xF0, 0xAB4, 0x105A8C),
        _ => return None,
    };
    let mut pointer = |at: u32| {
        let value = u32::from_le_bytes(read(at, 4)?.try_into().ok()?);
        if value == 0 || !value.is_multiple_of(4) || read(value, 4)?.len() != 4 {
            return None;
        }
        Some(value)
    };
    let gs = pointer(global)?;
    let fm = pointer(gs.checked_add(0x48)?)?;
    let owner = pointer(fm.checked_add(slot)?)?;
    let back = pointer(owner.checked_add(0x14)?)?;
    let camera = pointer(owner.checked_add(member)?)?;
    let actual = pointer(camera)?;
    let dll = pointer(stub)?.checked_sub(entry)?;
    println!(
        "GS={gs:#010X} FM={fm:#010X} owner={owner:#010X} back={back:#010X} \
         camera={camera:#010X} DllField={dll:#010X} vtable={actual:#010X}"
    );
    if back != gs
        || dll == 0
        || !dll.is_multiple_of(4096)
        || read(dll, 4)?.len() != 4
        || actual != dll.checked_add(vtable)?
    {
        return None;
    }
    camera.checked_add(0x137)?;
    let bytes = read(camera + 0xBC, 0x7C)?;
    let (words, []) = bytes.as_chunks::<4>() else {
        return None;
    };
    let words: &[[u8; 4]; 31] = words.try_into().ok()?;
    Some(words.map(f32::from_le_bytes))
}

#[test]
fn y_camera_probe_backs_out_of_post_continue_menus() {
    for pulse in 0..14 {
        let frame = 2_400 + pulse * 120;
        assert_eq!(probe_boot_keys(frame, "POKEMON Y"), key::B);
        assert_eq!(probe_boot_keys(frame + 7, "POKEMON Y"), key::B);
        assert_eq!(probe_boot_keys(frame + 8, "POKEMON Y"), 0);
    }
}

fn probe_gen6_movement(core: &mut Nintendo3Ds, reader: &Reader, key: &str) {
    let title = core.title_id();
    let ready = (0..5_400).find(|&frame| {
        core.run_frame(probe_boot_keys(frame, key));
        assert!(!core.is_stopped(), "{key}: stopped at frame {frame}");
        frame >= 2_400 && frame % 15 == 0 && reader.spot(&mut Live(core)).is_some()
    });
    println!("{key} field frame={}", ready.expect("no overworld spot"));
    let mut idle = None;
    let mut previous_object: Option<Vec<u8>> = None;
    for (phase, x, frames) in [("idle", 0, 60), ("stick", i16::MAX, 18), ("release", 0, 60)] {
        core.set_circle_pad(x, 0);
        for _ in 0..frames {
            core.run_frame(0);
            assert!(!core.is_stopped(), "{key}: stopped during {phase}");
        }
        let mut memory = Live(core);
        let spot = reader.spot(&mut memory);
        let mut camera_at = None;
        let fields = gen6_camera(title, |at, size| {
            if size == 0x7C {
                camera_at = at.checked_sub(0xBC);
            }
            memory.read(&[(at, size)]).pop()?
        })
        .unwrap_or_else(|| panic!("{key} {phase}: invalid FieldStereoCamera chain"));
        let camera_at = camera_at.expect("camera data address");
        let object = [0x400, 0x300, 0x200, 0x180, 0x140, 0x138]
            .into_iter()
            .find_map(|size| memory.read(&[(camera_at, size)]).pop().flatten())
            .expect("mapped camera object");
        let vector = |at| {
            [
                f32::from_le_bytes(object[at..at + 4].try_into().unwrap()),
                f32::from_le_bytes(object[at + 4..at + 8].try_into().unwrap()),
                f32::from_le_bytes(object[at + 8..at + 12].try_into().unwrap()),
            ]
        };
        let vtable = u32::from_le_bytes(
            memory
                .read(&[(camera_at, 4)])
                .pop()
                .flatten()
                .unwrap()
                .try_into()
                .unwrap(),
        );
        let methods = [0x40, 0x20, 0x10, 4]
            .into_iter()
            .find_map(|size| memory.read(&[(vtable, size)]).pop().flatten())
            .unwrap();
        let methods: Vec<_> = methods
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .collect();
        let target = [fields[0], fields[1], fields[2]];
        let alternate = [fields[16], fields[17], fields[18]];
        let (fov, near, far) = (fields[26], fields[27], fields[28]);
        assert!(target.iter().chain(&alternate).all(|v| v.is_finite()));
        let (first, second) = *idle.get_or_insert((target, alternate));
        println!(
            "{key} {phase} spot={spot:?} vector+BC={target:?} changed={} \
             vector+FC={alternate:?} changed={} fov={fov} near={near} far={far} fields={fields:?}",
            target != first,
            alternate != second
        );
        println!(
            "{key} {phase} candidate vectors +210={:?} +21C={:?} +27C={:?}",
            vector(0x210),
            vector(0x21C),
            vector(0x27C)
        );
        println!("{key} {phase} camera vtable={vtable:#010X} methods={methods:?}");
        if let Some(previous) = &previous_object {
            for offset in (0..previous.len().min(object.len()).saturating_sub(3)).step_by(4) {
                let before: [u8; 4] = previous[offset..offset + 4].try_into().unwrap();
                let after: [u8; 4] = object[offset..offset + 4].try_into().unwrap();
                if before != after {
                    println!(
                        "{key} {phase} camera+{offset:#X}: {:#010X} ({}) -> {:#010X} ({})",
                        u32::from_le_bytes(before),
                        f32::from_le_bytes(before),
                        u32::from_le_bytes(after),
                        f32::from_le_bytes(after)
                    );
                }
            }
        }
        previous_object = Some(object);
    }
}

fn field_camera(core: &mut Nintendo3Ds, key: &str) {
    let global = match key {
        "POKEMON S" => 0x0067_206C,
        "POKEMON US" => 0x006A_3984,
        _ => panic!("unsupported camera probe: {key}"),
    };
    let manager = pointer(core, "GameManager", global);
    let field_proc = pointer(core, "Field", mapped_field(core, manager, 0x2C, 4));
    let cameras = pointer(
        core,
        "CameraManager",
        mapped_field(core, field_proc, 0xC0, 4),
    );
    let active = i32::from_le_bytes(mapped(core, mapped_field(core, cameras, 8, 4)));
    let active = if active == -1 {
        i32::from_le_bytes(mapped(core, mapped_field(core, cameras, 4, 4)))
    } else {
        active
    };
    assert!((0..3).contains(&active), "invalid camera index: {active}");
    let slot = pointer(
        core,
        "CameraSlot",
        mapped_field(core, cameras, 0x0C + active * 4, 4),
    );
    let base = pointer(core, "BaseCamera", mapped_field(core, slot, 8, 4));
    let replacement = u32::from_le_bytes(mapped(core, mapped_field(core, slot, 0x0C, 4)));
    println!("camera replacement={replacement:#010X}");
    if replacement != 0 {
        assert!(
            core.is_mapped(replacement, 0x14),
            "unmapped camera replacement"
        );
        println!(
            "camera replacement raw={:02X?}",
            mapped::<0x14>(core, replacement)
        );
    }
    assert!(core.is_mapped(base, 0x14), "unmapped BaseCamera");
    let camera_at = mapped_field(core, base, 0x68, 0x50);
    let camera = mapped::<0x50>(core, camera_at);
    let fields: Vec<f32> = camera[8..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    println!(
        "BaseCamera mode={} kind={} fields={fields:?}",
        camera[0], camera[1]
    );
    assert!(
        View::read(&mut Live(core), key).is_some(),
        "camera reader rejected {key}"
    );
}

fn probe_field_camera(title: u64, key: &str, file: &str) {
    let root = Path::new(ROOT);
    let rom = root.join("roms").join(file);
    let save_path = save(root, title);
    let saved = std::fs::read(&save_path).unwrap();
    let sandbox = TempDir::new_in(root).unwrap();
    let options = Options {
        gpu: false,
        ..Options::new(sandbox.path())
    };
    let mut core = match title {
        OR_TITLE => native::open(&rom, options, &native::ORAS_RUBY).unwrap(),
        Y_TITLE => Nintendo3Ds::open(&rom, options).unwrap(),
        _ => native::open_avatar(&rom, options).unwrap(),
    };
    assert_eq!(core.title_id(), title);
    let format: [u8; 16] = std::fs::read(save_path.parent().unwrap().with_extension("metadata"))
        .unwrap()
        .try_into()
        .unwrap();
    core.set_save_format(format).unwrap();
    core.load_save_data(&saved).unwrap();
    let game = Game::of(key).unwrap();
    let mut reader = Reader::default();
    assert!(reader.watch(Some(core.title_id()), 5.0).is_some());
    core.set_pictures(false);
    if matches!(title, OR_TITLE | Y_TITLE) {
        probe_gen6_movement(&mut core, &reader, key);
        drop(core);
        assert_eq!(std::fs::read(&save_path).unwrap(), saved);
        return;
    }
    let position = match key {
        "POKEMON S" => 0x006A_5014,
        "POKEMON US" => 0x006D_6014,
        _ => panic!("unsupported camera probe: {key}"),
    };
    for frame in 0..1_440 {
        let keys = if (600..608).contains(&frame) {
            key::START
        } else if (1_200..1_208).contains(&frame) {
            key::A
        } else {
            0
        };
        core.run_frame(keys);
        assert!(!core.is_stopped(), "{key}: stopped at frame {frame}");
        if frame % 120 == 119 && frame >= 599 {
            let spans = [
                (game.event - 0x20, 0x34),
                (game.zone, 2),
                (position, 12),
                (game.me + 5, 1),
            ];
            let mut memory = Live(&mut core);
            let raw = memory.read(&spans);
            println!(
                "{key} frame={frame} spot={:?} raw={raw:?}",
                reader.spot(&mut memory)
            );
        }
    }
    if key == "POKEMON US" {
        for frame in 0..240 {
            core.run_frame(if frame % 45 < 8 { key::A } else { 0 });
            if reader.spot(&mut Live(&mut core)).is_some() {
                break;
            }
        }
    }
    field_camera(&mut core, key);
    dump_frame(&mut core, &root.join("ctr_camera_field_s.png"));
    let before = reader.spot(&mut Live(&mut core)).unwrap();
    for frame in 0..600 {
        core.run_frame(if frame % 30 < 8 { key::A } else { 0 });
    }
    let ready = reader.spot(&mut Live(&mut core));
    println!("after dialogue input spot={ready:?}");
    core.set_circle_pad(0, -i16::MAX);
    for _ in 0..60 {
        core.run_frame(0);
    }
    core.set_circle_pad(0, 0);
    for _ in 0..60 {
        core.run_frame(0);
    }
    let after = reader.spot(&mut Live(&mut core));
    println!("movement before={before:?} after={after:?}");
    dump_frame(&mut core, &root.join("ctr_camera_field_s_moved.png"));
    drop(core);
    assert_eq!(std::fs::read(&save_path).unwrap(), saved);
}

#[derive(Default)]
struct TableProbe {
    zones: Vec<u16>,
    previous: Vec<(u32, u16)>,
}

impl TableProbe {
    fn sample(&mut self, core: &mut Nintendo3Ds, frame: u32, zone: u16, fm: u32, mmm: u32) {
        let base = u32::from_le_bytes(mapped(core, field(mmm, 0x369C, 4)));
        let count = u16::from_le_bytes(mapped(core, field(mmm, 0x36A0, 2)));
        println!(
            "MMM frame={frame} zone={zone} FM={fm:#010X} MMM={mmm:#010X} +369C={base:#010X} +36A0={count}"
        );
        let size = table_size(base, count)
            .unwrap_or_else(|| panic!("MMM: invalid candidate base={base:#010X} count={count}"));
        assert!(
            core.is_mapped(base, size),
            "MMM: unmapped candidate base={base:#010X} size={size:#X}"
        );
        let mut rows = Vec::with_capacity(usize::from(count));
        for index in 0..u32::from(count) {
            let offset = index.checked_mul(CANDIDATE_STRIDE).unwrap();
            let row = base.checked_add(offset).unwrap();
            let a = u32::from_le_bytes(mapped(core, field(row, 4, 4)));
            let b = u16::from_le_bytes(mapped(core, field(row, 0xC, 2)));
            rows.push((a, b));
        }
        if self.zones.last() != Some(&zone) {
            self.zones.push(zone);
        }
        for (i, &(a, b)) in rows.iter().enumerate() {
            println!("MMM[{i}] +4={a:#010X} +C={b:#06X}");
        }
        if !self.previous.is_empty() {
            println!("MMM raw pairs identical={}", self.previous == rows);
        }
        self.previous = rows;
    }
}

#[derive(Default)]
struct OrTrace {
    table: Option<TableProbe>,
    previous: Option<(u32, Spot, u16)>,
    paired: bool,
    left: bool,
    opposite: bool,
}

impl OrTrace {
    fn record(&mut self, frame: u32, spot: Spot, raw: u16, input: &str) {
        println!(
            "RO frame={frame} input={input} zone={} xyz={:?} raw16(P+2)={raw:#06X}",
            spot.zone, spot.point
        );
        let Some((before, last, old)) = self.previous.replace((frame, spot, raw)) else {
            return;
        };
        if last.zone != spot.zone {
            self.left = false;
            self.opposite = false;
            println!(
                "RO transition frames {before}->{frame}: {} -> {}",
                last.zone, spot.zone
            );
        } else if last.point != spot.point {
            let delta: [f32; 3] = std::array::from_fn(|i| spot.point[i] - last.point[i]);
            println!(
                "RO same zone={} frames {before}->{frame}: xyz={:?} -> {:?} raw16(P+2)={old:#06X} -> {raw:#06X} delta={delta:?}",
                spot.zone, last.point, spot.point
            );
            self.paired = true;
            if input == "LEFT" && delta[0] < 0.0 {
                self.left = true;
            }
            if input == "RIGHT" && self.left && delta[0] > 0.0 {
                self.opposite = true;
            }
        }
    }
}

fn observe_or(
    core: &mut Nintendo3Ds,
    frame: u32,
    expected: Spot,
    table: Option<&mut TableProbe>,
) -> u16 {
    println!("RO frame={frame} reader={expected:?}");
    let gs = pointer(core, "GS", 0x0062_F7C4);
    let gm = pointer(core, "GM", field(gs, 0x1C, 4));
    let fm = pointer(core, "FM", field(gs, 0x48, 4));
    let mmm = pointer(core, "MMM", field(gm, 0x20, 4));
    let p = field(gm, 0x124, 4);
    assert_eq!(p, 0x08C6_A894, "unexpected P={p:#010X}");
    assert!(core.is_mapped(p, 4));
    let zone = u16::from_le_bytes(mapped(core, field(p, -0xE2, 2)));
    let xyz = mapped::<12>(core, field(p, -0xD4, 12));
    let point = std::array::from_fn(|i| f32::from_le_bytes(xyz[i * 4..][..4].try_into().unwrap()));
    let raw = u16::from_le_bytes(mapped(core, field(p, 2, 2)));
    println!("P={p:#010X}");
    assert_eq!(
        Spot {
            zone,
            point,
            is_girl: expected.is_girl
        },
        expected,
        "RO frame {frame}"
    );
    if let Some(probe) = table {
        probe.sample(core, frame, zone, fm, mmm);
    }
    raw
}

fn spot(
    core: &mut Nintendo3Ds,
    reader: &Reader,
    frame: u32,
    trace: &mut OrTrace,
    input: &str,
) -> Option<Spot> {
    let found = reader.spot(&mut Live(core))?;
    if core.title_id() == OR_TITLE {
        let raw = observe_or(core, frame, found, trace.table.as_mut());
        trace.record(frame, found, raw, input);
    }
    Some(found)
}

fn vertical_pulses(core: &mut Nintendo3Ds, reader: &Reader, mut frame: u32, trace: &mut OrTrace) {
    let (_, start, _) = trace.previous.expect("RO: missing RIGHT release");
    assert_eq!(start.zone, 14, "RO: unexpected zone before repositioning");
    for (keys, input, duration) in [
        (key::LEFT, "LEFT reposition", 60),
        (key::UP, "UP pulse", 18),
        (key::DOWN, "DOWN pulse", 18),
        (key::RIGHT, "RIGHT reposition", 18),
        (key::UP, "second UP pulse", 18),
        (key::DOWN, "second DOWN pulse", 18),
    ] {
        let (_, before, _) = trace.previous.unwrap();
        let mut resting = None;
        for elapsed in 1..=duration + 60 {
            core.run_frame(if elapsed <= duration { keys } else { 0 });
            frame += 1;
            assert!(!core.is_stopped(), "RO stopped at frame {frame}");
            assert_or_text_padding_empty(core, frame);
            if elapsed != duration && elapsed != duration + 48 && elapsed != duration + 60 {
                continue;
            }
            let state = format!("{input} held={duration} idle={}", elapsed - duration);
            let Some(found) = spot(core, reader, frame, trace, &state) else {
                if keys == key::RIGHT && elapsed == duration {
                    println!("RO: no spot at {frame} ({state}); waiting for release");
                    continue;
                }
                panic!("RO: no spot at {frame} ({state})");
            };
            if keys == key::RIGHT && found.zone != 14 {
                println!(
                    "RO: second comparison stopped at {frame}: zone {}",
                    found.zone
                );
                return;
            }
            assert_eq!(found.zone, 14, "RO: left zone 14 at {frame} ({state})");
            if elapsed > duration {
                if let Some(previous) = resting {
                    assert_eq!(found, previous, "RO: position not stable after {input}");
                    if keys == key::LEFT {
                        assert_eq!(found.point, [603.0, 20.0, 459.0], "RO: unexpected start");
                    } else if keys == key::RIGHT {
                        assert_ne!(found.point[0], before.point[0], "RO: no lateral movement");
                        assert_ne!(found.point[0], 603.0, "RO: same start for both sequences");
                    }
                }
                resting = Some(found);
            }
        }
    }
}

fn assert_or_text_padding_empty(core: &mut Nintendo3Ds, frame: u32) {
    assert!(
        core.is_mapped(OR_TEXT_PADDING, OR_TEXT_PADDING_SIZE),
        "RO .text padding is not mapped at frame {frame}"
    );
    let mut bytes = vec![0; OR_TEXT_PADDING_SIZE];
    Emulator::read(core, OR_TEXT_PADDING, &mut bytes);
    assert!(
        bytes.iter().all(|byte| *byte == 0),
        "RO .text padding changed while running at frame {frame}"
    );
}

fn dump_state(core: &mut Nintendo3Ds, game: &Game, frame: u32) {
    let position = match game.key {
        "POKEMON Y" => 0x08C6_7190,
        "POKEMON OR" => 0x08C6_A7C0,
        _ => return,
    };
    let raw = Live(core).read(&[(game.event - 0x20, 0x34), (game.zone, 2), (position, 12)]);
    let errors = core.take_errors();
    println!(
        "{frame}: stopped={} event/zone/point={raw:?} errors={errors:?}",
        core.is_stopped()
    );
}

fn dump_frame(core: &mut Nintendo3Ds, path: &Path) {
    core.set_pictures(true);
    core.run_frame(0);
    let frame = core.frame();
    let pixels: Vec<u8> = frame
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_le_bytes())
        .collect();
    let file = File::create(path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

fn verify(title: u64, key_name: &str, file: &str, table: Option<TableProbe>) {
    let root = Path::new(ROOT);
    assert!(root.is_dir(), "test sandbox is missing: {}", root.display());
    let rom = root.join("roms").join(file);
    if key_name == "POKEMON OR" {
        let mut beside = rom.as_os_str().to_owned();
        beside.push(".exefsdir");
        assert!(
            !PathBuf::from(beside).join("code.ips").exists(),
            "RO baseline ROM has an adjacent code.ips patch"
        );
    }
    let save_path = save(root, title);
    let saved = std::fs::read(&save_path).unwrap();
    let sandbox = TempDir::new_in(root).unwrap();
    let options = Options {
        gpu: false,
        ..Options::new(sandbox.path())
    };
    let mut core = if title == OR_TITLE {
        native::open(&rom, options, &native::ORAS_RUBY).unwrap()
    } else {
        Nintendo3Ds::open(&rom, options).unwrap()
    };
    assert_eq!(core.title_id(), title);
    let format: [u8; 16] = std::fs::read(save_path.parent().unwrap().with_extension("metadata"))
        .unwrap()
        .try_into()
        .unwrap();
    core.set_save_format(format).unwrap();
    core.load_save_data(&saved).unwrap();
    let game = Game::of(key_name).unwrap();
    let mut reader = Reader::default();
    assert!(reader.watch(Some(core.title_id()), 5.0).is_some());
    core.set_pictures(false);

    let check_padding = key_name == "POKEMON OR";
    let mut frame_number = 0;
    let mut trace = OrTrace {
        table,
        ..OrTrace::default()
    };
    let mut first = None;
    for frame in 0..5_400 {
        core.run_frame(boot_keys(frame));
        frame_number += 1;
        if check_padding {
            assert_or_text_padding_empty(&mut core, frame_number);
        }
        assert!(
            !core.is_stopped(),
            "{key_name}: emulator stopped at frame {frame}"
        );
        if frame >= 2_400 && frame % 15 == 0 {
            if let Some(found) = spot(&mut core, &reader, frame_number, &mut trace, "idle") {
                println!("{key_name}: first candidate spot at frame {frame}");
                first = Some(found);
                break;
            }
        }
        if frame % 300 == 0 {
            dump_state(&mut core, game, frame);
        }
    }
    let Some(first) = first else {
        let name = key_name.replace(' ', "_").to_lowercase();
        dump_frame(
            &mut core,
            &root.join(format!("ctr_spot_failure_{name}.png")),
        );
        panic!("{key_name}: no valid overworld spot within 5,400 frames");
    };
    println!(
        "{key_name} initial: zone={} point={:?}",
        first.zone, first.point
    );
    if matches!(key_name, "POKEMON S" | "POKEMON US") {
        field_camera(&mut core, key_name);
    }

    let mut moved = None;
    for (direction, input) in [
        (key::UP, "UP"),
        (key::DOWN, "DOWN"),
        (key::LEFT, "LEFT"),
        (key::RIGHT, "RIGHT"),
    ] {
        for _ in 0..60 {
            core.run_frame(direction);
            frame_number += 1;
            if check_padding {
                assert_or_text_padding_empty(&mut core, frame_number);
            }
        }
        println!(
            "{key_name} after direction {direction:#x}: {:?}",
            spot(&mut core, &reader, frame_number, &mut trace, input)
        );
        if title == OR_TITLE && matches!(direction, key::LEFT | key::RIGHT) {
            let mut resting = None;
            for elapsed in 1..=60 {
                core.run_frame(0);
                frame_number += 1;
                assert_or_text_padding_empty(&mut core, frame_number);
                assert!(!core.is_stopped(), "RO stopped at frame {frame_number}");
                if matches!(elapsed, 48 | 60) {
                    let state = format!("idle+{elapsed} after {input}");
                    let found = spot(&mut core, &reader, frame_number, &mut trace, &state)
                        .unwrap_or_else(|| panic!("RO: no spot at {frame_number} ({state})"));
                    if let Some(previous) = resting {
                        assert_eq!(found, previous, "RO: position not stable after {input}");
                    }
                    resting = Some(found);
                    if found != first {
                        moved.get_or_insert(found);
                    }
                }
            }
            continue;
        }
        for frame in 0..240 {
            core.run_frame(0);
            frame_number += 1;
            if check_padding {
                assert_or_text_padding_empty(&mut core, frame_number);
            }
            if frame % 12 == 0 {
                if let Some(found) = spot(&mut core, &reader, frame_number, &mut trace, "idle") {
                    if found.zone != first.zone || found.point != first.point {
                        moved.get_or_insert(found);
                        if title != OR_TITLE {
                            break;
                        }
                    }
                }
            }
        }
        if moved.is_some() && title != OR_TITLE {
            break;
        }
    }
    if title == OR_TITLE {
        assert!(
            trace.paired,
            "RO: no two distinct positions in one zone after four directions"
        );
        assert!(
            trace.opposite,
            "RO: no LEFT then RIGHT with opposite X deltas in the same zone"
        );
        vertical_pulses(&mut core, &reader, frame_number, &mut trace);
    }
    let moved = moved.unwrap_or_else(|| {
        dump_state(&mut core, game, 0);
        let name = key_name.replace(' ', "_").to_lowercase();
        dump_frame(
            &mut core,
            &root.join(format!("ctr_spot_move_failure_{name}.png")),
        );
        panic!("{key_name}: spot did not change after movement")
    });
    if title != OR_TITLE {
        println!(
            "{key_name} moved: zone={} point={:?} delta={:?}",
            moved.zone,
            moved.point,
            [
                moved.point[0] - first.point[0],
                moved.point[1] - first.point[1],
                moved.point[2] - first.point[2],
            ]
        );
    }
    drop(core);
    assert_eq!(std::fs::read(&save_path).unwrap(), saved);
    if let Some(probe) = trace.table {
        assert!(probe.zones.starts_with(&[14, 266, 14]), "{:?}", probe.zones);
    }
}

#[test]
#[ignore = "requires copied 3DS ROMs and copied saves in C:\\pkmn\\_3dstest\\exe2m\\ctr23"]
fn y_spot_tracks_a_real_game() {
    verify(Y_TITLE, "POKEMON Y", "Y.3ds", None);
}

#[test]
#[ignore = "requires copied 3DS ROMs and copied saves in C:\\pkmn\\_3dstest\\exe2m\\ctr23"]
fn or_spot_tracks_a_real_game() {
    verify(OR_TITLE, "POKEMON OR", "RO.3ds", None);
}

#[test]
#[ignore = "requires the copied RO ROM and save"]
fn field_or_camera_probe() {
    probe_field_camera(OR_TITLE, "POKEMON OR", "RO.3ds");
}

#[test]
#[ignore = "requires the copied Y ROM and save"]
fn field_y_camera_probe() {
    probe_field_camera(Y_TITLE, "POKEMON Y", "Y.3ds");
}

#[test]
#[ignore = "requires the copied S ROM and save"]
fn field_s_camera_probe() {
    probe_field_camera(0x0004_0000_0016_4800, "POKEMON S", "S.3ds");
}

#[test]
#[ignore = "requires the copied US ROM and save"]
fn field_us_camera_probe() {
    probe_field_camera(0x0004_0000_001B_5000, "POKEMON US", "US.3ds");
}

#[test]
#[ignore = "requires the copied RO ROM and save; reads candidate MMM fields"]
fn or_mmm_raw_samples_across_zones() {
    verify(
        OR_TITLE,
        "POKEMON OR",
        "RO.3ds",
        Some(TableProbe::default()),
    );
}
