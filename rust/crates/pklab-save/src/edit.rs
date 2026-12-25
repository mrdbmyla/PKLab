use crate::bytes::{
    byte_list, fit16, fit8, four_moves, iv_word, pack16, splice, split_ivs, words, Patch, View,
};
use crate::changes::Changes;
use crate::ctr::Ctr;
use crate::data::{
    self, chosen_table, exp_for_level, level_for_exp, RawName, SpeciesNames, SpeciesTable, Stats,
    TradeRules, GROWTH,
};
use crate::error::{Error, Result};
use crate::gen2::{self, dvs, shiny_dvs, Gen2, Stored};
use crate::pid::{new_pid, pid_with_shiny, PidRequest};
use crate::pk::{
    decode_pk3, decode_pk45, is_shiny, pk3_pack, pk3_unpack, pk45_pack, pk45_unpack, pk6_sum_ok,
};
use crate::save::{Body, Save, Where};
use crate::text::{self, GEN2_END, GEN2_NAME};

const EMPTY_PLACE: &str = "place vide ou Pokémon abîmé";

fn missing_species(species: Option<u32>) -> Error {
    let species = species.map_or("None".to_string(), |species| species.to_string());
    Error::value(format!(
        "données de l'espèce {species} absentes : niveau non modifiable"
    ))
}

struct Growth<'a> {
    old: &'a Stats,
    new: &'a Stats,
    changed: bool,
}

impl<'a> Growth<'a> {
    fn find(table: &'a SpeciesTable, old: Option<u32>, new: Option<u32>) -> Option<Self> {
        Some(Self {
            old: table.get(&old?)?,
            new: table.get(&new?)?,
            changed: old != new,
        })
    }

    fn level(&self, changes: &Changes, stored: u8, exp: u32) -> u32 {
        changes.wanted_level().unwrap_or(match stored {
            0 => level_for_exp(self.old[GROWTH], exp),
            level => u32::from(level),
        })
    }

    fn resets_exp(&self, changes: &Changes) -> bool {
        let curve = self.changed && self.old[GROWTH] != self.new[GROWTH];
        changes.level.is_some() || (self.changed && (curve || !changes.trade_evolution))
    }
}

fn new_hp(hp: u16, hp_max: u16, full: i64, recalc: bool) -> i64 {
    if recalc {
        full
    } else if hp == 0 {
        0
    } else {
        full.min(i64::from(hp) + full - i64::from(hp_max)).max(1)
    }
}

fn stat_words(hp: i64, stats: &[i64; 6]) -> Result<Vec<u16>> {
    std::iter::once(&hp)
        .chain(stats)
        .map(|value| fit16(*value))
        .collect()
}

pub fn calc_stats(
    species: Option<u32>,
    base: &Stats,
    ivs: &[u8],
    evs: &[u8],
    level: u32,
    nature: u8,
) -> [i64; 6] {
    let level = i64::from(level);
    let (up, down) = (usize::from(nature / 5), usize::from(nature % 5));
    std::array::from_fn(|k| {
        let sum =
            2 * i64::from(base.peek8(k)) + i64::from(ivs.peek8(k)) + i64::from(evs.peek8(k) / 4);
        let value = sum * level / 100;
        match k {
            0 if species == Some(292) => 1,
            0 => value + level + 10,
            _ if up != down && k - 1 == up => (value + 5) * 110 / 100,
            _ if up != down && k - 1 == down => (value + 5) * 90 / 100,
            _ => value + 5,
        }
    })
}

fn calc_stats_gen2(base: &Stats, dvs: [u8; 4], effort: &[u16; 5], level: u32) -> [i64; 6] {
    let level = i64::from(level);
    let [atk, def, spe, spc] = dvs;
    let bonus = |k: usize| {
        let effort = effort.get(k).copied().unwrap_or(0);
        i64::from(
            (1..=255u32)
                .find(|root| root * root >= u32::from(effort))
                .unwrap_or(255),
        ) / 4
            * i64::from(effort > 0)
    };
    let value = |stat: usize, dv: u8, effort: usize| {
        ((i64::from(base.peek8(stat)) + i64::from(dv)) * 2 + bonus(effort)) * level / 100
    };
    [
        value(0, gen2::hp_dv(dvs), 0) + level + 10,
        value(1, atk, 1) + 5,
        value(2, def, 2) + 5,
        value(3, spe, 3) + 5,
        value(4, spc, 4) + 5,
        value(5, spc, 4) + 5,
    ]
}

