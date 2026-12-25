use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pklab_live::engine::species_name;
use pklab_save::data::{base_table, item_pockets_default, ItemPockets, SpeciesTable, TradeRules};
use pklab_save::family::dex_max;
use pklab_save::mon::{Decoded, Mon};
use pklab_save::pk::{
    decode_pk3, decode_pk45, decode_pk6, pk3_pack, pk45_pack, pk6_encrypt, Unpacked,
};
use pklab_save::place::{gen2_from_file, pk6_from_file};
use pklab_save::{bag, gen2, gen4, rom, Body, Changes, Family, Save, Where};
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::text::{hex, unhex};
use pklab_wire::value::{Dict, Value};

use crate::trade_files::{
    already_prepared, atomic, digest, evolved, free_box, good_mons, item_offer, kind_of, ledger,
    mon_offer, mon_value, money_name, money_offer, move_items, offered_raw, offers, path_stamp,
    place_of, real_path, refused, same_dict, slot_name, stamp, storage, Cache, Ledger, Names, Swap,
    Trade, TradeFiles, MAX_MONEY, PAIRED_TRADE,
};

const POCKETS: [&str; 5] = ["items", "med", "berries", "balls", "battle"];
const PAGES: u32 = 32;

pub type Edit = (u64, Vec<u8>, Vec<u8>);

pub trait LiveSave {
    fn snapshot(&self) -> Result<Vec<u8>>;
    fn changes(&self, before: &[u8], after: &[u8]) -> Result<Vec<Edit>>;
    fn read(&self, address: u64, length: usize) -> Result<Vec<u8>>;
    fn apply(&self, changes: &[Edit]) -> Result<()>;

    fn session(&self) -> Option<String> {
        None
    }
}

pub fn gen_of(game: &str) -> Option<u8> {
    Some(match game {
        "GOLD" | "SILVER" | "CRYSTAL" => 2,
        "RUBY" | "SAPPHIRE" | "EMERALD" | "FIRERED" | "LEAFGREEN" => 3,
        "POKEMON D" | "POKEMON P" | "POKEMON PL" | "POKEMON HG" | "POKEMON SS" => 4,
        "POKEMON B" | "POKEMON W" | "POKEMON B2" | "POKEMON W2" => 5,
        "POKEMON X" | "POKEMON Y" | "POKEMON OR" | "POKEMON AS" => 6,
        "POKEMON S" | "POKEMON M" | "POKEMON US" | "POKEMON UM" => 7,
        _ => return None,
    })
}

pub fn family_of(game: &str) -> Option<Family> {
    Some(match game {
        "POKEMON X" | "POKEMON Y" => Family::Xy,
        "POKEMON OR" | "POKEMON AS" => Family::Oras,
        "POKEMON S" | "POKEMON M" => Family::Sm,
        "POKEMON US" | "POKEMON UM" => Family::Usum,
        _ => return None,
    })
}

fn everstone(gen: u8) -> u16 {
    match gen {
        2 => 112,
        3 => 195,
        _ => 229,
    }
}

fn mon_size(gen: u8) -> usize {
    match gen {
        2 => 73,
        3 => 80,
        4 | 5 => 136,
        _ => 232,
    }
}

fn version_group(gen: u8, family: Option<Family>) -> u8 {
    match gen {
        2 => 4,
        3 => 6,
        4 => 9,
        5 => 14,
        6 if family == Some(Family::Xy) => 15,
        6 => 16,
        _ if family == Some(Family::Sm) => 17,
        _ => 18,
    }
}

pub fn open_save(data: &[u8], game: &str) -> Result<Save> {
    match Save::open(data, Some(game)) {
        Ok(save) if save.problems.is_empty() => Ok(save),
        _ => refuse("coop_trade_bad_save"),
    }
}

fn mon_name(species: u32, nickname: &str) -> String {
    if !nickname.is_empty() {
        return nickname.into();
    }
    let known = u16::try_from(species).ok().and_then(species_name);
    known.map_or_else(|| format!("#{species}"), String::from)
}

fn name_of(mon: &Mon) -> String {
    mon_name(mon.species.unwrap_or(0), &mon.nickname)
}

fn item_name(names: &Names, gen: u8, family: Option<Family>, item: i64) -> Value {
    let found = names.item(version_group(gen, family), item);
    found.unwrap_or_else(|_| format!("#{item}").into())
}

fn money(save: &Save) -> Result<i64> {
    Ok(i64::from(save.trainer().map_err(storage)?.money))
}

fn money_cap(save: &Save) -> i64 {
    if save.gen() <= 4 {
        999_999
    } else {
        MAX_MONEY
    }
}

fn pockets(save: &Save) -> Result<Vec<bag::Pocket>> {
    let pockets = save.bag().map_err(storage)?.into_iter();
    Ok(pockets
        .filter(|pocket| POCKETS.contains(&pocket.key))
        .collect())
}

pub fn inventory(names: &Names, save: &Save, party_only: bool) -> Result<Dict> {
    let mut items = Vec::new();
    for pocket in pockets(save)? {
        for (item, count) in pocket.items.iter().filter(|(_, count)| *count > 0) {
            let item = i64::from(*item);
            if item != 0 {
                items.push(
                    Dict::new()
                        .with("item", item)
                        .with("count", i64::from(*count))
                        .with(
                            "name",
                            item_name(names, save.gen(), Some(save.item_family()), item),
                        ),
                );
            }
        }
    }
    let mons: Vec<Dict> = good_mons(save)
        .iter()
        .filter(|(place, mon)| !mon.egg && (!party_only || place.is_party()))
        .map(|(place, mon)| mon_value(&slot_name(*place), mon, name_of(mon).into()))
        .collect();
    Ok(Dict::new()
        .with("pokemon", mons)
        .with("items", items)
        .with("money", money(save)?))
}

