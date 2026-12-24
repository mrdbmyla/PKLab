use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use aws_lc_rs::digest;
use pklab_live::paths::normal_case;
use pklab_rom::game::Game;
use pklab_rom::gen5::rom::Rom5;
use pklab_rom::{bw2_coop_rom, nds};
use pklab_save::data::{item_pockets_default, SpeciesNames, SpeciesTable, TradeRules};
use pklab_save::file::Pending;
use pklab_save::gen5::{self, Block, Gen5};
use pklab_save::mon::{Decoded, Mon};
use pklab_save::pk::decode_pk45;
use pklab_save::{bag, rom, Body, Changes, Family, Save, Where};
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::text::{b64decode, b64encode, hex, is_lower_hex};
use pklab_wire::value::{loads, Dict, Value};

use crate::client::lock;

pub const MAX_MONEY: i64 = 9_999_999;
pub(crate) const PAIRED_TRADE: [(u32, u32); 2] = [(588, 616), (616, 588)];
const POCKETS: [(&str, u8); 3] = [("items", 0), ("med", 1), ("berries", 3)];
const EVERSTONE: u16 = 229;
const MON: usize = 136;
const B2W2: Family = Family::B2w2;

type Region = (usize, usize, usize);
pub type Word = (usize, u32, u32);

pub(crate) fn storage(error: impl ToString) -> Error {
    Error::Storage(error.to_string())
}

pub(crate) fn refused(reason: &'static str) -> Error {
    Error::Refused(Cow::Borrowed(reason))
}

pub(crate) fn digest(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data).as_ref())
}

#[cfg(feature = "horloge-essai")]
static LEFT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);

#[cfg(feature = "horloge-essai")]
pub fn cut(after: i64) {
    LEFT.store(after, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(feature = "horloge-essai")]
pub fn step() {
    if LEFT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) == 0 {
        std::process::exit(87);
    }
}

#[cfg(not(feature = "horloge-essai"))]
pub fn step() {}

pub(crate) fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(storage)?;
    }
    step();
    let pending = Pending::write(path, data).map_err(storage)?;
    step();
    pending.replace(path).map_err(storage)?;
    step();
    Ok(())
}

pub(crate) fn stamp(data: &std::fs::Metadata) -> Result<i64> {
    let time = data.modified().map_err(storage)?;
    Ok(match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_nanos() as i64,
        Err(before) => -(before.duration().as_nanos() as i64),
    })
}

pub(crate) fn path_stamp(path: &Path) -> Result<i64> {
    stamp(&std::fs::metadata(path).map_err(storage)?)
}

pub fn real_path(path: &Path) -> PathBuf {
    let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut rest = Vec::new();
    let mut known = whole.as_path();
    loop {
        if let Ok(found) = std::fs::canonicalize(known) {
            let text = found.to_string_lossy();
            let plain = match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
                (Some(share), _) => PathBuf::from(format!(r"\\{share}")),
                (None, Some(local)) => PathBuf::from(local),
                _ => found.clone(),
            };
            return rest.iter().rev().fold(plain, |path, name| path.join(name));
        }
        match (known.parent(), known.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                known = parent;
            }
            _ => return whole,
        }
    }
}

pub fn save_identity(path: &Path) -> String {
    normal_case(&real_path(path).to_string_lossy())
}

pub(crate) struct Cache<K, V>(Mutex<Option<(K, Arc<V>)>>);

impl<K, V> Default for Cache<K, V> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<K: PartialEq, V> Cache<K, V> {
    pub fn get(&self, key: K, build: impl FnOnce() -> Result<V>) -> Result<Arc<V>> {
        let mut slot = lock(&self.0);
        if let Some((known, value)) = slot.as_ref() {
            if *known == key {
                return Ok(value.clone());
            }
        }
        let value = Arc::new(build()?);
        *slot = Some((key, value.clone()));
        Ok(value)
    }
}

#[derive(Default)]
pub struct Names {
    folder: PathBuf,
    groups: Mutex<BTreeMap<u8, Arc<(Dict, Dict)>>>,
}

impl Names {
    pub fn new(resources: &Path) -> Self {
        Self {
            folder: resources.join("data").join("fiche"),
            groups: Mutex::default(),
        }
    }

    fn group(&self, group: u8) -> Result<Arc<(Dict, Dict)>> {
        let mut groups = lock(&self.groups);
        if let Some(found) = groups.get(&group) {
            return Ok(found.clone());
        }
        let path = self.folder.join(format!("vg_{group}.json"));
        let text = std::fs::read_to_string(path).map_err(storage)?;
        let Value::Dict(data) = loads(&text)? else {
            return Err(Error::Crash("fiche"));
        };
        let part = |name| data.get(name).as_dict().cloned();
        let items = part("items").ok_or(Error::Crash("items"))?;
        let found = Arc::new((items, part("species").unwrap_or_default()));
        groups.insert(group, found.clone());
        Ok(found)
    }

