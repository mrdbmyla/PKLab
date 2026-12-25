use crate::bytes::{byte_list, four_moves, iv_word, pack16, sum16, Patch, View};
use crate::changes::Changes;
use crate::ctr::{empty_box_mon, Ctr};
use crate::data::{
    self, chosen_table, exp_for_level, moves_pp, RawName, SpeciesNames, SpeciesTable, FRIENDSHIP,
    GENDER, GROWTH,
};
use crate::edit::{chosen_ability, padded_gen2};
use crate::error::{Error, Result};
use crate::family::dex_max;
use crate::gen2::{self, shiny_dvs, Gen2, Stored};
use crate::gen4;
use crate::pid::ALL_SHINY;
use crate::pk::{
    decode_pk3, decode_pk45, decode_pk6, is_shiny, pk3_pack, pk3_unpack, pk45_pack, pk45_unpack,
    pk6_decrypt, pk6_sum_ok, Unpacked, PK3_BOX, PK45_BOX, PK6_BOX, PK6_PARTY,
};
use crate::save::{mon_size, Body, Save, Where};
use crate::text::{self, GEN2_NAME};
use pklab_data::pyrand::PyRandom;

const NO_TEMPLATE: &str = "aucun Pokémon lisible dans l'équipe pour servir de modèle";
const PARTY_PLACE: &str = "équipe : choisis un Pokémon à remplacer ou la première place libre";
const LAST_MON: &str = "impossible de retirer le dernier Pokémon de l'équipe";
const ALREADY_EMPTY: &str = "place déjà vide";
const UNREADABLE: &str = "fichier illisible (somme de contrôle fausse ou mauvaise génération)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Today {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Today {
    fn bytes(self) -> [u8; 3] {
        [self.year.rem_euclid(100) as u8, self.month, self.day]
    }
}

#[derive(Debug, Clone)]
pub struct NewMon {
    pub species: i64,
    pub level: i64,
    pub nature: i64,
    pub shiny: bool,
    pub moves: Vec<i64>,
    pub ivs: Option<Vec<i64>>,
    pub today: Today,
}

struct Recipe {
    species: u32,
    level: u32,
    nature: u8,
    moves: [u16; 4],
    exp: u32,
    ratio: u8,
}

impl Recipe {
    fn new(
        gen: u8,
        wanted: &NewMon,
        table: &SpeciesTable,
        max: u32,
    ) -> Result<(Self, data::Stats)> {
        let known = u32::try_from(wanted.species)
            .ok()
            .filter(|species| (1..=max).contains(species))
            .and_then(|species| table.get(&species).map(|stats| (species, *stats)));
        let Some((species, stats)) = known else {
            return Err(Error::value(format!(
                "espèce {} inconnue en {gen}G",
                wanted.species
            )));
        };
        let mut moves: Vec<i64> = wanted.moves.iter().copied().filter(|mv| *mv != 0).collect();
        if moves.is_empty() {
            moves.push(33);
        }
        moves.resize(4, 0);
        if gen == 2 {
            byte_list(&moves)?;
        }
        let level = wanted.level.clamp(1, 100) as u32;
        let recipe = Self {
            species,
            level,
            nature: wanted.nature.rem_euclid(25) as u8,
            moves: four_moves(&moves)?,
            exp: exp_for_level(stats[GROWTH], level),
            ratio: stats[GENDER],
        };
        Ok((recipe, stats))
    }

    fn is_female(&self, pid: u32) -> bool {
        self.ratio == 254 || (!matches!(self.ratio, 0 | 255) && pid & 0xFF < u32::from(self.ratio))
    }

    fn gender_bits(&self, pid: u32) -> u8 {
        match self.ratio {
            255 => 4,
            _ if self.is_female(pid) => 2,
            _ => 0,
        }
    }
}

fn chosen_ivs(ivs: &Option<Vec<i64>>, rng: &mut PyRandom) -> Result<u32> {
    match ivs {
        Some(ivs) if !ivs.is_empty() => iv_word(0, ivs),
        _ => {
            let ivs: Vec<i64> = (0..6).map(|_| rng.below(32) as i64).collect();
            iv_word(0, &ivs)
        }
    }
}