impl Save {
    pub fn species_name(&self, species: u32) -> Result<&'static str> {
        data::species_name(self.gen(), self.family(), species)
    }

    pub fn edit_mon(
        &mut self,
        place: Where,
        changes: &Changes,
        table: Option<&SpeciesTable>,
    ) -> Result<()> {
        self.within(place)?;
        let gen = self.gen();
        let table = chosen_table(gen, table);
        let nickname = changes
            .nickname
            .as_deref()
            .map(|name| text::encode_nickname(gen, name))
            .transpose()?;
        let threshold = self.shiny_threshold;
        match &mut self.body {
            Body::Gen2(save) => edit_gen2(save, place, changes, nickname, table),
            Body::Ctr(save) => edit_ctr(save, place, changes, nickname, table),
            _ => {
                let raw = self.read_mon(place);
                let raw = if gen == 3 {
                    edit_pk3(&raw, place, changes, nickname, table, threshold)?
                } else {
                    edit_pk45(&raw, gen, place, changes, nickname, table, threshold)?
                };
                self.write_mon(place, &raw)
            }
        }
    }

    pub fn trade_evolve(
        &mut self,
        place: Where,
        (source, target): (u32, u32),
        changes: &Changes,
        rules: &TradeRules,
        table: &SpeciesTable,
        names: Option<&SpeciesNames>,
    ) -> Result<()> {
        let mon = match place {
            Where::Party(slot) if slot < 6 => self.party().into_iter().nth(slot as usize),
            Where::Party(_) => return Err(Error::value("Emplacement du Pokémon invalide")),
            Where::Box(b, slot) => Some(
                self.pc()
                    .0
                    .into_iter()
                    .nth(b as usize)
                    .and_then(|mons| mons.into_iter().nth(slot as usize))
                    .ok_or_else(|| Error::index("list index out of range"))?,
            ),
        };
        let held = match mon.flatten().as_ref().and_then(|mon| mon.good()) {
            Some(mon) if !mon.egg && mon.species == Some(source) && changes.species.is_none() => {
                changes.item.unwrap_or(i64::from(mon.item))
            }
            _ => {
                return Err(Error::value(
                    "Le Pokémon sélectionné ne peut plus évoluer depuis cet emplacement",
                ))
            }
        };
        let rule = rules
            .get(&source)
            .into_iter()
            .flatten()
            .find(|(to, item)| *to == target && (*item == 0 || i64::from(*item) == held));
        let Some((_, item)) =
            rule.filter(|_| table.contains_key(&source) && table.contains_key(&target))
        else {
            return Err(Error::value(
                "Évolution par échange indisponible : vérifie le Pokémon et son objet tenu",
            ));
        };
        let mut changes = changes.clone();
        changes.species = Some(i64::from(target));
        changes.trade_evolution = true;
        if *item != 0 {
            changes.item = Some(0);
        }
        match names.filter(|names| !names.is_empty()) {
            Some(names) => {
                if let (Some(old), Some(new)) = (names.get(&source), names.get(&target)) {
                    changes.trade_names = Some((old.clone(), new.clone()));
                }
            }
            None => {
                changes.trade_names_text = Some((
                    self.species_name(source)?.to_string(),
                    self.species_name(target)?.to_string(),
                ));
            }
        }
        self.edit_mon(place, &changes, Some(table))
    }
}

fn set_moves(
    gen: u8,
    moves: &mut [u8],
    changes: &Changes,
    mut reset: impl FnMut(&mut [u8], usize) -> Result<()>,
) -> Result<()> {
    let Some(wanted) = &changes.moves else {
        return Ok(());
    };
    let wanted = four_moves(wanted)?;
    let old: Vec<u16> = words(moves.part(0, 8)).collect();
    moves.store(0, &pack16(&wanted))?;
    for (slot, (new, old)) in wanted.into_iter().zip(old).enumerate() {
        if new != old {
            moves.set(8 + slot, if new == 0 { 0 } else { data::move_pp(gen, new) })?;
            reset(moves, slot)?;
        }
    }
    Ok(())
}

struct Identity {
    pid: u32,
    tid: u16,
    sid: u16,
    species: Option<u32>,
    nature: u8,
}

fn wanted_nature(changes: &Changes, nature: u8) -> u8 {
    changes.nature.unwrap_or(i64::from(nature)).rem_euclid(25) as u8
}