    pub fn item(&self, group: u8, item: i64) -> Result<Value> {
        let found = self.group(group)?.0.find(&item.to_string()).cloned();
        Ok(found.unwrap_or_else(|| format!("#{item}").into()))
    }

    fn mon(&self, mon: &Mon) -> Result<Value> {
        if !mon.nickname.is_empty() {
            return Ok(mon.nickname.as_str().into());
        }
        let species = mon.species.unwrap_or(0);
        let group = self.group(14)?;
        let entry = group.1.get(&species.to_string()).as_dict();
        let name = entry.and_then(|entry| entry.find("name")).cloned();
        Ok(name.unwrap_or_else(|| format!("#{species}").into()))
    }
}

pub(crate) fn money_name(count: i64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(digit);
    }
    out + " \u{20bd}"
}

pub(crate) fn slot_name(place: Where) -> String {
    match place {
        Where::Party(slot) => format!("p:{slot}"),
        Where::Box(page, slot) => format!("b:{page}:{slot}"),
    }
}

pub(crate) fn place_of(value: &Value, pages: u32) -> Result<Where> {
    let number = |text: &str, end: u32| {
        let plain = text.bytes().all(|b| b.is_ascii_digit());
        let number: u32 = text.parse().ok().filter(|_| plain)?;
        (number < end && number.to_string() == text).then_some(number)
    };
    let parts: Vec<&str> = value.as_str().unwrap_or("").split(':').collect();
    let found = match parts.as_slice() {
        ["p", slot] => number(slot, 6).map(Where::Party),
        ["b", page, slot] => number(page, pages)
            .zip(number(slot, 30))
            .map(|(page, slot)| Where::Box(page, slot)),
        _ => None,
    };
    found.ok_or_else(|| refused("invalid"))
}

pub(crate) fn money_offer(count: i64) -> Dict {
    Dict::new().with("kind", "money").with("count", count)
}

pub(crate) fn item_offer(item: i64, count: i64) -> Dict {
    let offer = Dict::new().with("kind", "item").with("item", item);
    offer.with("count", count)
}

pub(crate) fn mon_offer(raw: &[u8]) -> Dict {
    let offer = Dict::new().with("kind", "pokemon");
    offer.with("raw", b64encode(raw))
}

pub(crate) fn mon_value(slot: &str, mon: &Mon, name: Value) -> Dict {
    Dict::new()
        .with("slot", slot)
        .with("species", i64::from(mon.species.unwrap_or(0)))
        .with("name", name)
        .with("shiny", mon.shiny)
}

pub(crate) fn offered_raw(offer: &Dict) -> Result<Vec<u8>> {
    b64decode(offer.str("raw")?.as_bytes()).map_err(storage)
}

pub(crate) fn kind_of(offer: Option<&Dict>) -> &str {
    offer.map_or("", |offer| offer.get("kind").as_str().unwrap_or(""))
}

pub(crate) fn offers<'a>(state: &'a Dict, player: &str) -> Option<&'a Dict> {
    state.get("offers").as_dict()?.get(player).as_dict()
}

pub(crate) fn same_dict(first: Option<&Dict>, second: Option<&Dict>) -> bool {
    match (first, second) {
        (None, None) => true,
        (Some(a), Some(b)) => Value::from(a.clone()).same(&b.clone().into()),
        _ => false,
    }
}

pub(crate) type Ledger = Vec<(i64, i64)>;

pub(crate) fn ledger(items: &[(u16, u16)]) -> Ledger {
    let mut out = Ledger::new();
    for (item, count) in items {
        put(&mut out, i64::from(*item), i64::from(*count));
    }
    out
}

pub(crate) fn put(ledger: &mut Ledger, item: i64, count: i64) {
    match ledger.iter_mut().find(|(known, _)| *known == item) {
        Some(entry) => entry.1 = count,
        None => ledger.push((item, count)),
    }
}

pub(crate) fn move_items(
    ledger: &mut Ledger,
    item: i64,
    count: i64,
    cap: i64,
    size: usize,
) -> Result<()> {
    let known = ledger.iter().find(|(known, _)| *known == item);
    let total = known.map_or(0, |(_, count)| *count) + count;
    if !(0..=cap).contains(&total) {
        return refuse("coop_trade_bad_item");
    }
    if total == 0 {
        ledger.retain(|(known, _)| *known != item);
    } else {
        put(ledger, item, total);
    }
    if ledger.len() > size {
        return refuse("coop_trade_bad_item");
    }
    Ok(())
}

pub(crate) struct Swap<'a> {
    pub outgoing: Option<&'a Dict>,
    pub incoming: Option<&'a Dict>,
    pub slot: Option<Where>,
}

impl<'a> Swap<'a> {
    pub fn new(
        selection: Option<&'a Dict>,
        incoming: Option<&'a Dict>,
        pages: u32,
    ) -> Result<Self> {
        let slot = (kind_of(selection) == "pokemon")
            .then(|| selection.map(|selection| place_of(selection.get("slot"), pages)))
            .flatten()
            .transpose()?;
        Ok(Self {
            outgoing: selection.filter(|offer| !offer.is_empty()),
            incoming: incoming.filter(|offer| !offer.is_empty()),
            slot,
        })
    }