impl Save {
    pub fn export_mon(&self, place: Where) -> Result<Option<Vec<u8>>> {
        match &self.body {
            Body::Gen2(save) => {
                let mon = save.read(place)?;
                let species = mon.raw.byte(0)?;
                if !(1..=gen2::DEX_MAX).contains(&u32::from(species)) {
                    return Ok(None);
                }
                let mut out = vec![1, if mon.egg { gen2::EGG } else { species }, 0xFF];
                out.extend(&mon.raw);
                out.resize(3 + gen2::MON_PARTY, 0);
                out.extend(&mon.ot);
                out.extend(&mon.nick);
                Ok(Some(out))
            }
            Body::Ctr(save) => {
                let raw = save.read(place);
                let good = decode_pk6(&raw).is_some_and(|mon| !mon.is_bad());
                Ok(good.then(|| pk6_decrypt(&raw)))
            }
            Body::Gen3(save) => {
                let raw = save.read(place);
                if decode_pk3(&raw).is_none() {
                    return Ok(None);
                }
                let pk = pk3_unpack(raw.part(0, PK3_BOX))?;
                Ok(Some([pk.head, pk.parts.concat()].concat()))
            }
            Body::Gen4(_) | Body::Gen5(_) => {
                let raw = self.read_mon(place);
                let raw = raw.part(0, PK45_BOX);
                if decode_pk45(raw, self.gen()).is_none() {
                    return Ok(None);
                }
                let pk = pk45_unpack(raw)?;
                Ok(Some([pk.head, pk.parts.concat()].concat()))
            }
        }
    }

    pub fn import_mon(
        &mut self,
        place: Where,
        data: &[u8],
        table: Option<&SpeciesTable>,
    ) -> Result<()> {
        let raw = match &self.body {
            Body::Gen2(_) => {
                let mon = gen2_from_file(data)?;
                return self.place_gen2(place, mon, table);
            }
            Body::Ctr(save) => pk6_from_file(data, save.gen, save.dex_max)?,
            _ => box_mon_from_file(self.gen(), data)?,
        };
        self.place_mon(place, &raw, table)
    }

    pub fn place_mon(
        &mut self,
        place: Where,
        raw: &[u8],
        table: Option<&SpeciesTable>,
    ) -> Result<()> {
        let gen = self.gen();
        let Where::Party(slot) = place else {
            self.within(place)?;
            return match &mut self.body {
                Body::Ctr(save) => save.store(place, raw, None),
                _ => self.write_mon(place, raw),
            };
        };
        let count = self.party_count()?;
        if slot > count || slot >= 6 {
            return Err(Error::value(PARTY_PLACE));
        }
        if slot == count {
            self.set_party_count(count + 1)?;
        }
        match &mut self.body {
            Body::Ctr(save) => save.store(place, raw, Some(&[0; PK6_PARTY - PK6_BOX]))?,
            Body::Gen3(_) => self.write_mon(place, &[raw, &[0; 20]].concat())?,
            _ => {
                let mut pk = pk45_unpack(raw)?;
                pk.tail = vec![0; mon_size(gen, place) - PK45_BOX];
                self.write_mon(place, &pk45_pack(&pk)?)?;
            }
        }
        self.edit_mon(place, &Changes::recalculated(), table)
    }

    fn place_gen2(
        &mut self,
        place: Where,
        mon: Stored,
        table: Option<&SpeciesTable>,
    ) -> Result<()> {
        if !place.is_party() {
            self.within(place)?;
        }
        let Body::Gen2(save) = &mut self.body else {
            return Ok(());
        };
        let (base, cap) = save.count_at(place);
        let count = gen2_count(save, base, cap)?;
        let slot = gen2_index(place);
        if slot > count || slot >= cap {
            return Err(Error::value(
                "choisis un Pokémon à remplacer ou la première place libre",
            ));
        }
        if slot == count {
            save.raw.set(base, count as u8 + 1)?;
            save.raw.set(base + count + 2, 0xFF)?;
        }
        save.write(place, &mon)?;
        if place.is_party() {
            self.edit_mon(place, &Changes::recalculated(), table)?;
        }
        Ok(())
    }