fn export(save: &Save, place: Where) -> Result<Vec<u8>> {
    match save.export_mon(place) {
        Ok(Some(raw)) if raw.len() == mon_size(save.gen()) => Ok(raw),
        _ => refuse("coop_trade_bad_pokemon"),
    }
}

pub fn selected(save: &Save, selection: &Dict, party_only: bool) -> Result<Dict> {
    match kind_of(Some(selection)) {
        "money" => {
            let most = money(save)?.min(MAX_MONEY);
            match selection.get("count").int_in(1, most) {
                Some(count) => Ok(money_offer(count)),
                None => refuse("coop_trade_bad_money"),
            }
        }
        "item" => {
            let item = selection.get("item").int_in(1, 1000);
            let count = selection.get("count").int_in(1, 99);
            let (Some(item), Some(count)) = (item, count) else {
                return refuse("invalid");
            };
            let mut held = Vec::new();
            for pocket in pockets(save)? {
                let rows = pocket.items.iter();
                held.extend(
                    rows.filter(|(id, _)| i64::from(*id) == item)
                        .map(|row| row.1),
                );
            }
            match held.as_slice() {
                [held] if i64::from(*held) >= count => Ok(item_offer(item, count)),
                _ => refuse("coop_trade_bad_item"),
            }
        }
        "pokemon" => {
            let place = place_of(selection.get("slot"), PAGES)?;
            if party_only && !place.is_party() {
                return refuse("coop_trade_bad_pokemon");
            }
            let mons = good_mons(save);
            let member = mons.iter().find(|(known, _)| *known == place);
            if member.is_none_or(|(_, mon)| mon.egg) {
                return refuse("coop_trade_bad_pokemon");
            }
            Ok(mon_offer(&export(save, place)?))
        }
        _ => refuse("invalid"),
    }
}

fn receive_slot(save: &Save, party_only: bool) -> Result<Where> {
    let size = save.party().iter().flatten().count();
    if size < 6 {
        return Ok(Where::Party(size as u32));
    }
    if party_only {
        return refuse("coop_trade_no_space");
    }
    free_box(save)
}

fn half(raw: &[u8], at: usize) -> u16 {
    let bytes = raw.get(at..at + 2).and_then(|bytes| bytes.try_into().ok());
    bytes.map_or(0, u16::from_le_bytes)
}

fn decode_stored(gen: u8, raw: &[u8]) -> Option<Decoded> {
    let (size, party) = if gen == 3 { (80, 100) } else { (136, 0) };
    let whole = match gen {
        4 => 236,
        5 => 220,
        _ => party,
    };
    if raw.len() != size && raw.len() != whole {
        return None;
    }
    let raw = raw.get(..size)?;
    let (head, check, part) = if gen == 3 { (32, 28, 12) } else { (8, 6, 32) };
    let sum = (head..size)
        .step_by(2)
        .fold(0u16, |sum, at| sum.wrapping_add(half(raw, at)));
    let sealed = if half(raw, check) == sum && half(raw, head) != 0 {
        let part_at = |k: usize| raw.get(head + part * k..head + part * (k + 1));
        let pk = Unpacked {
            head: raw.get(..head)?.to_vec(),
            parts: [
                part_at(0)?.to_vec(),
                part_at(1)?.to_vec(),
                part_at(2)?.to_vec(),
                part_at(3)?.to_vec(),
            ],
            tail: Vec::new(),
        };
        if gen == 3 {
            pk3_pack(&pk).ok()?
        } else {
            pk45_pack(&pk).ok()?
        }
    } else {
        raw.to_vec()
    };
    let mon = if gen == 3 {
        decode_pk3(&sealed)?
    } else {
        decode_pk45(&sealed, gen)?
    };
    let species = mon.good()?.species?;
    (1..=dex_max(gen)).contains(&species).then_some(mon)
}

pub fn decode(gen: u8, raw: &[u8]) -> Option<Mon> {
    let found = match gen {
        2 => {
            let mon = gen2_from_file(raw).ok()?;
            gen2::decode(&mon.raw, &mon.ot, &mon.nick, mon.egg)
        }
        3..=5 => decode_stored(gen, raw),
        _ => {
            let plain = pk6_from_file(raw, gen, 999).ok()?;
            decode_pk6(&pk6_encrypt(&plain).ok()?)
        }
    };
    match found? {
        Decoded::Good(mon) => Some(*mon),
        Decoded::Bad { .. } => None,
    }
}

type Tables = (ItemPockets, TradeRules, SpeciesTable);

#[derive(PartialEq)]
struct TableKey {
    rom: Option<(PathBuf, i64)>,
    gen: u8,
    family: Family,
    pockets: Family,
}