    pub fn moves(&self, kind: &str) -> bool {
        kind_of(self.outgoing) == kind || kind_of(self.incoming) == kind
    }

    pub fn sides(&self, kind: &'a str) -> impl Iterator<Item = (&'a Dict, i64)> {
        [(self.outgoing, -1), (self.incoming, 1)]
            .into_iter()
            .filter(move |(offer, _)| kind_of(*offer) == kind)
            .filter_map(|(offer, sign)| Some((offer?, sign)))
    }

    pub fn balance(&self, money: u32) -> Result<i64> {
        self.sides("money")
            .try_fold(i64::from(money), |sum, (offer, sign)| {
                Ok(sum.saturating_add(sign * offer.int("count")?))
            })
    }

    pub fn received_mon(&self) -> Option<&'a Dict> {
        self.incoming
            .filter(|_| kind_of(self.incoming) == "pokemon")
    }
}

pub(crate) fn evolved(from: u32, to: u32, name: Value) -> Dict {
    Dict::new()
        .with("from", i64::from(from))
        .with("to", i64::from(to))
        .with("name", name)
}

fn body(save: &Save) -> Result<&Gen5> {
    match &save.body {
        Body::Gen5(body) => Ok(body),
        _ => refuse("coop_trade_bad_save"),
    }
}

fn body_mut(save: &mut Save) -> Result<&mut Gen5> {
    match &mut save.body {
        Body::Gen5(body) => Ok(body),
        _ => refuse("coop_trade_bad_save"),
    }
}

pub fn open_bw2(data: &[u8]) -> Result<Save> {
    if data.len() != 0x80000 {
        return refuse("coop_trade_bad_save");
    }
    match Save::gen5(data, B2W2) {
        Ok(save) if save.problems.is_empty() => Ok(save),
        _ => refuse("coop_trade_bad_save"),
    }
}

fn check_region(raw: &[u8], (at, len, mirror): Region) -> Result<()> {
    let table = gen5::table_block(B2W2);
    let block = Block {
        at,
        len,
        check: at + len + 2,
        mirror: table.at + mirror,
    };
    let copied = Block {
        check: block.mirror,
        ..block
    };
    let good = |block: &Block| gen5::block_ok(raw, 0, block).unwrap_or(false);
    if at + len + 4 > raw.len() || !good(&block) || !good(&copied) || !good(&table) {
        return refuse("coop_trade_bad_save");
    }
    Ok(())
}

fn box_region(page: u32) -> Region {
    let page = page as usize;
    (0x400 + page * 0x1000, 0xFF0, 2 + 2 * page)
}

fn place_region(place: Where) -> Region {
    match place {
        Where::Party(_) => gen5::PARTY_BLOCK,
        Where::Box(page, _) => box_region(page),
    }
}

pub fn valid_mon(raw: &[u8]) -> Result<Mon> {
    let mon = match (raw.len() == MON).then(|| decode_pk45(raw, 5)).flatten() {
        Some(Decoded::Good(mon)) => mon,
        _ => return refuse("coop_trade_bad_pokemon"),
    };
    let known = mon
        .species
        .is_some_and(|species| (1..=649).contains(&species));
    let nature = mon.nature.is_none_or(|nature| nature <= 24);
    if !known || !nature || mon.moves.iter().any(|number| *number > 559) {
        return refuse("coop_trade_bad_pokemon");
    }
    Ok(*mon)
}

fn stored(save: &Save, place: Where) -> Vec<u8> {
    let mut raw = save.read_mon(place);
    raw.truncate(MON);
    raw
}

pub fn describe(names: &Names, offer: &Dict) -> Result<Dict> {
    let kind = offer.str("kind")?;
    if kind == "money" {
        let count = offer.int("count")?;
        return Ok(money_offer(count).with("name", money_name(count)));
    }
    if kind == "item" {
        let (item, count) = (offer.int("item")?, offer.int("count")?);
        return Ok(item_offer(item, count).with("name", names.item(14, item)?));
    }
    let mon = valid_mon(&offered_raw(offer)?)?;
    Ok(Dict::new()
        .with("kind", "pokemon")
        .with("species", i64::from(mon.species.unwrap_or(0)))
        .with("name", names.mon(&mon)?)
        .with("shiny", mon.shiny))
}

fn traded_pockets(save: &Save) -> Result<Vec<bag::Pocket>> {
    let pockets = save.bag().map_err(storage)?.into_iter();
    Ok(pockets
        .filter(|pocket| POCKETS.iter().any(|(key, _)| *key == pocket.key))
        .collect())
}