fn chosen_pid(
    gen: u8,
    id: &Identity,
    nature: u8,
    changes: &Changes,
    threshold: u32,
) -> Result<u32> {
    let was_shiny = is_shiny(id.tid, id.sid, id.pid, threshold);
    if gen == 5 {
        return match changes.shiny {
            Some(shiny) => pid_with_shiny(id.tid, id.sid, id.pid, shiny, threshold),
            None => Ok(id.pid),
        };
    }
    if nature == id.nature && changes.shiny.is_none_or(|shiny| shiny == was_shiny) {
        return Ok(id.pid);
    }
    new_pid(&PidRequest {
        pid: id.pid,
        tid: id.tid,
        sid: id.sid,
        nature: u32::from(nature),
        species: id.species,
        shiny: changes.shiny,
        threshold,
    })
}

struct Party345<'a> {
    old: Option<u32>,
    new: Option<u32>,
    ivs: u32,
    evs: &'a [u8],
    nature: u8,
}

fn apply_level(
    exp_part: &mut [u8],
    exp_at: usize,
    tail: &mut [u8],
    place: Where,
    changes: &Changes,
    table: &SpeciesTable,
    mon: &Party345<'_>,
) -> Result<()> {
    let Some(growth) = Growth::find(table, mon.old, mon.new) else {
        return if changes.level.is_some() {
            Err(missing_species(mon.new))
        } else {
            Ok(())
        };
    };
    let party = place.is_party() && tail.len() >= 20;
    let stored = if party { tail.peek8(4) } else { 0 };
    let level = growth.level(changes, stored, exp_part.le32(exp_at)?);
    if growth.resets_exp(changes) {
        exp_part.put32(exp_at, exp_for_level(growth.new[GROWTH], level))?;
    }
    if party && (changes.touches_stats() || changes.nature.is_some()) {
        let ivs = split_ivs(mon.ivs);
        let stats = calc_stats(mon.new, growth.new, &ivs, mon.evs, level, mon.nature);
        let hp = new_hp(tail.le16(6)?, tail.le16(8)?, stats[0], changes.recalc);
        tail.set(4, level as u8)?;
        tail.store(6, &pack16(&stat_words(hp, &stats)?))?;
    }
    Ok(())
}

fn edit_pk3(
    raw: &[u8],
    place: Where,
    changes: &Changes,
    nickname: Option<Vec<u8>>,
    table: &SpeciesTable,
    threshold: u32,
) -> Result<Vec<u8>> {
    if changes.shiny.is_some() || changes.nickname.is_some() {
        let good = decode_pk3(raw).filter(|mon| mon.species().is_some() && !mon.is_bad());
        good.ok_or_else(|| Error::value(EMPTY_PLACE))?;
    }
    let mut pk = pk3_unpack(raw)?;
    let [growth, attacks, effort, misc] = &mut pk.parts;
    let old = data::gen3_national(growth.le16(0)?);
    if let Some(species) = changes.species {
        growth.put16(0, data::gen3_internal(species)?)?;
    }
    let renamed = if let Some(nickname) = nickname {
        Some(nickname)
    } else if let Some((RawName::Bytes(from), RawName::Bytes(to))) = &changes.trade_names {
        let current = text::first_part(pk.head.part(8, 18), 0xFF);
        (current == text::first_part(from, 0xFF).part(0, 10)).then(|| {
            let mut name = to.clone();
            name.resize(name.len().max(10), 0xFF);
            name.truncate(10);
            name
        })
    } else if let Some((from, to)) = &changes.trade_names_text {
        let current = text::gen3(pk.head.part(8, 18));
        (text::casefold(&current) == text::casefold(from)).then(|| text::encode_gen3(to))
    } else {
        None
    };
    if let Some(name) = renamed {
        pk.head.store(8, &name)?;
    }
    if let Some(item) = changes.item {
        growth.put16(2, fit16(item)?)?;
    }
    if let Some(friendship) = changes.friendship {
        growth.set(9, fit8(friendship)?)?;
    }
    set_moves(3, attacks, changes, |_, slot| {
        let ups = growth.byte(8)?;
        growth.set(8, ups & !(3 << (2 * slot)))
    })?;
    if let Some(evs) = &changes.evs {
        splice(effort, 0, 6, &byte_list(evs)?);
    }
    if let Some(ivs) = &changes.ivs {
        let word = iv_word(misc.le32(4)? & 0xC000_0000, ivs)?;
        misc.put32(4, word)?;
    }
    let new = data::gen3_national(growth.le16(0)?);
    let pid = pk.head.le32(0)?;
    let id = Identity {
        pid,
        tid: pk.head.le16(4)?,
        sid: pk.head.le16(6)?,
        species: new,
        nature: (pid % 25) as u8,
    };
    let nature = wanted_nature(changes, id.nature);
    pk.head
        .put32(0, chosen_pid(3, &id, nature, changes, threshold)?)?;
    let evs = effort.part(0, 6).to_vec();
    let mon = Party345 {
        old,
        new,
        ivs: misc.le32(4)?,
        evs: &evs,
        nature,
    };
    apply_level(growth, 4, &mut pk.tail, place, changes, table, &mon)?;
    pk3_pack(&pk)
}

