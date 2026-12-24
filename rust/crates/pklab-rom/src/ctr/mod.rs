pub mod code;
pub mod data;
pub mod disk;
pub mod family;
pub mod fiche;
pub mod garc;
pub mod image;
pub mod items;
pub mod lz11;
pub mod moves;
pub mod names;
pub mod romfs;
pub mod save;
pub mod teams;
pub mod text;

use crate::base::{Base, Labels};
use crate::bytes::u32_at;
use crate::common::{
    randomize_evolutions, randomize_learnsets, randomize_moves, randomize_personal,
    tm_compat_after, EvoChange,
};
use crate::error::{refuse, Res};
use crate::game::Game;
use crate::opts::Opts;
use crate::report::{self, Output, Summary};
use crate::rom_finder::{base_tid, identify};
use crate::run::{Resources, Run};
use crate::{gen6, gen7};
use code::Record;
use data::CtrData;
use disk::Disk;
use family::Family;
use garc::Garc;
use pklab_data::pyrand::PyRandom;
use romfs::RomFs;
use serde_json::Value;
use std::cell::OnceCell;
use std::path::{Path, PathBuf};

pub struct Cart {
    pub disk: Disk,
    pub fs: RomFs,
    pub game: &'static str,
    pub family: Family,
    pub tid: u64,
    code: OnceCell<Vec<u8>>,
}

pub fn read_tid(head: &[u8]) -> Option<u64> {
    let at = match head.get(0x100..0x104)? {
        b"NCSD" => 0x108,
        b"NCCH" => 0x118,
        _ => return None,
    };
    let (low, high) = (u32_at(head, at).ok()?, u32_at(head, at + 4).ok()?);
    Some(u64::from(high) << 32 | u64::from(low))
}

impl Cart {
    pub fn load(disk: Disk) -> Res<Self> {
        let head = disk.read(0, 0x200)?;
        let game = match identify(&head) {
            Some(("azahar", game)) => game,
            _ => {
                return refuse(
                    "ROM 3DS : seuls X, Y, Rubis Oméga et Saphir Alpha sont pris en charge pour l'instant",
                )
            }
        };
        Ok(Self {
            fs: RomFs::open(&disk)?,
            disk,
            game,
            family: Family::of(game)?,
            tid: read_tid(&head).unwrap_or(0),
            code: OnceCell::new(),
        })
    }

    pub fn open(disk: Disk) -> Res<Self> {
        let cart = Self::load(disk)?;
        if base_tid(cart.tid) != cart.tid {
            return refuse("Choisis la ROM d'origine, pas une copie aléatoire");
        }
        Ok(cart)
    }

    pub fn code(&self) -> Res<&[u8]> {
        if let Some(code) = self.code.get() {
            return Ok(code);
        }
        let code = code::exefs_code(&self.disk)?;
        Ok(self.code.get_or_init(|| code))
    }

    pub fn garc(&self, name: &str) -> Res<Garc> {
        Garc::read(&self.disk, &self.fs, name)
    }

    pub fn place(&mut self, name: &str, mut data: Vec<u8>, may_grow: bool) -> Res<()> {
        let entry = self.fs.entry(name)?;
        if data.len() as u64 > entry.size {
            if !may_grow {
                return refuse(format!("Données trop grandes pour la ROM ({name})"));
            }
            return romfs::put(&mut self.disk, name, data).map(|_| ());
        }
        data.resize(entry.size as usize, 0);
        self.disk.write(entry.at, data);
        Ok(())
    }
}

pub fn rename(disk: &mut Disk, tid: u64) -> Res<()> {
    let head = disk.read(0, 0x200)?;
    let part = romfs::partition(&head)?;
    let mut places = vec![part + 0x108, part + 0x118];
    if head.get(0x100..0x104) == Some(b"NCSD") {
        places.push(0x108);
    }
    for at in places {
        disk.write(at, tid.to_le_bytes().to_vec());
    }
    Ok(())
}

pub struct Azahar<'a> {
    pub folder: &'a Path,
    pub used: &'a [u64],
}

impl Azahar<'_> {
    pub fn mods_dir(&self, tid: u64) -> PathBuf {
        let folder = self.folder.join("user/load/mods");
        folder.join(format!("{tid:016X}"))
    }

    pub fn save_dir(&self, tid: u64) -> PathBuf {
        let zeros = "0".repeat(32);
        let folder = self.folder.join("user/sdmc/Nintendo 3DS");
        let folder = folder.join(&zeros).join(&zeros).join("title");
        let folder = folder.join(format!("{:08x}", tid >> 32));
        folder.join(format!("{:08x}", tid & 0xFFFF_FFFF))
    }

    pub fn pick_tid(&self, base: u64) -> Res<u64> {
        let free = |tid: &u64| {
            !self.used.contains(tid)
                && !self.mods_dir(*tid).exists()
                && !self.save_dir(*tid).exists()
        };
        let tids = (0..128_u64).map(|k| base & 0xFFFF_FFFF_00FF_FFFF | 0x8000_0000 | k << 24);
        match tids.into_iter().find(free) {
            Some(tid) => Ok(tid),
            None => refuse("Trop de copies aléatoires de ce jeu : supprimes-en une"),
        }
    }
}