pub(crate) fn good_mons(save: &Save) -> Vec<(Where, Mon)> {
    let party = save.party().into_iter().enumerate();
    let party = party.map(|(slot, mon)| (Where::Party(slot as u32), mon));
    let boxes = save.pc().0.into_iter().enumerate();
    let boxes = boxes.flat_map(|(page, mons)| {
        let mons = mons.into_iter().enumerate();
        mons.map(move |(slot, mon)| (Where::Box(page as u32, slot as u32), mon))
    });
    party
        .chain(boxes)
        .filter_map(|(place, mon)| match mon? {
            Decoded::Good(mon) => Some((place, *mon)),
            Decoded::Bad { .. } => None,
        })
        .collect()
}

pub fn inventory(names: &Names, save: &Save) -> Result<Dict> {
    let mut mons = Vec::new();
    for (place, mon) in good_mons(save) {
        mons.push(mon_value(&slot_name(place), &mon, names.mon(&mon)?));
    }
    let codes = item_pockets_default(B2W2);
    let mut items = Vec::new();
    for pocket in traded_pockets(save)? {
        for (item, count) in pocket.items {
            let code = codes.get(&u32::from(item)).copied();
            if count > 0 && code.is_some() && code == pocket.code {
                let item = i64::from(item);
                items.push(
                    Dict::new()
                        .with("item", item)
                        .with("count", i64::from(count))
                        .with("name", names.item(14, item)?),
                );
            }
        }
    }
    let money = save.trainer().map_err(storage)?.money;
    Ok(Dict::new()
        .with("pokemon", mons)
        .with("items", items)
        .with("money", i64::from(money)))
}

fn bag_entry(save: &Save, item: i64) -> Result<bag::Pocket> {
    let codes = item_pockets_default(B2W2);
    let code = u32::try_from(item).ok().and_then(|item| codes.get(&item));
    traded_pockets(save)?
        .into_iter()
        .find(|pocket| code.is_some() && pocket.code.as_ref() == code)
        .ok_or_else(|| refused("coop_trade_bad_item"))
}

fn selected(save: &Save, selection: &Dict, check: bool) -> Result<Dict> {
    let verify = |region: Region| match check {
        true => check_region(&body(save)?.raw, region),
        false => Ok(()),
    };
    match kind_of(Some(selection)) {
        "money" => {
            verify(gen5::money_block(B2W2))?;
            let money = i64::from(save.trainer().map_err(storage)?.money);
            match selection.get("count").int_in(1, money.min(MAX_MONEY)) {
                Some(count) => Ok(money_offer(count)),
                None => refuse("coop_trade_bad_money"),
            }
        }
        "pokemon" => {
            let place = place_of(selection.get("slot"), 24)?;
            if matches!(place, Where::Party(slot) if slot as usize >= save.party().len()) {
                return refuse("coop_trade_bad_pokemon");
            }
            verify(place_region(place))?;
            let raw = stored(save, place);
            valid_mon(&raw)?;
            Ok(mon_offer(&raw))
        }
        kind => {
            let item = selection.get("item").as_int();
            let count = selection.get("count").int_in(1, 99);
            let (Some(item), Some(count), "item") = (item, count, kind) else {
                return refuse("invalid");
            };
            verify(gen5::bag_block(B2W2))?;
            let pocket = bag_entry(save, item)?;
            let mut held = pocket.items.iter().filter(|(id, _)| i64::from(*id) == item);
            match (held.next(), held.next()) {
                (Some((_, held)), None) if i64::from(*held) >= count => Ok(item_offer(item, count)),
                _ => refuse("coop_trade_bad_item"),
            }
        }
    }
}

pub struct Evolutions {
    pub rules: BTreeMap<u32, Vec<(u16, u16, u16)>>,
    pub names: Option<SpeciesNames>,
    pub stats: SpeciesTable,
}

impl Evolutions {
    fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read(path).map_err(storage)?;
        let key = nds::title(&raw);
        let native = Rom5::new(raw, &key).map_err(storage)?;
        let mut rules = BTreeMap::new();
        for species in 1..=649 {
            let found = native.evolutions(species).map_err(storage)?;
            let found = found.iter().filter(|evo| (5..=7).contains(&evo.method));
            let found = found.map(|evo| (evo.method, evo.param, evo.target));
            rules.insert(u32::from(species), found.collect());
        }
        drop(native);
        Ok(Self {
            rules,
            names: rom::species_names_raw(path).map_err(storage)?,
            stats: rom::species_table(path).map_err(storage)?,
        })
    }

    fn rule(&self, received: &Mon, sent: Option<&Mon>) -> Option<(u32, u16)> {
        let source = received.species?;
        let held = received.item;
        if received.egg || (held == EVERSTONE && source != 64) {
            return None;
        }
        let paired = PAIRED_TRADE.iter().find(|(from, _)| *from == source);
        let rules = self.rules.get(&source)?.iter();
        for (method, param, target) in rules.copied() {
            if !(1..=649).contains(&target) {
                continue;
            }
            let target = u32::from(target);
            match method {
                5 => return Some((target, 0)),
                6 if held != EVERSTONE && param == held => return Some((target, param)),
                7 if held != EVERSTONE
                    && sent.is_some_and(|sent| {
                        sent.species.is_some()
                            && paired.map(|(_, other)| *other) == sent.species
                            && sent.item != EVERSTONE
                            && !sent.egg
                    }) =>
                {
                    return Some((target, 0))
                }
                _ => {}
            }
        }
        None
    }
}