    pub fn remove_mon(&mut self, place: Where) -> Result<()> {
        let gen = self.gen();
        if !place.is_party() {
            self.within(place)?;
        }
        if let Body::Gen2(save) = &mut self.body {
            return remove_gen2(save, place);
        }
        let Where::Party(slot) = place else {
            return match &mut self.body {
                Body::Ctr(save) => {
                    let empty = save.empty_slot()?;
                    save.write(place, &empty)
                }
                _ => self.write_mon(place, &vec![0; mon_size(gen, place)]),
            };
        };
        let count = self.party_count()?;
        if count <= 1 {
            return Err(Error::value(LAST_MON));
        }
        if slot >= count {
            return Err(Error::value(ALREADY_EMPTY));
        }
        let empty = match &self.body {
            Body::Ctr(_) => {
                let mut empty = empty_box_mon()?;
                empty.resize(PK6_PARTY, 0);
                empty
            }
            _ => vec![0; mon_size(gen, place)],
        };
        let kept: Vec<Vec<u8>> = (0..count.min(7))
            .filter(|other| *other != slot)
            .map(|other| self.read_mon(Where::Party(other)))
            .collect();
        self.set_party_count(count - 1)?;
        for other in 0..6 {
            let raw = kept.get(other as usize).unwrap_or(&empty);
            self.write_mon(Where::Party(other), raw)?;
        }
        Ok(())
    }

    fn template(&self) -> Result<Vec<u8>> {
        let gen = self.gen();
        let trainer = self.trainer()?;
        let size = mon_size(gen, Where::Box(0, 0));
        let mut good = Vec::new();
        for slot in 0..self.party().len() as u32 {
            let raw = self.read_mon(Where::Party(slot)).part(0, size).to_vec();
            let mon = if gen == 3 {
                decode_pk3(&raw)
            } else {
                decode_pk45(&raw, gen)
            };
            if let Some(mon) = mon.as_ref().and_then(|mon| mon.good()) {
                good.push((mon.tid == trainer.tid && mon.sid == trainer.sid, raw));
            }
        }
        let own = good.iter().position(|(own, _)| *own).unwrap_or(0);
        good.into_iter()
            .nth(own)
            .map(|(_, raw)| raw)
            .ok_or_else(|| Error::value(NO_TEMPLATE))
    }

    fn trainer_name_raw(&self) -> Vec<u8> {
        match &self.body {
            Body::Gen3(save) => save.section(0).part(0, 7).to_vec(),
            Body::Gen4(save) => {
                let at = save.general_at + gen4::trainer_at(save.family);
                save.raw.part(at, at + 16).to_vec()
            }
            Body::Gen5(save) => save.raw.part(0x19404, 0x19414).to_vec(),
            Body::Gen2(_) | Body::Ctr(_) => Vec::new(),
        }
    }

    pub fn create_mon(
        &mut self,
        place: Where,
        wanted: &NewMon,
        table: Option<&SpeciesTable>,
        names: Option<&SpeciesNames>,
        rng: &mut PyRandom,
    ) -> Result<()> {
        let gen = self.gen();
        let stats_table = chosen_table(gen, table);
        let given = u32::try_from(wanted.species)
            .ok()
            .and_then(|species| names?.get(&species));
        let own_name = |save: &Self| {
            let species = u32::try_from(wanted.species)
                .map_err(|_| Error::key(format!("'{}'", wanted.species)))?;
            save.species_name(species)
        };
        match &self.body {
            Body::Gen2(save) => {
                let name = match given {
                    Some(RawName::Bytes(name)) => name.clone(),
                    _ => text::encode_gen2(own_name(self)?),
                };
                let mon = new_gen2(save, wanted, stats_table, &name, rng)?;
                self.place_gen2(place, mon, table)
            }
            Body::Ctr(save) => {
                let name = own_name(self)?;
                let raw = new_pk6(save, wanted, stats_table, name, rng)?;
                self.place_mon(place, &raw, table)
            }
            _ => {
                let raw = self.new_pk345(wanted, stats_table, given, rng)?;
                self.place_mon(place, &raw, table)
            }
        }
    }

