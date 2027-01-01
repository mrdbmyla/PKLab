use super::reader::{Reader, Snapshot};
use super::Game;
use crate::live::Host;

const LOCATE_EVERY: f64 = 0.5;
const LOST_AFTER: f64 = 3.0;

#[derive(Default)]
pub struct Watch {
    pub reader: Option<Reader>,
    game: Option<&'static Game>,
    party: Option<u32>,
    located: f64,
    lost: Option<f64>,
    fighting: bool,
}

impl Watch {
    pub fn game(&self) -> Option<&'static Game> {
        self.game
    }

    pub fn party(&self) -> Option<u32> {
        self.party
    }

    pub fn player(&mut self) -> Option<(&mut Reader, u32)> {
        self.reader.as_mut().zip(self.party)
    }

    pub fn tick(
        &mut self,
        ram: &[u8],
        shiny_threshold: u32,
        host: &mut dyn Host,
        now: f64,
    ) -> Option<Snapshot> {
        if self.reader.is_none() {
            if now - self.located < LOCATE_EVERY {
                return None;
            }
            self.located = now;
            self.game = Game::detect(ram);
            let game = self.game?;
            let reader = Reader::locate(ram, game, shiny_threshold)?;
            let place = if game.gen == 4 {
                format!("pointeur de sauvegarde à 0x{:08X}", reader.anchor())
            } else {
                let moved = i64::from(reader.anchor()) - i64::from(game.root);
                let sign = if moved < 0 { '-' } else { '+' };
                format!("decalage {sign}{:#x}", moved.unsigned_abs())
            };
            host.log(&format!("[NDS] {} : {place}", game.key));
            self.reader = Some(reader);
        }
        let reader = self.reader.as_mut()?;
        reader.shiny_threshold = shiny_threshold;
        let game = reader.game;
        let Some(snapshot) = reader.snapshot(ram, &mut || host.battle_texts(game), now) else {
            match self.lost {
                None => self.lost = Some(now),
                Some(since) if now - since > LOST_AFTER => {
                    host.log("[NDS] données illisibles depuis 3s, nouvelle localisation");
                    self.reader = None;
                    self.party = None;
                    self.lost = None;
                }
                Some(_) => {}
            }
            return None;
        };
        self.lost = None;
        self.party = Some(snapshot.party_at);
        let fighting = !snapshot.foes.is_empty();
        if fighting != self.fighting {
            self.fighting = fighting;
            host.log(if self.fighting {
                "[NDS] début de combat"
            } else {
                "[NDS] fin de combat"
            });
        }
        Some(snapshot)
    }
}