fn receive_slot(save: &Save) -> Result<Where> {
    let size = save.party().len();
    if size < 6 {
        return Ok(Where::Party(size as u32));
    }
    free_box(save)
}

pub(crate) fn free_box(save: &Save) -> Result<Where> {
    for (page, mons) in save.pc().0.iter().enumerate() {
        if let Some(slot) = mons.iter().position(Option::is_none) {
            return Ok(Where::Box(page as u32, slot as u32));
        }
    }
    refuse("coop_trade_no_space")
}

enum Change {
    Money,
    Item,
    Pokemon { place: Where, resize: bool },
}

impl Change {
    fn region(&self) -> Region {
        match self {
            Self::Money => gen5::money_block(B2W2),
            Self::Item => gen5::bag_block(B2W2),
            Self::Pokemon { place, .. } => place_region(*place),
        }
    }

    fn of(selection: &Dict) -> Result<Self> {
        Ok(match kind_of(Some(selection)) {
            "money" => Self::Money,
            "item" => Self::Item,
            _ => Self::Pokemon {
                place: place_of(selection.get("slot"), 24)?,
                resize: false,
            },
        })
    }

    fn words(&self, old: &[u8], new: &[u8]) -> Vec<Word> {
        let changed = |start: usize, end: usize| {
            (start..end)
                .step_by(4)
                .filter(|at| word(old, *at) != word(new, *at))
                .collect()
        };
        let offsets: Vec<usize> = match self {
            Self::Money => vec![gen5::money_block(B2W2).0],
            Self::Item => {
                let (at, len, _) = gen5::bag_block(B2W2);
                changed(at, at + len)
            }
            Self::Pokemon { resize: true, .. } => {
                let (at, len, _) = gen5::PARTY_BLOCK;
                changed(at + 4, at + len)
            }
            Self::Pokemon {
                place: Where::Party(slot),
                ..
            } => {
                let at = gen5::PARTY_AT + 4 + *slot as usize * gen5::PARTY_MON;
                std::iter::once(gen5::PARTY_AT)
                    .chain((at..at + gen5::PARTY_MON).step_by(4))
                    .collect()
            }
            Self::Pokemon {
                place: Where::Box(page, slot),
                ..
            } => {
                let at = box_region(*page).0 + *slot as usize * MON;
                (at..at + MON).step_by(4).collect()
            }
        };
        let words = offsets.into_iter();
        words
            .map(|at| {
                let read = |raw: &[u8]| word(raw, at).unwrap_or(0);
                (at, read(old), read(new))
            })
            .collect()
    }
}

fn word(raw: &[u8], at: usize) -> Option<u32> {
    let bytes = raw.get(at..at.checked_add(4)?)?;
    bytes.try_into().ok().map(u32::from_le_bytes)
}