    fn new_pk345(
        &self,
        wanted: &NewMon,
        table: &SpeciesTable,
        name: Option<&RawName>,
        rng: &mut PyRandom,
    ) -> Result<Vec<u8>> {
        let gen = self.gen();
        let (recipe, stats) = Recipe::new(gen, wanted, table, dex_max(gen))?;
        let trainer = self.trainer()?;
        let iv_bits = chosen_ivs(&wanted.ivs, rng)?;
        let threshold = self.shiny_threshold;
        let shiny = wanted.shiny || threshold == ALL_SHINY;
        let ids = u32::from(trainer.tid ^ trainer.sid);
        let mut pid = 0;
        for _ in 0..1_000_000 {
            let low = rng.below(0x10000) as u32;
            let shiny_xor = if shiny {
                rng.below(u64::from(threshold.clamp(1, 8))) as u32
            } else {
                rng.range(i64::from(threshold), 0x10000) as u32
            };
            pid = (ids ^ low ^ shiny_xor) << 16 | low;
            if gen == 5 || pid % 25 == u32::from(recipe.nature) {
                break;
            }
        }
        let template = self.template()?;
        let owner = self.trainer_name_raw();
        let name = match name {
            Some(RawName::Bytes(name)) if gen == 3 => {
                let mut name = name.part(0, 10).to_vec();
                name.resize(10, 0xFF);
                name
            }
            Some(RawName::Codes(name)) if gen != 3 => text::encode_codes(name),
            _ => text::encode_name(gen, self.species_name(recipe.species)?),
        };
        if gen == 3 {
            let mut pk = pk3_unpack(&template)?;
            pk.tail.clear();
            pk.head.put32(0, pid)?;
            pk.head.put16(4, trainer.tid)?;
            pk.head.put16(6, trainer.sid)?;
            pk.head.store(8, &name)?;
            pk.head.set(19, 2)?;
            pk.head.store(20, &owner)?;
            pk.head.set(27, 0)?;
            let slot = if stats[10] != 0 {
                rng.below(2) as u32
            } else {
                0
            };
            let [growth, attacks, effort, misc] = &mut pk.parts;
            *growth = vec![0; 12];
            growth.put16(0, data::gen3_internal(i64::from(recipe.species))?)?;
            growth.put32(4, recipe.exp)?;
            growth.set(9, stats[FRIENDSHIP])?;
            *attacks = pack16(&recipe.moves);
            attacks.extend(moves_pp(3, &recipe.moves));
            *effort = vec![0; 12];
            let origins = misc.le16(2)? & !0x7F | recipe.level as u16;
            misc.set(0, 0)?;
            misc.put16(2, origins)?;
            misc.put32(4, iv_bits | slot << 31)?;
            misc.put32(8, 0)?;
            return pk3_pack(&pk);
        }
        let mut pk = pk45_unpack(&template)?;
        pk.tail.clear();
        pk.head.put32(0, pid)?;
        let slot = if gen == 5 { pid >> 16 & 1 } else { pid & 1 };
        let [a, b, c, d] = &mut pk.parts;
        let language = a.byte(15)?;
        *a = vec![0; 32];
        a.put16(0, recipe.species as u16)?;
        a.put16(4, trainer.tid)?;
        a.put16(6, trainer.sid)?;
        a.put32(8, recipe.exp)?;
        a.set(12, stats[FRIENDSHIP])?;
        a.set(13, chosen_ability(&stats, slot as usize))?;
        a.set(15, language)?;
        let kept = b.part(0x1B, 32).to_vec();
        *b = pack16(&recipe.moves);
        b.extend(moves_pp(gen, &recipe.moves));
        b.resize(0x1B, 0);
        b.put32(16, iv_bits)?;
        b.set(0x18, recipe.gender_bits(pid))?;
        if gen == 5 {
            b.set(0x19, recipe.nature)?;
        }
        b.extend(kept);
        let origin = c.byte(0x17)?;
        *c = name;
        c.resize(32, 0);
        c.set(0x17, origin)?;
        d.store(0, &owner)?;
        d.store(0x13, &wanted.today.bytes())?;
        d.set(0x1A, 0)?;
        let met = d.byte(0x1C)? & 0x80 | recipe.level as u8;
        d.set(0x1C, met)?;
        pk45_pack(&pk)
    }
}

fn box_mon_from_file(gen: u8, data: &[u8]) -> Result<Vec<u8>> {
    let size = mon_size(gen, Where::Box(0, 0));
    if data.len() != size && data.len() != mon_size(gen, Where::Party(0)) {
        return Err(Error::value(format!(
            "fichier de {} octets : pas un Pokémon {gen}G",
            data.len()
        )));
    }
    let data = data.part(0, size);
    let (head, check, part) = if gen == 3 {
        (0x20, 0x1C, 12)
    } else {
        (8, 6, 32)
    };
    let plain = data.le16(check)? == sum16(data.part(head, head + 4 * part));
    let raw = if plain && data.le16(head)? != 0 {
        let pk = Unpacked {
            head: data.part(0, head).to_vec(),
            parts: [0, 1, 2, 3].map(|k| data.part(head + part * k, head + part * (k + 1)).to_vec()),
            tail: Vec::new(),
        };
        if gen == 3 {
            pk3_pack(&pk)?
        } else {
            pk45_pack(&pk)?
        }
    } else {
        data.to_vec()
    };
    let mon = if gen == 3 {
        decode_pk3(&raw)
    } else {
        decode_pk45(&raw, gen)
    };
    let mon = mon.as_ref().and_then(|mon| mon.good());
    let mon = mon.ok_or_else(|| Error::value(UNREADABLE))?;
    let species = mon.species.ok_or_else(crate::check::unknown_species)?;
    if !(1..=dex_max(gen)).contains(&species) {
        return Err(Error::value(format!("espèce {species} inconnue en {gen}G")));
    }
    Ok(raw)
}

