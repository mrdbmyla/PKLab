use crate::bytes::{bits, set_bit};
use crate::data::{chosen_table, SpeciesTable, GENDER};
use crate::error::Result;
use crate::family::{dex_max, Family};
use crate::gen4::Block;
use crate::gen5;
use crate::save::{Body, Save};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dex {
    pub max: u32,
    pub seen: BTreeSet<u32>,
    pub caught: BTreeSet<u32>,
}

impl Dex {
    pub fn to_json(&self) -> Value {
        json!({"max": self.max, "seen": self.seen, "caught": self.caught})
    }
}

struct Genders {
    caught: usize,
    seen: usize,
    stride: usize,
}

fn gen3_seen(family: Family) -> [usize; 2] {
    match family {
        Family::E => [0x988, 0x3B24],
        Family::Frlg => [0x5F8, 0x3A18],
        _ => [0x938, 0x3A8C],
    }
}

fn read_genders(raw: &[u8], places: &Genders, max: u32) -> Result<(BTreeSet<u32>, BTreeSet<u32>)> {
    let mut seen = BTreeSet::new();
    for k in 0..4 {
        seen.extend(bits(raw, places.seen + places.stride * k, max)?);
    }
    Ok((bits(raw, places.caught, max)?, seen))
}

fn write_genders(
    raw: &mut [u8],
    places: &Genders,
    dex: &Dex,
    old: &BTreeSet<u32>,
    female: impl Fn(u32) -> bool,
) -> Result<()> {
    for number in 1..=dex.max {
        set_bit(raw, places.caught, number, dex.caught.contains(&number))?;
        let seen = dex.seen.contains(&number);
        if seen && old.contains(&number) {
            continue;
        }
        let shown = usize::from(female(number));
        for k in 0..8 {
            let on = seen && (k == shown || k == shown + 4);
            set_bit(raw, places.seen + places.stride * k, number, on)?;
        }
    }
    Ok(())
}

fn numbers(list: &[i64], max: u32) -> BTreeSet<u32> {
    list.iter()
        .filter(|number| (1..=i64::from(max)).contains(number))
        .map(|number| *number as u32)
        .collect()
}

impl Save {
    fn dex_max(&self) -> u32 {
        match &self.body {
            Body::Ctr(save) => save.dex_max,
            _ => dex_max(self.gen()),
        }
    }

    fn genders(&self) -> Result<Option<Genders>> {
        Ok(match &self.body {
            Body::Gen5(save) => {
                let at = save.dex_at()? + 8;
                Some(Genders {
                    caught: at,
                    seen: at + 0x54,
                    stride: 0x54,
                })
            }
            Body::Ctr(save) if save.gen == 6 => Some(Genders {
                caught: save.dex_at + 8,
                seen: save.dex_at + 8 + 0x60,
                stride: 0x60,
            }),
            Body::Ctr(save) => Some(Genders {
                caught: save.dex_at + 0x88,
                seen: save.dex_at + 0x88 + 0x68,
                stride: 0x8C,
            }),
            _ => None,
        })
    }

    pub fn dex(&self) -> Result<Dex> {
        let max = self.dex_max();
        let (caught, seen) = match &self.body {
            Body::Gen2(save) => {
                let layout = save.layout();
                (
                    bits(&save.raw, save.at(layout.caught), max)?,
                    bits(&save.raw, save.at(layout.seen), max)?,
                )
            }
            Body::Gen3(save) => (
                bits(save.section(0), 0x28, max)?,
                bits(save.section(0), 0x5C, max)?,
            ),
            Body::Gen4(save) => {
                let at = save.dex_at()?;
                (
                    bits(&save.raw, at + 4, max)?,
                    bits(&save.raw, at + 0x44, max)?,
                )
            }
            Body::Gen5(gen5::Gen5 { raw, .. }) | Body::Ctr(crate::ctr::Ctr { raw, .. }) => {
                match self.genders()? {
                    Some(places) => read_genders(raw, &places, max)?,
                    None => Default::default(),
                }
            }
        };
        Ok(Dex {
            max,
            seen: seen.union(&caught).copied().collect(),
            caught,
        })
    }

    pub fn set_dex(
        &mut self,
        seen: &[i64],
        caught: &[i64],
        table: Option<&SpeciesTable>,
    ) -> Result<()> {
        let max = self.dex_max();
        let caught = numbers(caught, max);
        let dex = Dex {
            max,
            seen: numbers(seen, max).union(&caught).copied().collect(),
            caught,
        };
        let table = chosen_table(self.gen(), table);
        let female = |number: u32| table.get(&number).is_some_and(|stats| stats[GENDER] == 254);
        let old = self.dex()?.seen;
        let family = self.item_family();
        let genders = self.genders()?;
        match &mut self.body {
            Body::Gen2(save) => {
                let layout = save.layout();
                for (at, marked) in [(layout.caught, &dex.caught), (layout.seen, &dex.seen)] {
                    let at = save.at(at);
                    for number in 1..=max {
                        set_bit(&mut save.raw, at, number, marked.contains(&number))?;
                    }
                }
                Ok(())
            }
            Body::Gen3(save) => {
                for number in 1..=max {
                    let seen = dex.seen.contains(&number);
                    set_bit(
                        save.section_mut(0),
                        0x28,
                        number,
                        dex.caught.contains(&number),
                    )?;
                    set_bit(save.section_mut(0), 0x5C, number, seen)?;
                    for at in gen3_seen(family) {
                        set_bit(save.section_mut(1 + at / 3968), at % 3968, number, seen)?;
                    }
                }
                let copies = gen3_seen(family).map(|at| 1 + at / 3968);
                for id in BTreeSet::from([0, 1]).union(&BTreeSet::from(copies)) {
                    save.fix(*id)?;
                }
                Ok(())
            }
            Body::Gen4(save) => {
                let at = save.dex_at()?;
                for number in 1..=max {
                    let seen = dex.seen.contains(&number);
                    set_bit(&mut save.raw, at + 4, number, dex.caught.contains(&number))?;
                    set_bit(&mut save.raw, at + 0x44, number, seen)?;
                    if !seen || !old.contains(&number) {
                        for shown in [0x84, 0xC4] {
                            set_bit(&mut save.raw, at + shown, number, seen && female(number))?;
                        }
                    }
                }
                save.fix(Block::General)
            }
            Body::Gen5(save) => {
                if let Some(places) = genders {
                    write_genders(&mut save.raw, &places, &dex, &old, female)?;
                }
                save.fix(gen5::dex_block(save.family))
            }
            Body::Ctr(save) => match genders {
                Some(places) => write_genders(&mut save.raw, &places, &dex, &old, female),
                None => Ok(()),
            },
        }
    }
}