#[derive(Default)]
pub struct Made {
    pub evolutions: Vec<EvoChange>,
    pub labels: Option<Labels>,
    pub starters: Option<Vec<(u16, u16)>>,
    pub trainers: Vec<String>,
    pub gifts: Vec<String>,
    pub statics: Vec<String>,
    pub trades: Vec<String>,
    pub items: Vec<String>,
    pub wild: Vec<String>,
    pub ips: Vec<Record>,
}

pub fn core(d: &mut CtrData, cart: &Cart, run: &mut Run, made: &mut Made) -> Res<()> {
    if d.hm_count() == 0 {
        run.opts.set("fullHM", Value::Bool(false));
    }
    randomize_moves(d, run)?;
    randomize_personal(d, run)?;
    run.refresh_bst(d)?;
    made.evolutions = randomize_evolutions(d, run, None)?;
    randomize_learnsets(d, run)?;
    let six = d.family.is_gen6();
    let tms = run.opts.active("tmMoves");
    let tutors =
        crate::common::tutors_wanted(&run.opts) && matches!(d.family, Family::Oras | Family::Usum);
    let shops = six && run.opts.active("shops");
    let code = if tms || tutors || shops {
        cart.code()?
    } else {
        &[]
    };
    if tms {
        made.labels = moves::randomize_tms(d, code, run, &mut made.ips)?;
    }
    tm_compat_after(d, run, made.labels.as_ref())?;
    moves::randomize_tutors(d, code, run, made.labels.as_ref(), &mut made.ips)?;
    if six {
        made.ips
            .extend(items::randomize_shops(code, d.family, run)?);
    }
    Ok(())
}

pub fn native_tweaks(run: &mut Run) {
    if run.opts.on("runIndoors") || run.opts.on("startShoes") {
        run.note("Course : rien à changer en 6G/7G (course déjà autorisée en intérieur et disponible dès le début de l'aventure, non vérifié en jeu)");
    }
    if run.opts.on("fastText") {
        run.note("Texte rapide : rien à changer en 6G/7G (choisir « Vitesse du texte : Rapide » dans les options du jeu, non vérifié en jeu)");
    }
}

pub struct Plan {
    pub cart: Cart,
    pub tid: u64,
    pub ips: Vec<Record>,
    pub out: Output,
}

fn finish(cart: Cart, run: Run, d: &CtrData, made: Made, src: &Path, seed: i128) -> Res<Plan> {
    let mut fiche = fiche::first(run.base);
    fiche::evolutions(&mut fiche, run.base, d)?;
    fiche::update(&mut fiche, run.base, d, made.labels.as_ref())?;
    let evolutions: Vec<String> = made
        .evolutions
        .iter()
        .map(|change| report::evolution_line(&run, change))
        .collect();
    let parts = [
        ("Dresseurs importants", &made.trainers),
        ("Pokémon offerts", &made.gifts),
        ("Pokémon fixes", &made.statics),
        ("Échanges", &made.trades),
        ("Évolutions", &evolutions),
        ("Objets au sol", &made.items),
        ("Pokémon sauvages", &made.wild),
    ];
    let note = format!(
        "Identifiant de la copie : {:016X} (sauvegarde séparée)\n",
        cart.tid
    );
    let text = report::page(&run, src, cart.game, seed, &note, &parts);
    let named = |map: &Vec<(u16, u16)>| map.iter().map(|(_, n)| run.name(*n)).collect();
    Ok(Plan {
        tid: cart.tid,
        ips: made.ips,
        out: Output {
            rom: Vec::new(),
            fiche: Some(fiche),
            report: text,
            label: report::rom_label(&run.opts, &run),
            summary: Summary {
                seed,
                game: cart.game.to_string(),
                starters: made.starters.as_ref().map(named),
                changes: run.log,
            },
        },
        cart,
    })
}

pub fn plan(
    res: &Resources,
    src: &Path,
    disk: Disk,
    options: &Value,
    fiche: Option<Value>,
    azahar: &Azahar,
) -> Res<Plan> {
    let mut cart = Cart::open(disk)?;
    let opts = Opts::new(options, &[])?;
    let seed = opts.seed()?;
    let base = Base::new(fiche);
    let rng = PyRandom::from_text(&opts.seed_text(cart.game, seed));
    let mut made = Made::default();
    let (run, d) = if cart.family.is_gen6() {
        let mut g = gen6::rom::Rom6::read(&cart)?;
        let mut run = Run::new(res, &base, opts, rng, &g.d)?;
        gen6::randomize(&mut g, &mut cart, &mut run, &mut made)?;
        (run, g.d)
    } else {
        let mut g = gen7::rom::Rom7::read(&cart)?;
        let mut run = Run::new(res, &base, opts, rng, &g.d)?;
        gen7::randomize(&mut g, &mut cart, &mut run, &mut made)?;
        (run, g.d)
    };
    if cart.disk.edits().is_empty() && made.ips.is_empty() {
        return refuse("Aucun changement demandé");
    }
    let tid = azahar.pick_tid(cart.tid)?;
    rename(&mut cart.disk, tid)?;
    cart.tid = tid;
    finish(cart, run, &d, made, src, seed)
}
