use pklab_play::{Cartridge, Game, Hunt, Speed};
use std::path::Path;
use std::time::{Duration, Instant};

fn cartridge_part(save: &[u8]) -> &[u8] {
    let size = if save.len().is_power_of_two() {
        save.len()
    } else {
        save.len().next_power_of_two() / 2
    };
    &save[..size]
}

#[test]
#[ignore = "lit PKLAB_ROMS, un dossier de copies de ROMs et de sauvegardes"]
fn the_save_survives_a_hunt_on_real_cores() {
    let folder = std::env::var("PKLAB_ROMS").unwrap();
    let only = std::env::var("PKLAB_ONLY").unwrap_or_default();
    let mut bad = vec![];
    for entry in std::fs::read_dir(folder).unwrap() {
        let rom = entry.unwrap().path();
        let name = rom.file_stem().unwrap().to_string_lossy().into_owned();
        let kept_name = only.is_empty() || only.split(',').any(|one| one == name);
        if rom.extension().is_some_and(|kind| kind == "sav") || !kept_name {
            continue;
        }
        let alone = alone(&rom);
        for (label, reload, keep) in [
            ("garder", false, true),
            ("recommencer puis garder", true, true),
            ("quitter", false, false),
        ] {
            let done = one(&rom, &alone, reload, keep);
            println!("{name}, {label} : {done:?}");
            if done != Ok(()) {
                bad.push(name.clone());
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

fn alone(rom: &Path) -> Vec<u8> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    let before = std::fs::read(rom.with_extension("sav")).unwrap();
    std::fs::write(&path, &before).unwrap();
    let cartridge = Cartridge::open(rom, Path::new("consoles")).unwrap();
    let game = Game::start(&cartridge, Some(&path)).unwrap();
    game.set_speed(Speed::Unlimited);
    std::thread::sleep(Duration::from_secs(4));
    game.close().map_err(|lost| lost.error).unwrap();
    let after = std::fs::read(&path).unwrap();
    let pairs = cartridge_part(&before).iter().zip(cartridge_part(&after));
    let changed = pairs.enumerate().filter(|(_, (old, new))| old != new);
    let changed: Vec<String> = changed
        .map(|(at, (old, new))| format!("{at:X}:{old:02X}>{new:02X}"))
        .collect();
    if !changed.is_empty() {
        let shown = changed.get(..12).unwrap_or(&changed);
        println!(
            "{} seul écrit {} octets : {shown:?}",
            rom.display(),
            changed.len()
        );
    }
    after
}

fn one(rom: &Path, alone: &[u8], reload: bool, keep: bool) -> Result<(), String> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("jeu.sav");
    let before = std::fs::read(rom.with_extension("sav")).unwrap();
    std::fs::write(&path, &before).unwrap();
    let cartridge = Cartridge::open(rom, Path::new("consoles"))?;
    let game = Game::start(&cartridge, Some(&path))?;
    game.set_speed(Speed::Unlimited);
    std::thread::sleep(Duration::from_secs(2));
    game.set_speed(Speed::Times(1));
    let hunt = Hunt::start(game, &cartridge, 8, None).map_err(|(_, error)| error)?;
    let wait = || {
        let end = Instant::now() + Duration::from_secs(60);
        while hunt.status().loading {
            assert!(Instant::now() < end, "trop long");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    wait();
    if reload {
        hunt.reload();
        std::thread::sleep(Duration::from_millis(200));
        wait();
    }
    let dead = hunt
        .status()
        .board
        .slots
        .iter()
        .filter(|slot| slot.dead)
        .count();
    let held = std::fs::read(&path).unwrap();
    let game = if keep {
        hunt.keep(2)?;
        hunt.take_kept()
    } else {
        hunt.quit()
    };
    let game = game.ok_or("aucune partie rendue")?;
    std::thread::sleep(Duration::from_secs(2));
    game.close().map_err(|lost| lost.error)?;
    let after = std::fs::read(&path).unwrap();
    let old = std::fs::read(folder.path().join("jeu.sav.avant_shiny4_garde")).ok();
    println!("écrite {}, copie {}", after != held, old.is_some());
    if old != (keep && after != held).then_some(held) {
        return Err("copie de secours fausse".into());
    }
    if dead > 0 {
        return Err(format!("{dead} parties arrêtées"));
    }
    if cartridge_part(alone) != cartridge_part(&after) {
        return Err("sauvegarde changée".into());
    }
    Ok(())
}