pub fn pk6_from_file(data: &[u8], gen: u8, max: u32) -> Result<Vec<u8>> {
    if data.len() != PK6_BOX && data.len() != PK6_PARTY {
        return Err(Error::value(format!(
            "fichier de {} octets : pas un Pokémon {gen}G (.pk{gen})",
            data.len()
        )));
    }
    let data = data.part(0, PK6_BOX);
    let pk = if pk6_sum_ok(data) && data.le16(8)? != 0 {
        data.to_vec()
    } else {
        pk6_decrypt(data)
    };
    if !pk6_sum_ok(&pk) {
        return Err(Error::value(UNREADABLE));
    }
    let species = u32::from(pk.le16(8)?);
    if !(1..=max).contains(&species) {
        return Err(Error::value(format!("espèce {species} inconnue en {gen}G")));
    }
    Ok(pk)
}

pub fn gen2_from_file(data: &[u8]) -> Result<Stored> {
    let mut mon = match data.len() {
        73 if data.peek8(0) == 1 && data.peek8(2) == 0xFF => Stored {
            raw: data.part(3, 51).to_vec(),
            ot: data.part(51, 62).to_vec(),
            nick: data.part(62, 73).to_vec(),
            egg: data.peek8(1) == gen2::EGG,
        },
        gen2::MON_BOX | gen2::MON_PARTY => Stored {
            raw: data.to_vec(),
            ot: text::encode_gen2("PKLAB"),
            nick: text::encode_gen2("POKEMON"),
            egg: false,
        },
        len => {
            return Err(Error::value(format!(
                "fichier de {len} octets : pas un Pokémon 2G (.pk2)"
            )))
        }
    };
    mon.raw.resize(gen2::MON_PARTY, 0);
    let species = mon.raw.peek8(0);
    if !(1..=gen2::DEX_MAX).contains(&u32::from(species)) {
        return Err(Error::value(format!("espèce {species} inconnue en 2G")));
    }
    Ok(mon)
}

fn gen2_index(place: Where) -> usize {
    match place {
        Where::Party(slot) | Where::Box(_, slot) => slot as usize,
    }
}

fn gen2_count(save: &Gen2, base: usize, cap: usize) -> Result<usize> {
    let count = usize::from(save.raw.byte(base)?);
    Ok(if count <= cap { count } else { 0 })
}

fn remove_gen2(save: &mut Gen2, place: Where) -> Result<()> {
    let (base, cap) = save.count_at(place);
    let count = gen2_count(save, base, cap)?;
    let slot = gen2_index(place);
    if place.is_party() && count <= 1 {
        return Err(Error::value(LAST_MON));
    }
    if slot >= count {
        return Err(Error::value(ALREADY_EMPTY));
    }
    let at = |other: usize| match place {
        Where::Party(_) => Where::Party(other as u32),
        Where::Box(b, _) => Where::Box(b, other as u32),
    };
    let kept: Vec<Stored> = (0..count)
        .filter(|other| *other != slot)
        .map(|other| save.read(at(other)))
        .collect::<Result<_>>()?;
    for other in 0..cap {
        match kept.get(other) {
            Some(mon) => save.write(at(other), mon)?,
            None => save.clear(at(other), if other == kept.len() { 0xFF } else { 0 })?,
        }
    }
    save.raw.set(base, kept.len() as u8)
}