fn traded_nickname(gen: u8, name: &[u8], changes: &Changes) -> Option<Vec<u8>> {
    if let Some((from, to)) = &changes.trade_names {
        let (RawName::Codes(from), RawName::Codes(to)) = (from, to) else {
            return None;
        };
        let kept = words(name).filter(|unit| !matches!(unit, 0 | 0xFFFF));
        kept.eq(from.iter().copied().take(10))
            .then(|| text::encode_codes(to))
    } else if let Some((from, to)) = &changes.trade_names_text {
        (text::casefold(&text::gen45(name, gen)) == text::casefold(from))
            .then(|| text::encode_name(gen, to))
    } else {
        None
    }
}

fn edit_pk45(
    raw: &[u8],
    gen: u8,
    place: Where,
    changes: &Changes,
    nickname: Option<Vec<u8>>,
    table: &SpeciesTable,
    threshold: u32,
) -> Result<Vec<u8>> {
    if changes.shiny.is_some() || changes.nickname.is_some() {
        let good = decode_pk45(raw, gen)
            .filter(|mon| !mon.is_bad() && mon.species().is_some_and(|species| species != 0));
        good.ok_or_else(|| Error::value(EMPTY_PLACE))?;
    }
    let mut pk = pk45_unpack(raw)?;
    let [a, b, c, _] = &mut pk.parts;
    let old = u32::from(a.le16(0)?);
    if let Some(species) = changes.species {
        a.put16(0, fit16(species)?)?;
    }
    let pid = pk.head.le32(0)?;
    if changes.trade_evolution {
        if b.byte(19)? & 0x80 == 0 {
            if let Some(name) = traded_nickname(gen, c.part(0, 22), changes) {
                c.store(0, &name)?;
            }
        }
        let slot = match gen {
            5 if b.byte(0x18)? & 1 == 1 => 2,
            5 => pid >> 16 & 1,
            _ => pid & 1,
        };
        let species = u32::from(a.le16(0)?);
        let stats = table.get(&species).ok_or_else(|| Error::key(species))?;
        a.set(13, chosen_ability(stats, slot as usize))?;
    }
    if let Some(nickname) = nickname {
        c.store(0, &nickname)?;
        let flags = b.byte(19)?;
        b.set(19, flags | 0x80)?;
    }
    if let Some(item) = changes.item {
        a.put16(2, fit16(item)?)?;
    }
    if let Some(friendship) = changes.friendship {
        a.set(12, fit8(friendship)?)?;
    }
    if let Some(evs) = &changes.evs {
        splice(a, 16, 22, &byte_list(evs)?);
    }
    set_moves(gen, b, changes, |b, slot| b.set(12 + slot, 0))?;
    if let Some(ivs) = &changes.ivs {
        let word = iv_word(b.le32(16)? & 0xC000_0000, ivs)?;
        b.put32(16, word)?;
    }
    let new = u32::from(a.le16(0)?);
    let id = Identity {
        pid,
        tid: a.le16(4)?,
        sid: a.le16(6)?,
        species: Some(new),
        nature: if gen == 5 {
            b.byte(0x19)?
        } else {
            (pid % 25) as u8
        },
    };
    let nature = wanted_nature(changes, id.nature);
    if gen == 5 {
        b.set(0x19, nature)?;
    }
    pk.head
        .put32(0, chosen_pid(gen, &id, nature, changes, threshold)?)?;
    let evs = a.part(16, 22).to_vec();
    let mon = Party345 {
        old: Some(old),
        new: Some(new),
        ivs: b.le32(16)?,
        evs: &evs,
        nature,
    };
    apply_level(a, 8, &mut pk.tail, place, changes, table, &mon)?;
    pk45_pack(&pk)
}

pub(crate) fn chosen_ability(stats: &Stats, slot: usize) -> u8 {
    match stats.peek8(9 + slot.min(2)) {
        0 => stats[9],
        ability => ability,
    }
}

