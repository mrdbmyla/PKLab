use crate::cartridge::Core;
use crate::game::Reading;
use pklab_coop::partner::Screen;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sight {
    pub map: Option<(u8, u8)>,
    pub fighting: bool,
}

impl Sight {
    pub(crate) fn of(reading: &Reading) -> Self {
        match reading {
            Reading::Gen2(snapshot) => {
                snapshot
                    .0
                    .as_ref()
                    .map_or_else(Self::default, |field| Self {
                        map: field.position.map(|at| (at.group, at.map)),
                        fighting: field.battle.is_some(),
                    })
            }
            Reading::Gen3(snapshot) => Self {
                map: snapshot.position.map(|at| (at.group, at.map)),
                fighting: snapshot.fight.is_some(),
            },
        }
    }
}

pub trait Guest: Send {
    fn keys(&mut self, core: &mut dyn Core, keys: u32) -> u32;

    fn paint(&mut self, core: &mut dyn Core, sight: Sight, screen: &mut Screen);
}