fn tables(key: &TableKey) -> Result<Tables> {
    let rom = key.rom.as_ref().map(|(path, _)| path.as_path());
    let pockets = rom.and_then(|path| rom::item_pockets(path).ok());
    let rules =
        rom.and_then(|path| rom::trade_evolution_rules(Some(path), key.gen, key.family).ok());
    let table = rom.and_then(|path| rom::species_table(path).ok());
    Ok((
        pockets
            .filter(|pockets| !pockets.is_empty())
            .unwrap_or_else(|| item_pockets_default(key.pockets)),
        match rules {
            Some(rules) => rules,
            None => rom::trade_evolution_rules(None, key.gen, key.family).map_err(storage)?,
        },
        table
            .filter(|table| !table.is_empty())
            .unwrap_or_else(|| base_table(key.gen).clone()),
    ))
}

fn evolution(
    gen: u8,
    received: &Mon,
    sent: Option<&Mon>,
    rules: &TradeRules,
) -> Option<(u32, u16)> {
    let stone = everstone(gen);
    if received.egg || received.item == stone {
        return None;
    }
    let source = received.species?;
    let paired = PAIRED_TRADE.iter().find(|(from, _)| *from == source);
    let mut rules = rules.get(&source)?.iter().copied();
    rules.find(|(_, item)| {
        if *item != 0 && *item != received.item {
            return false;
        }
        paired.is_none_or(|(_, other)| {
            sent.is_some_and(|sent| !sent.egg && sent.species == Some(*other) && sent.item != stone)
        })
    })
}

fn swap_items(save: &mut Save, swap: &Swap, codes: &ItemPockets) -> Result<()> {
    let cap = if matches!(save.gen(), 2 | 3) { 99 } else { 999 };
    let bag = pockets(save)?;
    let holds = |pocket: &bag::Pocket, item| {
        let mut items = pocket.items.iter();
        items.any(|(known, _)| i64::from(*known) == item)
    };
    let mut changes: BTreeMap<String, Ledger> = BTreeMap::new();
    for (offer, sign) in swap.sides("item") {
        let (item, count) = (offer.int("item")?, offer.int("count")?);
        let code = u32::try_from(item).ok().and_then(|item| codes.get(&item));
        let pocket = bag
            .iter()
            .find(|pocket| holds(pocket, item))
            .or_else(|| {
                bag.iter()
                    .find(|pocket| code.is_some() && pocket.code.as_ref() == code)
            })
            .filter(|pocket| sign > 0 || holds(pocket, item));
        let pocket = pocket.ok_or_else(|| refused("coop_trade_bad_item"))?;
        let entries = changes
            .entry(pocket.key.into())
            .or_insert_with(|| ledger(&pocket.items));
        move_items(entries, item, sign * count, cap, pocket.size)?;
    }
    save.set_bag(&changes).map_err(bad_mon)
}

fn bad_mon(_: pklab_save::Error) -> Error {
    refused("coop_trade_bad_pokemon")
}

fn swap_pokemon(
    save: &mut Save,
    swap: &Swap,
    (_, rules, table): &Tables,
    party_only: bool,
) -> Result<Option<Dict>> {
    let gen = save.gen();
    let sent = swap.slot.and_then(|place| export(save, place).ok());
    let sent = sent.and_then(|raw| decode(gen, &raw));
    let Some(offer) = swap.received_mon() else {
        let source = swap.slot.ok_or(Error::Crash("selection"))?;
        if let Where::Party(slot) = source {
            let party = save.party();
            let mut others = party.iter().enumerate().filter_map(|(index, mon)| {
                let mon = mon.as_ref().and_then(Decoded::good)?;
                (index != slot as usize && !mon.egg).then_some(())
            });
            if others.next().is_none() {
                return refuse("coop_trade_last_pokemon");
            }
        }
        save.remove_mon(source).map_err(bad_mon)?;
        return Ok(None);
    };
    let raw = offered_raw(offer).map_err(|_| refused("coop_trade_bad_pokemon"))?;
    let received = (raw.len() == mon_size(gen))
        .then(|| decode(gen, &raw))
        .flatten()
        .ok_or_else(|| refused("coop_trade_bad_pokemon"))?;
    let place = match swap.slot {
        Some(place) => place,
        None => receive_slot(save, party_only)?,
    };
    save.import_mon(place, &raw, None).map_err(bad_mon)?;
    let species = received.species.unwrap_or(0);
    let Some((target, item)) = evolution(gen, &received, sent.as_ref(), rules) else {
        return Ok(None);
    };
    let rules = TradeRules::from([(species, vec![(target, item)])]);
    let done = save.trade_evolve(
        place,
        (species, target),
        &Changes::default(),
        &rules,
        table,
        None,
    );
    if done.is_err() {
        return Ok(None);
    }
    let mons = good_mons(save);
    let found = mons.iter().find(|(known, _)| *known == place);
    let name = found.map_or_else(|| mon_name(target, ""), |(_, mon)| name_of(mon));
    Ok(Some(evolved(species, target, name.into())))
}