fn edit_gen2(
    save: &mut Gen2,
    place: Where,
    changes: &Changes,
    nickname: Option<Vec<u8>>,
    table: &SpeciesTable,
) -> Result<()> {
    let Stored {
        mut raw,
        ot,
        mut nick,
        egg,
    } = save.read(place)?;
    let old = u32::from(raw.byte(0)?);
    if (changes.shiny.is_some() || changes.nickname.is_some())
        && !(1..=gen2::DEX_MAX).contains(&old)
    {
        return Err(Error::value(EMPTY_PLACE));
    }
    if let Some(species) = changes.species {
        if !(1..=i64::from(gen2::DEX_MAX)).contains(&species) {
            return Err(Error::value(format!("espèce {species} inconnue en 2G")));
        }
        raw.set(0, species as u8)?;
    }
    if let Some(item) = changes.item {
        raw.set(1, (item & 0xFF) as u8)?;
    }
    if let Some(moves) = &changes.moves {
        let wanted = moves.iter().copied().chain(std::iter::repeat(0)).take(4);
        for (slot, number) in wanted.enumerate() {
            if number != i64::from(raw.byte(2 + slot)?) {
                let number = fit8(number)?;
                raw.set(2 + slot, number)?;
                let pp = if number == 0 {
                    0
                } else {
                    data::move_pp(2, u16::from(number))
                };
                raw.set(23 + slot, pp)?;
            }
        }
    }
    if let Some(friendship) = changes.friendship {
        raw.set(27, friendship.clamp(0, 255) as u8)?;
    }
    if let Some(ivs) = &changes.ivs {
        let ivs: Vec<u8> = ivs.iter().map(|iv| (*iv).clamp(0, 15) as u8).collect();
        for (at, pair) in [(21, 0), (22, 2)] {
            let missing = || Error::index("list index out of range");
            let high = ivs.get(pair).ok_or_else(missing)?;
            let low = ivs.get(pair + 1).ok_or_else(missing)?;
            raw.set(at, high << 4 | low)?;
        }
    }
    match changes.shiny {
        Some(true) => {
            let attack = raw.byte(21)? >> 4;
            raw.set(21, (attack | 2) << 4 | 10)?;
            raw.set(22, 0xAA)?;
        }
        Some(false) if shiny_dvs(dvs(&raw)) => {
            let attack = raw.byte(21)? & 0xF0;
            raw.set(21, attack | 11)?;
        }
        _ => {}
    }
    if let Some(evs) = &changes.evs {
        if evs.len() < 5 {
            return Err(Error::new(
                crate::error::Kind::Struct,
                format!("pack_into expected 5 items for packing (got {})", evs.len()),
            ));
        }
        for (slot, ev) in evs.iter().take(5).enumerate() {
            raw.put_be16(11 + 2 * slot, (*ev).clamp(0, 65535) as u16)?;
        }
    }
    let new = u32::from(raw.byte(0)?);
    let exp = gen2::big24(raw.part(8, 11));
    if let Some(growth) = Growth::find(table, Some(old), Some(new)) {
        let level = growth.level(changes, raw.byte(31)?, exp);
        if growth.resets_exp(changes) {
            let [_, high, middle, low] = exp_for_level(growth.new[GROWTH], level).to_be_bytes();
            raw.store(8, &[high, middle, low])?;
        }
        raw.set(31, level as u8)?;
        if place.is_party() && (changes.touches_stats() || changes.shiny.is_some()) {
            let effort = std::array::from_fn(|slot| raw.peek_be16(11 + 2 * slot));
            let stats = calc_stats_gen2(growth.new, dvs(&raw), &effort, level);
            let hp = new_hp(raw.be16(34)?, raw.be16(36)?, stats[0], changes.recalc);
            for (slot, word) in stat_words(hp, &stats)?.into_iter().enumerate() {
                raw.put_be16(34 + 2 * slot, word)?;
            }
        }
    } else if changes.level.is_some() {
        return Err(missing_species(Some(new)));
    }
    if let Some(nickname) = nickname {
        nick = nickname;
    } else if let Some((RawName::Bytes(from), RawName::Bytes(to))) = &changes.trade_names {
        if text::first_part(&nick, GEN2_END) == text::first_part(from, GEN2_END) {
            nick = padded_gen2(to);
        }
    } else if let Some((from, to)) = &changes.trade_names_text {
        if text::casefold(&text::gen2(&nick)) == text::casefold(from) {
            nick = text::encode_gen2(to);
        }
    }
    save.write_edited(place, &Stored { raw, ot, nick, egg })
}