fn put_word(raw: &mut [u8], at: usize, value: u32) -> Result<()> {
    let place = at.checked_add(4).and_then(|end| raw.get_mut(at..end));
    let place = place.ok_or(Error::Crash("journal"))?;
    place.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn matches(raw: &[u8], words: &[Word], after: bool) -> bool {
    words
        .iter()
        .all(|(at, old, new)| word(raw, *at) == Some(if after { *new } else { *old }))
}

fn swap_pokemon(
    save: &mut Save,
    names: &Names,
    swap: &Swap,
    evolutions: Option<&Evolutions>,
) -> Result<(Option<Dict>, Where)> {
    let source = swap.slot;
    let sent = source
        .map(|place| valid_mon(&stored(save, place)))
        .transpose()?;
    let Some(receive) = swap.received_mon() else {
        let source = source.ok_or(Error::Crash("selection"))?;
        if let Where::Party(slot) = source {
            let party = save.party();
            let able = party.iter().enumerate().any(|(index, mon)| {
                let mon = mon.as_ref().and_then(Decoded::good);
                index != slot as usize
                    && mon.is_some_and(|mon| {
                        !mon.egg && mon.party.as_ref().is_none_or(|stats| stats.hp > 0)
                    })
            });
            if !able {
                return refuse("coop_trade_last_pokemon");
            }
            let last = Where::Party(party.len().saturating_sub(1) as u32);
            if source != last {
                let raw = save.read_mon(last);
                save.write_mon(source, &raw).map_err(storage)?;
            }
            save.remove_mon(last).map_err(storage)?;
        } else {
            save.remove_mon(source).map_err(storage)?;
        }
        return Ok((None, source));
    };
    let place = match source {
        Some(place) => place,
        None => receive_slot(save)?,
    };
    let raw = offered_raw(receive)?;
    let received = valid_mon(&raw)?;
    let stats = evolutions.map(|found| &found.stats);
    save.place_mon(place, &raw, stats).map_err(storage)?;
    let rule = evolutions.and_then(|found| Some((found, found.rule(&received, sent.as_ref())?)));
    let Some((found, (target, item))) = rule else {
        return Ok((None, place));
    };
    let species = received.species.unwrap_or(0);
    let rules = TradeRules::from([(species, vec![(target, item)])]);
    save.trade_evolve(
        place,
        (species, target),
        &Changes::default(),
        &rules,
        &found.stats,
        found.names.as_ref(),
    )
    .map_err(storage)?;
    let mon = valid_mon(&stored(save, place))?;
    Ok((Some(evolved(species, target, names.mon(&mon)?)), place))
}

fn swap_items(save: &mut Save, swap: &Swap, sparse: bool) -> Result<()> {
    if !sparse {
        let mut changes: BTreeMap<String, Ledger> = BTreeMap::new();
        for (offer, sign) in swap.sides("item") {
            let (item, count) = (offer.int("item")?, offer.int("count")?);
            let pocket = bag_entry(save, item)?;
            let entries = changes
                .entry(pocket.key.into())
                .or_insert_with(|| ledger(&pocket.items));
            move_items(entries, item, sign * count, 999, pocket.size)?;
        }
        return save.set_bag(&changes).map_err(storage);
    }
    let base = gen5::bag_block(B2W2).0;
    for (offer, sign) in swap.sides("item") {
        let (item, count) = (offer.int("item")?, offer.int("count")?);
        let wanted = bag_entry(save, item)?;
        let pockets = save.bag().map_err(storage)?;
        let before = pockets.iter().take_while(|pocket| pocket.key != wanted.key);
        let start = base + before.map(|pocket| 4 * pocket.size).sum::<usize>();
        let raw = &mut body_mut(save)?.raw;
        let entries: Vec<(i64, i64)> = (0..wanted.size)
            .map(|slot| word(raw, start + 4 * slot).unwrap_or(0))
            .map(|entry| (i64::from(entry & 0xFFFF), i64::from(entry >> 16)))
            .collect();
        let slot = entries.iter().position(|(known, _)| *known == item);
        let old = slot.and_then(|slot| entries.get(slot)).map_or(0, |e| e.1);
        let total = old + sign * count;
        if !(0..=999).contains(&total) {
            return refuse("coop_trade_bad_item");
        }
        let slot = slot.or_else(|| entries.iter().position(|(known, _)| *known == 0));
        let slot = slot.ok_or_else(|| refused("coop_trade_bad_item"))?;
        let kept = if total == 0 { 0 } else { item as u32 };
        put_word(raw, start + 4 * slot, kept | (total as u32) << 16)?;
    }
    let block = gen5::bag_block(B2W2);
    body_mut(save)?.fix(block).map_err(storage)
}

fn exchange(
    save: &mut Save,
    names: &Names,
    swap: &Swap,
    evolutions: Option<&Evolutions>,
    sparse: bool,
) -> Result<(Option<Dict>, Vec<Change>)> {
    let mut affected = Vec::new();
    if swap.moves("money") {
        let balance = swap.balance(save.trainer().map_err(storage)?.money)?;
        if !(0..=MAX_MONEY).contains(&balance) {
            return refuse("coop_trade_bad_money");
        }
        save.set_money(balance).map_err(storage)?;
        affected.push(Change::Money);
    }
    if swap.moves("item") {
        swap_items(save, swap, sparse)?;
        affected.push(Change::Item);
    }
    let mut result = None;
    if swap.moves("pokemon") {
        let (found, place) = swap_pokemon(save, names, swap, evolutions)?;
        result = found;
        affected.push(Change::Pokemon {
            place,
            resize: place.is_party() && kind_of(swap.outgoing) != kind_of(swap.incoming),
        });
    }
    Ok((result, affected))
}

fn mirror(save: &mut Save) -> Result<Vec<u8>> {
    let raw = &mut body_mut(save)?.raw;
    let size = gen5::backup_at(B2W2);
    if raw.len() < 2 * size {
        return refuse("coop_trade_bad_save");
    }
    raw.copy_within(..size, size);
    Ok(raw.clone())
}

fn journal_words(record: &Dict) -> Result<Vec<Word>> {
    let words = record.get("words").as_list().unwrap_or(&[]).iter();
    words
        .map(|cell| {
            let part = |at: usize| cell.as_list()?.get(at)?.as_int();
            let narrow = |at| u32::try_from(part(at)?).ok();
            Some((usize::try_from(part(0)?).ok()?, narrow(1)?, narrow(2)?))
        })
        .collect::<Option<_>>()
        .ok_or(Error::Crash("journal"))
}

fn journal_regions(record: &Dict) -> Result<Vec<Region>> {
    let Some(regions) = record.find("regions") else {
        let selection = record.get("selection").as_dict();
        let selection = selection.ok_or(Error::Crash("journal"))?;
        return Ok(vec![Change::of(selection)?.region()]);
    };
    let regions = regions.as_list().unwrap_or(&[]).iter();
    regions
        .map(|region| {
            let part = |at: usize| usize::try_from(region.as_list()?.get(at)?.as_int()?).ok();
            let (at, len, mirror) = (part(0)?, part(1)?, part(2)?);
            (at < 0x26000 && len < 0x26000 && mirror < 0x94).then_some((at, len, mirror))
        })
        .collect::<Option<_>>()
        .ok_or(Error::Crash("journal"))
}

pub struct TradeFiles {
    directory: PathBuf,
    pub names: Names,
    evolutions: Cache<(PathBuf, i64), Evolutions>,
}

pub struct Trade<'a> {
    pub id: &'a str,
    pub session: &'a str,
    pub peer: &'a str,
    pub rom: &'a Path,
    pub game: &'a str,
    pub selection: Option<&'a Dict>,
}