pub fn describe(names: &Names, gen: u8, offer: &Dict, family: Option<Family>) -> Result<Dict> {
    let family = family.or(match gen {
        6 => Some(Family::Xy),
        7 => Some(Family::Usum),
        _ => None,
    });
    match kind_of(Some(offer)) {
        "money" => {
            let count = offer.int("count")?;
            Ok(money_offer(count).with("name", money_name(count)))
        }
        "item" => {
            let (item, count) = (offer.int("item")?, offer.int("count")?);
            Ok(item_offer(item, count).with("name", item_name(names, gen, family, item)))
        }
        _ => {
            let mon = offered_raw(offer).ok().and_then(|raw| decode(gen, &raw));
            let (species, name, shiny) = mon.map_or((0, "?".into(), false), |mon| {
                (mon.species.unwrap_or(0), name_of(&mon), mon.shiny)
            });
            Ok(Dict::new()
                .with("kind", "pokemon")
                .with("species", i64::from(species))
                .with("name", name)
                .with("shiny", shiny))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Identity {
    Named(u16, String, Vec<u8>),
    Numbered(u16, u16, u32),
}

pub fn identity(gen: u8, mon: &Mon) -> Identity {
    match gen {
        2 => Identity::Named(mon.tid, mon.ot.clone(), mon.ivs.clone()),
        3..=5 => Identity::Numbered(mon.tid, mon.sid, mon.pid),
        _ => Identity::Numbered(mon.tid, mon.sid, mon.ec),
    }
}

fn offered_mon(gen: u8, offer: &Dict) -> Option<Mon> {
    decode(gen, &offered_raw(offer).ok()?)
}

fn same_offer(gen: u8, first: Option<&Dict>, second: Option<&Dict>) -> bool {
    if let (Some(a), Some(b), "pokemon", "pokemon") =
        (first, second, kind_of(first), kind_of(second))
    {
        if let (Some(a), Some(b)) = (offered_mon(gen, a), offered_mon(gen, b)) {
            return a.species == b.species && identity(gen, &a) == identity(gen, &b);
        }
    }
    same_dict(first, second)
}

fn item_count(save: &Save, item: i64) -> Result<i64> {
    let pockets = pockets(save)?;
    let rows = pockets.iter().flat_map(|pocket| &pocket.items);
    Ok(rows
        .filter(|(known, _)| i64::from(*known) == item)
        .map(|(_, count)| i64::from(*count))
        .sum())
}

fn live_counts(save: &Save, expected: &Dict) -> Result<[i64; 2]> {
    let gen = save.gen();
    let wanted = |side: &str| match expected.get(side).as_dict() {
        None => Ok(None),
        Some(offer) => offered_mon(gen, offer)
            .map(|mon| Some(identity(gen, &mon)))
            .ok_or(Error::Crash("expected")),
    };
    let wanted = [wanted("sent")?, wanted("received")?];
    let mons = good_mons(save);
    Ok(wanted.map(|wanted| {
        let same = mons
            .iter()
            .filter(|(_, mon)| !mon.egg && wanted.as_ref() == Some(&identity(gen, mon)));
        same.count() as i64
    }))
}

fn live_result(save: &Save, outgoing: Option<&Dict>, incoming: Option<&Dict>) -> Result<Dict> {
    let mut expected = Dict::new().with("gen", i64::from(save.gen()));
    if let (Some(sent), Some(received)) = (outgoing, incoming) {
        if matches!(kind_of(incoming), "item" | "money")
            && (kind_of(incoming) != kind_of(outgoing)
                || !received.get("item").same(sent.get("item")))
        {
            expected.set("credit", received.clone());
        }
    }
    let sides = [("sent", outgoing), ("received", incoming)];
    for (side, offer) in sides {
        let Some(offer) = offer else { continue };
        match kind_of(Some(offer)) {
            "money" => expected.set("money", money(save)?),
            "item" => {
                let item = offer.int("item")?;
                let items = expected.get("items").as_dict().cloned();
                let count = item_count(save, item)?;
                let items = items.unwrap_or_default().with(&item.to_string(), count);
                expected.set("items", items);
            }
            _ => expected.set(side, offer.clone()),
        }
    }
    if expected.has("sent") || expected.has("received") {
        let counts = live_counts(save, &expected)?;
        if expected.has("received") && counts[1] == 0 {
            return refuse("coop_trade_bad_pokemon");
        }
        expected.set("counts", counts.to_vec());
    }
    Ok(expected)
}

fn matches_live(save: &Save, expected: &Dict) -> Result<bool> {
    if !expected.get("gen").equals_int(i64::from(save.gen())) {
        return Ok(false);
    }
    let none = Dict::new();
    let credit = expected.get("credit").as_dict().unwrap_or(&none);
    if let Some(wanted) = expected.find("money") {
        let wanted = wanted.as_int().ok_or(Error::Crash("expected"))?;
        let found = money(save)?;
        if found != wanted
            && (!credit.get("kind").equals_str("money") || found <= wanted - credit.int("count")?)
        {
            return Ok(false);
        }
    }
    let items = expected.get("items").as_dict().unwrap_or(&none);
    for (item, count) in items.iter() {
        let item: i64 = item.parse().map_err(storage)?;
        let count = count.as_int().ok_or(Error::Crash("expected"))?;
        let found = item_count(save, item)?;
        if found != count
            && (!credit.get("item").equals_int(item) || found <= count - credit.int("count")?)
        {
            return Ok(false);
        }
    }
    if expected.has("sent") || expected.has("received") {
        let counts = live_counts(save, expected)?.to_vec();
        return Ok(expected.get("counts").same(&counts.into()));
    }
    Ok(expected.has("money") || !items.is_empty())
}

pub struct Applied {
    pub result: Option<Dict>,
    pub changes: Vec<Edit>,
    pub expected: Dict,
    clock: Option<i64>,
    layout: Value,
}

fn clock(save: &Save, raw: &[u8]) -> Option<i64> {
    let at = match &save.body {
        Body::Gen4(body) => body.general_at + gen4::trainer_at(body.family) + 0x22,
        Body::Gen5(_) => 0x19424,
        Body::Ctr(_) => return None,
        Body::Gen2(_) | Body::Gen3(_) => {
            let [hours, minutes, seconds] = save.trainer().ok()?.playtime?.map(i64::from);
            return Some(hours * 3600 + minutes * 60 + seconds);
        }
    };
    let [low, high, minutes, seconds] = raw.get(at..at + 4)?.try_into().ok()?;
    let hours = i64::from(u16::from_le_bytes([low, high]));
    Some(hours * 3600 + i64::from(minutes) * 60 + i64::from(seconds))
}

fn layout(live: &dyn LiveSave, current: &[u8]) -> Result<Vec<(u64, u64)>> {
    let other: Vec<u8> = current.iter().map(|byte| !byte).collect();
    let regions = live.changes(current, &other)?;
    Ok(regions
        .iter()
        .map(|(at, before, _)| (*at, before.len() as u64))
        .collect())
}

fn layout_value(regions: &[(u64, u64)]) -> Value {
    let rows = regions
        .iter()
        .map(|(at, size)| vec![Value::from(*at as i64), (*size as i64).into()]);
    rows.collect::<Vec<_>>().into()
}

fn moved(changes: &[Edit], known: &Value, regions: &[(u64, u64)]) -> Option<Vec<Edit>> {
    let known = known.as_list()?.iter().map(|row| match row.as_list()? {
        [at, size] => Some((at.as_int()? as u64, size.as_int()? as u64)),
        _ => None,
    });
    let known: Vec<(u64, u64)> = known.collect::<Option<_>>()?;
    let sizes = |rows: &[(u64, u64)]| rows.iter().map(|(_, size)| *size).collect::<Vec<_>>();
    if sizes(&known) != sizes(regions) {
        return None;
    }
    let place = |at: u64, length: u64| {
        let mut pairs = known.iter().zip(regions);
        let ((old, _), (new, _)) =
            pairs.find(|((old, size), _)| *old <= at && at + length <= old + size)?;
        Some(new + (at - old))
    };
    let edits = changes.iter().map(|(at, before, after)| {
        Some((
            place(*at, before.len() as u64)?,
            before.clone(),
            after.clone(),
        ))
    });
    edits.collect()
}

fn journal_edits(changes: &Value) -> Result<Vec<Edit>> {
    let bytes = |value: &Value| {
        let text = value.as_str()?;
        let raw = unhex(text);
        (hex(&raw) == text.to_ascii_lowercase()).then_some(raw)
    };
    let edits = changes.as_list().unwrap_or(&[]).iter();
    edits
        .map(|edit| match edit.as_list()? {
            [address, before, after] => {
                let address = u64::try_from(address.as_int()?).ok()?;
                Some((address, bytes(before)?, bytes(after)?))
            }
            _ => None,
        })
        .collect::<Option<_>>()
        .ok_or(Error::Crash("journal"))
}

fn edits_value(changes: &[Edit]) -> Value {
    let edits = changes.iter().map(|(address, before, after)| {
        let address = Value::from(*address as i64);
        vec![address, hex(before).into(), hex(after).into()]
    });
    edits.collect::<Vec<_>>().into()
}

pub struct AnyTrades {
    pub files: Arc<TradeFiles>,
    tables: Cache<TableKey, Tables>,
}

impl AnyTrades {
    pub fn new(files: Arc<TradeFiles>) -> Self {
        Self {
            files,
            tables: Cache::default(),
        }
    }

    pub fn exchange(
        &self,
        save: &mut Save,
        selection: Option<&Dict>,
        incoming: Option<&Dict>,
        rom: Option<&Path>,
        party_only: bool,
    ) -> Result<Option<Dict>> {
        let swap = Swap::new(selection, incoming, PAGES)?;
        if swap.outgoing.or(swap.incoming).is_none() {
            return refuse("coop_trade_empty");
        }
        let rom = rom.and_then(|path| Some((path.to_path_buf(), path_stamp(path).ok()?)));
        let key = || TableKey {
            rom: rom.clone(),
            gen: save.gen(),
            family: save.family(),
            pockets: save.item_family(),
        };
        let found = self.tables.get(key(), || tables(&key()))?;
        if swap.moves("money") {
            let balance = swap.balance(save.trainer().map_err(bad_mon)?.money)?;
            if !(0..=money_cap(save)).contains(&balance) {
                return refuse("coop_trade_bad_money");
            }
            save.set_money(balance).map_err(bad_mon)?;
        }
        if swap.moves("item") {
            swap_items(save, &swap, &found.0)?;
        }
        if swap.moves("pokemon") {
            return swap_pokemon(save, &swap, &found, party_only);
        }
        Ok(None)
    }

    pub fn select(
        &self,
        trade: &Trade,
        save_path: &Path,
        live: Option<&dyn LiveSave>,
    ) -> Result<Option<Dict>> {
        let path = real_path(save_path);
        if self.files.pending(&path)?.is_some() {
            return refuse("coop_trade_pending");
        }
        let data = match live {
            Some(live) => live.snapshot()?,
            None => std::fs::read(&path).map_err(storage)?,
        };
        let save = open_save(&data, trade.game)?;
        let offer = trade
            .selection
            .map(|selection| selected(&save, selection, live.is_some()))
            .transpose()?;
        let record = Dict::new()
            .with("trade", trade.id)
            .with("session", trade.session)
            .with("peer", trade.peer)
            .with("rom", trade.rom.to_string_lossy().into_owned())
            .with("save", path.to_string_lossy().into_owned())
            .with("game", trade.game)
            .with("generic", true)
            .with("selection", trade.selection.cloned())
            .with("offer", offer.clone())
            .with("live", live.is_some());
        self.files.write(&record)?;
        Ok(offer)
    }

    fn agreed<'a>(
        &self,
        record: &Dict,
        state: &'a Dict,
        me: &str,
        same: impl Fn(Option<&Dict>) -> Result<bool>,
    ) -> Result<(Option<&'a Dict>, Option<&'a Dict>)> {
        let outgoing = offers(state, me);
        if !same(outgoing)? {
            return refuse("coop_trade_changed");
        }
        let incoming = offers(state, record.str("peer")?);
        if outgoing.or(incoming).is_none() {
            return refuse("coop_trade_empty");
        }
        Ok((outgoing, incoming))
    }

    fn rom(record: &Dict) -> Option<&Path> {
        let rom = record.get("rom").as_str().filter(|rom| !rom.is_empty());
        rom.map(Path::new)
    }

    pub fn live_exchange(
        &self,
        record: &Dict,
        state: &Dict,
        me: &str,
        live: &dyn LiveSave,
    ) -> Result<Applied> {
        let current = live.snapshot()?;
        let mut save = open_save(&current, record.str("game")?)?;
        let gen = save.gen();
        let selection = record.get("selection").as_dict();
        let now = selection
            .map(|selection| selected(&save, selection, true))
            .transpose()?;
        let (outgoing, incoming) = self.agreed(record, state, me, |outgoing| {
            Ok(same_offer(gen, now.as_ref(), outgoing)
                && same_offer(gen, record.get("offer").as_dict(), outgoing))
        })?;
        let result = self.exchange(&mut save, selection, incoming, Self::rom(record), true)?;
        let time = clock(&save, &current);
        let updated = save.to_bytes(&current).map_err(storage)?;
        let mut expected = live_result(&save, outgoing, incoming)?;
        expected.set("ram_before", digest(&current));
        let regions = layout(live, &current)?;
        let changes = live.changes(&current, &updated)?;
        if changes.is_empty() && !same_dict(outgoing, incoming) {
            return refuse("coop_trade_live_field");
        }
        Ok(Applied {
            result,
            changes,
            expected,
            clock: time,
            layout: layout_value(&regions),
        })
    }

    fn blocked(record: &Dict) -> bool {
        let changes = record.get("changes").as_list();
        record.get("applied").truthy()
            && record.get("expected").truthy()
            && changes.is_some_and(<[Value]>::is_empty)
    }

    pub fn overdue(&self, record: &Dict, state: &Dict, me: &str) -> bool {
        let outgoing = offers(state, me);
        let incoming = offers(state, record.get("peer").as_str().unwrap_or(""));
        let proven = match incoming {
            Some(_) => kind_of(incoming) == "pokemon" || same_dict(outgoing, incoming),
            None => kind_of(outgoing) == "pokemon",
        };
        Self::blocked(record) && !proven
    }

    fn settled(&self, record: &Dict, state: &Dict, me: &str, live: &dyn LiveSave) -> Result<bool> {
        let save = open_save(&live.snapshot()?, record.str("game")?)?;
        let expected = record.get("expected").as_dict();
        let expected = expected.ok_or(Error::Crash("expected"))?;
        let outgoing = offers(state, me);
        let incoming = offers(state, record.str("peer")?);
        if same_dict(outgoing, incoming) {
            return matches_live(&save, expected);
        }
        if self.overdue(record, state, me) {
            return Ok(false);
        }
        let wanted = expected.get("counts").as_list().unwrap_or(&[]);
        let [Some(most), Some(least)] = [0, 1].map(|at| wanted.get(at)?.as_int()) else {
            return Ok(true);
        };
        let [sent, received] = live_counts(&save, expected)?;
        Ok(sent <= most && received >= least)
    }

    pub fn prepare(
        &self,
        record: &mut Dict,
        state: &Dict,
        me: &str,
        live: Option<&dyn LiveSave>,
    ) -> Result<()> {
        if already_prepared(record, state)? {
            return Ok(());
        }
        if record.get("live").truthy() {
            let live = live.ok_or_else(|| refused("coop_trade_live_field"))?;
            let done = self.live_exchange(record, state, me, live)?;
            record.set("prepared", true);
            record.set("revision", state.get("revision").clone());
            record.set("evolution", done.result);
            return self.files.write(record);
        }
        let path = PathBuf::from(record.str("save")?);
        let game = record.str("game")?;
        let current = std::fs::read(&path).map_err(storage)?;
        let mut save = open_save(&current, game)?;
        let selection = record.get("selection").as_dict();
        let now = selection
            .map(|selection| selected(&save, selection, false))
            .transpose()?;
        let (_, incoming) = self.agreed(record, state, me, |outgoing| {
            Ok(same_dict(now.as_ref(), outgoing)
                && same_dict(record.get("offer").as_dict(), outgoing))
        })?;
        let result = self.exchange(&mut save, selection, incoming, Self::rom(record), false)?;
        let updated = save.to_bytes(&current).map_err(storage)?;
        open_save(&updated, game)?;
        atomic(&self.files.file(record.str("trade")?, "new")?, &updated)?;
        record.set("before", digest(&current));
        record.set("after", digest(&updated));
        record.set("prepared", true);
        record.set("revision", state.get("revision").clone());
        record.set("evolution", result);
        self.files.write(record)
    }

    pub fn apply_live(
        &self,
        record: &mut Dict,
        state: &Dict,
        me: &str,
        live: &dyn LiveSave,
    ) -> Result<()> {
        let applied = record.get("applied").truthy();
        if record.get("changes").truthy() {
            let changes = journal_edits(record.get("changes"))?;
            return self.replay(record, state, me, live, changes);
        }
        if applied && (!Self::blocked(record) || self.settled(record, state, me, live)?) {
            return Ok(());
        }
        let done = self.live_exchange(record, state, me, live)?;
        self.write_live(record, done, live)
    }

    fn write_live(&self, record: &mut Dict, done: Applied, live: &dyn LiveSave) -> Result<()> {
        if record.get("applied").truthy() {
            record.set("applied", false);
        }
        record.set("expected", done.expected);
        record.set("changes", edits_value(&done.changes));
        record.set("clock", done.clock);
        record.set("layout", done.layout);
        record.set("game_session", live.session());
        self.before_save(record)?;
        self.files.write(record)?;
        live.apply(&done.changes)?;
        record.set("applied", true);
        let kept = record.get("evolution").clone();
        record.set("evolution", done.result.map_or(kept, Value::from));
        self.files.write(record)
    }

    fn before_save(&self, record: &mut Dict) -> Result<()> {
        let path = PathBuf::from(record.str("save")?);
        let time = path_stamp(&path)?;
        let disk = std::fs::read(&path).map_err(storage)?;
        record.set("live_stamp", time);
        record.set("disk_before", digest(&disk));
        if record.get("rewound").truthy() {
            record.set("rewound", false);
        }
        Ok(())
    }

    fn replay(
        &self,
        record: &mut Dict,
        state: &Dict,
        me: &str,
        live: &dyn LiveSave,
        changes: Vec<Edit>,
    ) -> Result<()> {
        let applied = record.get("applied").truthy();
        if self.rewound(record, live)? {
            let done = self.again(record, state, me, live, Vec::new(), false)?;
            return done.map_or(Ok(()), |done| self.write_live(record, done, live));
        }
        let known = record.get("layout").clone();
        let placed = if known.is_null() {
            Some(changes)
        } else {
            moved(&changes, &known, &layout(live, &live.snapshot()?)?)
        };
        let mut remaining = Vec::new();
        let mut foreign = placed.is_none();
        for edit in placed.iter().flatten() {
            let current = live.read(edit.0, edit.2.len())?;
            if current == edit.1 {
                remaining.push(edit.clone());
            } else if current != edit.2 {
                foreign = true;
            }
        }
        let placed = placed.unwrap_or_default();
        if applied && !foreign && remaining.is_empty() {
            return Ok(());
        }
        let whole = !foreign && remaining.len() == placed.len();
        if !applied && !foreign && !(whole && known.is_null()) {
            if record.has("live_stamp") {
                self.before_save(record)?;
                self.files.write(record)?;
            }
            if !remaining.is_empty() {
                live.apply(&remaining)?;
            }
            record.set("applied", true);
            return self.files.write(record);
        }
        if !applied && foreign && !record.has("clock") {
            return refuse("coop_trade_changed");
        }
        match self.again(record, state, me, live, placed, whole)? {
            Some(done) => self.write_live(record, done, live),
            None if applied => Ok(()),
            None => refuse("coop_trade_changed"),
        }
    }

    fn again(
        &self,
        record: &mut Dict,
        state: &Dict,
        me: &str,
        live: &dyn LiveSave,
        changes: Vec<Edit>,
        whole: bool,
    ) -> Result<Option<Applied>> {
        let applied = record.get("applied").truthy();
        let expected = record.get("expected").as_dict().cloned();
        let expected = expected.unwrap_or_default();
        let current = live.snapshot()?;
        let then = record.get("clock").as_int();
        if then.is_none() && !expected.has("counts") && applied {
            let back = whole && expected.get("ram_before").equals_str(&digest(&current));
            return Ok(back.then_some(Applied {
                result: None,
                changes,
                expected,
                clock: None,
                layout: Value::Null,
            }));
        }
        let save = open_save(&current, record.str("game")?)?;
        let now = clock(&save, &current);
        let rewound = self.rewound(record, live)? || self.relaunched(record, live)?;
        let outgoing = offers(state, me);
        let incoming = offers(state, record.str("peer")?);
        let count = |expected: &Dict, at: usize| {
            let counts = expected.get("counts").as_list()?;
            counts.get(at)?.as_int()
        };
        let fresh = match self.live_exchange(record, state, me, live) {
            Ok(fresh) => fresh,
            Err(Error::Refused(reason)) => {
                let kept = expected.has("sent")
                    && Some(live_counts(&save, &expected)?[0]) > count(&expected, 0);
                if rewound && !record.get("rewound").truthy() {
                    record.set("rewound", true);
                    self.files.write(record)?;
                }
                return if rewound || kept {
                    Err(Error::Refused(reason))
                } else {
                    Ok(None)
                };
            }
            Err(error) => return Err(error),
        };
        if count(&fresh.expected, 1) > count(&expected, 1) {
            return Ok(None);
        }
        if rewound {
            return Ok(Some(fresh));
        }
        let same = count(&fresh.expected, 0) == count(&expected, 0)
            && count(&fresh.expected, 1) == count(&expected, 1);
        let gen = save.gen();
        let given = kind_of(outgoing) == "pokemon";
        let twins = given && kind_of(incoming) == "pokemon" && {
            let pair = [outgoing, incoming].map(|offer| offered_mon(gen, offer?));
            matches!(pair, [Some(a), Some(b)] if identity(gen, &a) == identity(gen, &b))
        };
        let untouched = whole && fresh.changes == changes;
        let anchored = given && (applied || matches!(kind_of(incoming), "pokemon" | "")) && !twins;
        let still = then.is_none() || now == then;
        let back = same && (anchored || untouched && (still || !applied));
        Ok(back.then_some(fresh))
    }

    fn rewound(&self, record: &Dict, live: &dyn LiveSave) -> Result<bool> {
        let Some(then) = record.get("clock").as_int() else {
            return Ok(false);
        };
        if record.get("rewound").truthy() {
            return Ok(true);
        }
        let current = live.snapshot()?;
        let save = open_save(&current, record.str("game")?)?;
        Ok(clock(&save, &current).is_some_and(|now| now < then))
    }

    fn relaunched(&self, record: &Dict, live: &dyn LiveSave) -> Result<bool> {
        let (Some(now), Some(then)) = (live.session(), record.get("game_session").as_str()) else {
            return Ok(false);
        };
        if now == then {
            return Ok(false);
        }
        let disk = std::fs::read(record.str("save")?).map_err(storage)?;
        Ok(record.get("disk_before").equals_str(&digest(&disk)))
    }

    fn proof(&self, record: &mut Dict, manual: bool) -> Result<Option<String>> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(record.str("save")?)
            .map_err(storage)?;
        let time = stamp(&file.metadata().map_err(storage)?)?;
        let mut current = Vec::new();
        if !record.has("live_stamp") {
            file.read_to_end(&mut current).map_err(storage)?;
            record.set("live_stamp", time);
            record.set("disk_before", digest(&current));
            self.files.write(record)?;
            return Ok(None);
        }
        if time <= record.int("live_stamp")? {
            return Ok(None);
        }
        file.read_to_end(&mut current).map_err(storage)?;
        let found = digest(&current);
        if record.get("disk_before").equals_str(&found) {
            return Ok(None);
        }
        let save = open_save(&current, record.str("game")?)?;
        if !manual {
            let older = matches!((clock(&save, &current), record.get("clock").as_int()),
                (Some(disk), Some(then)) if disk < then);
            if older || record.get("rewound").truthy() {
                return Ok(None);
            }
            let expected = record.get("expected").as_dict();
            if !matches_live(&save, expected.ok_or(Error::Crash("expected"))?)? {
                return Ok(None);
            }
        }
        file.sync_all().map_err(storage)?;
        Ok(Some(found))
    }

    pub fn disk_proof(&self, record: &mut Dict, manual: bool) -> Option<String> {
        if !record.get("applied").truthy() {
            return None;
        }
        if !manual && (!record.get("expected").truthy() || !record.has("live_stamp")) {
            return None;
        }
        self.proof(record, manual).ok().flatten()
    }

    pub fn saved_live(&self, record: &mut Dict) -> bool {
        self.disk_proof(record, false).is_some()
    }

    pub fn resolve_live(&self, record: Option<&mut Dict>, state: &Dict, data: &Dict) -> Result<()> {
        let changed = || refused("coop_trade_changed");
        let record = record.ok_or_else(changed)?;
        let decision = data.get("decision").as_str().unwrap_or("");
        let phase = state.get("phase").as_str().unwrap_or("");
        let same = |key: &str| data.get(key).same(record.get(key));
        let ready = ["live", "prepared", "applied"];
        let given = record.get("offer").truthy()
            || state
                .get("me")
                .as_str()
                .is_some_and(|me| offers(state, me).is_some());
        if !ready.iter().all(|key| record.get(key).truthy())
            || !matches!(phase, "committed" | "done")
            || !matches!(decision, "confirm" | "waive")
            || !same("session")
            || !same("peer")
            || !same("trade")
            || !data.get("trade").same(state.get("id"))
            || !same("revision")
            || !data.get("revision").same(state.get("revision"))
            || (decision == "waive" && given)
        {
            return Err(changed());
        }
        let proof = data.get("proof").as_str().filter(|proof| !proof.is_empty());
        let proof = proof.ok_or_else(changed)?;
        if self.disk_proof(record, true).as_deref() != Some(proof) {
            return Err(changed());
        }
        let expected = record.get("expected").as_dict();
        let expected = expected.filter(|expected| expected.has("counts"));
        if let (Some(expected), "confirm") = (expected, decision) {
            let wanted = expected.get("counts").as_list().unwrap_or(&[]);
            let [Some(most), Some(least)] = [0, 1].map(|at| wanted.get(at)?.as_int()) else {
                return Err(changed());
            };
            let current = std::fs::read(record.str("save")?).map_err(|_| changed())?;
            if digest(&current) != proof {
                return Err(changed());
            }
            let save = open_save(&current, record.str("game")?)?;
            let [sent, received] = live_counts(&save, expected).map_err(|_| changed())?;
            if sent > most || received < least {
                return refuse("coop_trade_not_saved");
            }
        }
        let resolution = Dict::new().with("decision", decision).with("proof", proof);
        record.set("resolution", resolution);
        self.files.write(record)
    }
}