pub(crate) fn padded_gen2(name: &[u8]) -> Vec<u8> {
    let mut name = name.part(0, GEN2_NAME).to_vec();
    name.resize(GEN2_NAME, GEN2_END);
    name
}

fn edit_ctr(
    save: &mut Ctr,
    place: Where,
    changes: &Changes,
    nickname: Option<Vec<u8>>,
    table: &SpeciesTable,
) -> Result<()> {
    let (mut pk, mut stats) = save.unpack(place);
    if !pk6_sum_ok(&pk) || pk.le16(8)? == 0 {
        return Err(Error::value(EMPTY_PLACE));
    }
    let old = u32::from(pk.le16(8)?);
    if let Some(species) = changes.species {
        pk.put16(8, fit16(species)?)?;
    }
    let new = u32::from(pk.le16(8)?);
    if let Some(nickname) = nickname {
        pk.store(0x40, &nickname)?;
        let flags = pk.byte(0x77)?;
        pk.set(0x77, flags | 0x80)?;
    } else if let Some((from, to)) = &changes.trade_names_text {
        let current = text::gen6(pk.part(0x40, 0x5A));
        if pk.byte(0x77)? & 0x80 == 0 && text::casefold(&current) == text::casefold(from) {
            pk.store(0x40, &text::encode_gen6(to))?;
        }
    }
    if let Some(entry) = table.get(&new).filter(|_| new != old) {
        let slot = match pk.byte(0x15)? {
            2 => 1,
            4 => 2,
            _ => 0,
        };
        pk.set(0x14, chosen_ability(entry, slot))?;
    }
    if let Some(item) = changes.item {
        pk.put16(0x0A, fit16(item)?)?;
    }
    if let Some(friendship) = changes.friendship {
        let at = if pk.byte(0x93)? != 0 { 0xA2 } else { 0xCA };
        pk.set(at, friendship.clamp(0, 255) as u8)?;
    }
    if let Some(evs) = &changes.evs {
        let evs: Vec<u8> = evs.iter().map(|ev| (*ev).clamp(0, 252) as u8).collect();
        splice(&mut pk, 0x1E, 0x24, &evs);
    }
    if let Some(wanted) = &changes.moves {
        let wanted = four_moves(wanted)?;
        let known: Vec<u16> = words(pk.part(0x5A, 0x62)).collect();
        pk.store(0x5A, &pack16(&wanted))?;
        for (slot, (number, known)) in wanted.into_iter().zip(known).enumerate() {
            if number != known {
                let pp = if number == 0 {
                    0
                } else {
                    data::move_pp(save.gen, number)
                };
                pk.set(0x62 + slot, pp)?;
                pk.set(0x66 + slot, 0)?;
            }
        }
    }
    if let Some(ivs) = &changes.ivs {
        let word = iv_word(pk.le32(0x74)? & 0xC000_0000, ivs)?;
        pk.put32(0x74, word)?;
    }
    if let Some(nature) = changes.nature {
        pk.set(0x1C, nature.rem_euclid(25) as u8)?;
    }
    if let Some(shiny) = changes.shiny {
        let pid = pid_with_shiny(pk.le16(0x0C)?, pk.le16(0x0E)?, pk.le32(0x18)?, shiny, 16)?;
        pk.put32(0x18, pid)?;
    }
    if let Some(growth) = Growth::find(table, Some(old), Some(new)) {
        let stored = stats.as_ref().map_or(0, |stats| stats.peek8(4));
        let level = growth.level(changes, stored, pk.le32(0x10)?);
        if growth.resets_exp(changes) {
            pk.put32(0x10, exp_for_level(growth.new[GROWTH], level))?;
        }
        let touched = changes.touches_stats() || changes.nature.is_some();
        if let Some(stats) = stats.as_mut().filter(|_| touched) {
            let ivs = split_ivs(pk.le32(0x74)?);
            let full = calc_stats(
                Some(new),
                growth.new,
                &ivs,
                pk.part(0x1E, 0x24),
                level,
                pk.byte(0x1C)?,
            );
            let hp = new_hp(stats.le16(8)?, stats.le16(10)?, full[0], changes.recalc);
            stats.set(4, level as u8)?;
            stats.store(8, &pack16(&stat_words(hp, &full)?))?;
        }
    } else if changes.level.is_some() {
        return Err(missing_species(Some(new)));
    }
    save.store(place, &pk, stats.as_deref())
}
