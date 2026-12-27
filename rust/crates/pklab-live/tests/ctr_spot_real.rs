use pklab_emu::ctr::{Nintendo3Ds, Options};
use pklab_emu::{key, Emulator};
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

fn spot(core: &mut Nintendo3Ds, reader: &Reader) -> Option<Spot> {
    reader.spot(&mut Live(core))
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
    let mut event = [0; 0x34];
    let mut zone = [0; 2];
    let mut point = [0; 12];
    Emulator::read(core, game.event - 0x20, &mut event);
    Emulator::read(core, game.zone, &mut zone);
    let position = match game.key {
        "POKEMON Y" => 0x08C6_7190,
        "POKEMON OR" => 0x08C6_A7C0,
        _ => return,
    };
    Emulator::read(core, position, &mut point);
    let errors = core.take_errors();
    println!(
        "{frame}: stopped={} event={event:?} zone={zone:?} point={point:?} errors={errors:?}",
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

fn verify(title: u64, key_name: &str, file: &str) {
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
    let mut core = Nintendo3Ds::open(
        &rom,
        Options {
            gpu: false,
            ..Options::new(sandbox.path())
        },
    )
    .unwrap();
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
            if let Some(found) = spot(&mut core, &reader) {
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

    let mut moved = None;
    for direction in [key::UP, key::DOWN, key::LEFT, key::RIGHT] {
        for _ in 0..60 {
            core.run_frame(direction);
            frame_number += 1;
            if check_padding {
                assert_or_text_padding_empty(&mut core, frame_number);
            }
        }
        println!(
            "{key_name} after direction {direction:#x}: {:?}",
            spot(&mut core, &reader)
        );
        for frame in 0..240 {
            core.run_frame(0);
            frame_number += 1;
            if check_padding {
                assert_or_text_padding_empty(&mut core, frame_number);
            }
            if frame % 12 == 0 {
                if let Some(found) = spot(&mut core, &reader) {
                    if found.zone != first.zone || found.point != first.point {
                        moved = Some(found);
                        break;
                    }
                }
            }
        }
        if moved.is_some() {
            break;
        }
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
    drop(core);
    assert_eq!(std::fs::read(&save_path).unwrap(), saved);
}

#[test]
#[ignore = "requires copied 3DS ROMs and copied saves in C:\\pkmn\\_3dstest\\exe2m\\ctr23"]
fn y_spot_tracks_a_real_game() {
    verify(Y_TITLE, "POKEMON Y", "Y.3ds");
}

#[test]
#[ignore = "requires copied 3DS ROMs and copied saves in C:\\pkmn\\_3dstest\\exe2m\\ctr23"]
fn or_spot_tracks_a_real_game() {
    verify(OR_TITLE, "POKEMON OR", "RO.3ds");
}