impl TradeFiles {
    pub fn new(directory: &Path, resources: &Path) -> Self {
        Self {
            directory: directory.into(),
            names: Names::new(resources),
            evolutions: Cache::default(),
        }
    }

    pub(crate) fn file(&self, trade: &str, extension: &str) -> Result<PathBuf> {
        if !is_lower_hex(trade, 32) {
            return refuse("invalid");
        }
        Ok(self.directory.join(format!("{trade}.{extension}")))
    }

    pub fn get(&self, trade: &str) -> Result<Option<Dict>> {
        match std::fs::read(self.file(trade, "json")?) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            read => journal(&read.map_err(storage)?).map(Some),
        }
    }

    pub fn write(&self, record: &Dict) -> Result<()> {
        let path = self.file(record.str("trade")?, "json")?;
        atomic(&path, Value::from(record.clone()).dumps().as_bytes())
    }

    pub fn pending(&self, path: &Path) -> Result<Option<Dict>> {
        let wanted = save_identity(path);
        let entries = match std::fs::read_dir(&self.directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            entries => entries.map_err(storage)?,
        };
        for entry in entries {
            let path = entry.map_err(storage)?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let record = journal(&std::fs::read(&path).map_err(storage)?)?;
            if record.get("prepared").truthy() && normal_case(record.str("save")?) == wanted {
                return Ok(Some(record));
            }
        }
        Ok(None)
    }

    pub fn select(&self, trade: &Trade, live: Option<&[u8]>) -> Result<Option<Dict>> {
        let revision = bw2_coop_rom::verified_bw2_rom(trade.rom).map_err(storage)?;
        if revision.is_none_or(|revision| revision.game != trade.game) {
            return refuse("coop_incompatible_rom");
        }
        let path = real_path(trade.rom).with_extension("sav");
        if self.pending(&path)?.is_some() {
            return refuse("coop_trade_pending");
        }
        let offer = match trade.selection {
            None => None,
            Some(selection) => {
                let read = || std::fs::read(&path).map_err(storage);
                let data = live.map_or_else(read, |data| Ok(data.to_vec()))?;
                Some(selected(&open_bw2(&data)?, selection, live.is_none())?)
            }
        };
        let record = Dict::new()
            .with("trade", trade.id)
            .with("session", trade.session)
            .with("peer", trade.peer)
            .with("rom", trade.rom.to_string_lossy().into_owned())
            .with("save", path.to_string_lossy().into_owned())
            .with("selection", trade.selection.cloned())
            .with("offer", offer.clone());
        self.write(&record)?;
        Ok(offer)
    }

    pub fn prepare(
        &self,
        record: &mut Dict,
        state: &Dict,
        me: &str,
        live: Option<&[u8]>,
    ) -> Result<()> {
        if already_prepared(record, state)? {
            return Ok(());
        }
        let path = PathBuf::from(record.str("save")?);
        if self.pending(&path)?.is_some() {
            return refuse("coop_trade_pending");
        }
        let current = std::fs::read(&path).map_err(storage)?;
        let working = live.unwrap_or(&current);
        let mut save = open_bw2(working)?;
        let selection = record.get("selection").as_dict();
        let outgoing = offers(state, me);
        let offer = selection
            .map(|selection| selected(&save, selection, live.is_none()))
            .transpose()?;
        if !same_dict(offer.as_ref(), outgoing)
            || !same_dict(record.get("offer").as_dict(), outgoing)
        {
            return refuse("coop_trade_changed");
        }
        let incoming = offers(state, record.str("peer")?);
        if outgoing.or(incoming).is_none() {
            return refuse("coop_trade_empty");
        }
        let evolutions = if kind_of(incoming) == "pokemon" {
            let rom = PathBuf::from(record.str("rom")?);
            let key = (rom.clone(), path_stamp(&rom)?);
            Some(self.evolutions.get(key, || Evolutions::load(&rom))?)
        } else {
            None
        };
        let swap = Swap::new(selection, incoming, 24)?;
        let (result, affected) = exchange(
            &mut save,
            &self.names,
            &swap,
            evolutions.as_deref(),
            live.is_some(),
        )?;
        let mut regions: Vec<Region> = Vec::new();
        for change in &affected {
            if !regions.contains(&change.region()) {
                regions.push(change.region());
            }
        }
        let numbers = |(a, b, c): &Region| vec![*a as i64, *b as i64, *c as i64];
        let listed: Vec<Vec<i64>> = regions.iter().map(numbers).collect();
        record.set("regions", listed);
        if live.is_none() {
            for region in regions {
                check_region(&current, region)?;
            }
            let updated = mirror(&mut save)?;
            atomic(&self.file(record.str("trade")?, "new")?, &updated)?;
            record.set("before", digest(&current));
            record.set("after", digest(&updated));
        } else {
            let new = &body(&save)?.raw;
            let changes = affected.iter();
            let words: Vec<Word> = changes
                .flat_map(|change| change.words(working, new))
                .collect();
            if !matches(&current, &words, false) {
                return refuse("coop_trade_live_save");
            }
            record.set("words", words_value(&words));
        }
        record.set("prepared", true);
        record.set("revision", state.get("revision").clone());
        record.set("evolution", result);
        self.write(record)
    }

    pub fn words(record: &Dict) -> Result<Vec<Word>> {
        journal_words(record)
    }

    pub fn applied_live(&self, record: &mut Dict, token: &str, stamp: i64) -> Result<()> {
        record.set("live_token", token);
        record.set("live_stamp", stamp);
        self.write(record)
    }

    pub fn saved(&self, record: &Dict, token: &str) -> Result<bool> {
        let path = Path::new(record.str("save")?);
        let current = std::fs::read(path).map_err(storage)?;
        open_bw2(&current)?;
        for region in journal_regions(record)? {
            check_region(&current, region)?;
        }
        let words = journal_words(record)?;
        if matches(&current, &words, true) {
            return Ok(true);
        }
        Ok(record.get("live_token").equals_str(token)
            && path_stamp(path)? > record.int("live_stamp")?
            && !matches(&current, &words, false))
    }

    fn apply_patches(&self, record: &Dict, path: &Path, current: &[u8]) -> Result<()> {
        let words = journal_words(record)?;
        let regions = journal_regions(record)?;
        let mut save = open_bw2(current)?;
        for region in &regions {
            check_region(current, *region)?;
        }
        if matches(current, &words, true) {
            return Ok(());
        }
        if !matches(current, &words, false) {
            return refuse("coop_trade_save_changed");
        }
        let body = body_mut(&mut save)?;
        for (at, _, value) in words {
            put_word(&mut body.raw, at, value)?;
        }
        for region in regions {
            body.fix(region).map_err(storage)?;
        }
        let updated = mirror(&mut save)?;
        atomic(&self.file(record.str("trade")?, "backup")?, current)?;
        if std::fs::read(path).map_err(storage)? != current {
            return refuse("coop_trade_save_changed");
        }
        atomic(path, &updated)
    }

    pub fn apply(&self, record: &Dict) -> Result<()> {
        let path = Path::new(record.str("save")?);
        let current = std::fs::read(path).map_err(storage)?;
        if record.has("words") {
            return self.apply_patches(record, path, &current);
        }
        let found = digest(&current);
        if record.get("after").equals_str(&found) {
            return Ok(());
        }
        if !record.get("before").equals_str(&found) {
            return refuse("coop_trade_save_changed");
        }
        let trade = record.str("trade")?;
        let updated = std::fs::read(self.file(trade, "new")?).map_err(storage)?;
        if !record.get("after").equals_str(&digest(&updated)) {
            return refuse("coop_trade_bad_save");
        }
        atomic(&self.file(trade, "backup")?, &current)?;
        if std::fs::read(path).map_err(storage)? != current {
            return refuse("coop_trade_save_changed");
        }
        atomic(path, &updated)
    }

    pub fn finish(&self, record: &Dict) -> Result<()> {
        let trade = record.str("trade")?;
        for extension in ["json", "new"] {
            step();
            match std::fs::remove_file(self.file(trade, extension)?) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(storage(error))
                }
                _ => {}
            }
        }
        step();
        Ok(())
    }
}

pub(crate) fn already_prepared(record: &Dict, state: &Dict) -> Result<bool> {
    if !record.get("prepared").truthy() {
        return Ok(false);
    }
    if !record.get("revision").same(state.get("revision")) {
        return refuse("coop_trade_changed");
    }
    Ok(true)
}

fn words_value(words: &[Word]) -> Value {
    let words = words.iter();
    let words = words.map(|(at, old, new)| vec![*at as i64, i64::from(*old), i64::from(*new)]);
    words.collect::<Vec<_>>().into()
}

fn journal(raw: &[u8]) -> Result<Dict> {
    let text = std::str::from_utf8(raw).map_err(storage)?;
    match loads(text)? {
        Value::Dict(record) => Ok(record),
        _ => Err(Error::Crash("journal")),
    }
}