fn new_gen2(
    save: &Gen2,
    wanted: &NewMon,
    table: &SpeciesTable,
    name: &[u8],
    rng: &mut PyRandom,
) -> Result<Stored> {
    let (recipe, _) = Recipe::new(2, wanted, table, gen2::DEX_MAX)?;
    let dvs = match &wanted.ivs {
        Some(ivs) if !ivs.is_empty() => {
            let &[a, b, c, d, ..] = ivs.as_slice() else {
                return Err(Error::index("list index out of range"));
            };
            [a, b, c, d].map(|iv| (iv & 15) as u8)
        }
        _ if wanted.shiny => [*rng.choice(&[2, 3, 6, 7, 10, 11, 14, 15]), 10, 10, 10],
        _ => loop {
            let dvs = [0; 4].map(|_: u8| rng.below(16) as u8);
            if !shiny_dvs(dvs) {
                break dvs;
            }
        },
    };
    let mut raw = vec![0; gen2::MON_PARTY];
    raw.set(0, recipe.species as u8)?;
    for (slot, number) in recipe.moves.into_iter().enumerate() {
        let number =
            u8::try_from(number).map_err(|_| Error::value("bytes must be in range(0, 256)"))?;
        raw.set(2 + slot, number)?;
    }
    raw.put_be16(6, save.trainer().tid)?;
    let [_, high, middle, low] = recipe.exp.to_be_bytes();
    raw.store(8, &[high, middle, low])?;
    raw.store(21, &[dvs[0] << 4 | dvs[1], dvs[2] << 4 | dvs[3]])?;
    raw.store(23, &moves_pp(2, &recipe.moves))?;
    raw.set(27, 70)?;
    raw.set(31, recipe.level as u8)?;
    let at = save.at(save.layout().name);
    Ok(Stored {
        raw,
        ot: save.raw.part(at, at + GEN2_NAME).to_vec(),
        nick: if name.is_empty() {
            text::encode_gen2(&recipe.species.to_string())
        } else {
            padded_gen2(name)
        },
        egg: false,
    })
}

fn new_pk6(
    save: &Ctr,
    wanted: &NewMon,
    table: &SpeciesTable,
    name: &str,
    rng: &mut PyRandom,
) -> Result<Vec<u8>> {
    let (recipe, stats) = Recipe::new(save.gen, wanted, table, save.dex_max)?;
    let trainer = save.trainer()?;
    let iv_bits = chosen_ivs(&wanted.ivs, rng)?;
    let ids = u32::from(trainer.tid ^ trainer.sid);
    let pid = loop {
        let low = rng.below(0x10000) as u32;
        let high = if wanted.shiny {
            ids ^ low ^ rng.below(16) as u32
        } else {
            rng.below(0x10000) as u32
        };
        let pid = high << 16 | low;
        if is_shiny(trainer.tid, trainer.sid, pid, 16) == wanted.shiny {
            break pid;
        }
    };
    let template = save.template()?;
    let mut pk = vec![0; PK6_BOX];
    pk.put32(0, rng.range(1, 1 << 32) as u32)?;
    pk.put16(8, recipe.species as u16)?;
    pk.put16(0x0C, trainer.tid)?;
    pk.put16(0x0E, trainer.sid)?;
    pk.put32(0x10, recipe.exp)?;
    let slot = if stats[10] != 0 && stats[10] != stats[9] {
        rng.below(2) as usize
    } else {
        0
    };
    pk.set(0x14, chosen_ability(&stats, slot))?;
    pk.set(0x15, 1 << slot)?;
    pk.put32(0x18, pid)?;
    pk.set(0x1C, recipe.nature)?;
    pk.set(0x1D, recipe.gender_bits(pid))?;
    pk.store(0x40, &text::encode_gen6(name))?;
    pk.store(0x5A, &pack16(&recipe.moves))?;
    pk.store(0x62, &moves_pp(save.gen, &recipe.moves))?;
    pk.store(0x6A, &pack16(&recipe.moves))?;
    pk.put32(0x74, iv_bits)?;
    pk.store(0x94, template.part(0x94, 0xA2))?;
    pk.store(0xB0, template.part(0xB0, 0xCA))?;
    pk.set(0xCA, stats[FRIENDSHIP])?;
    pk.store(0xD4, &wanted.today.bytes())?;
    pk.put16(0xDA, template.le16(0xDA)?)?;
    pk.set(0xDC, 4)?;
    pk.set(0xDD, template.byte(0xDD)? & 0x80 | recipe.level as u8)?;
    pk.set(
        0xDF,
        match template.byte(0xDF)? {
            0 => save.version,
            version => version,
        },
    )?;
    pk.store(0xE0, template.part(0xE0, 0xE4))?;
    Ok(pk)
}
