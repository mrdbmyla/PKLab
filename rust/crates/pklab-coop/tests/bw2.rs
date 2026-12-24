use pklab_coop::bw2::field::{Active, Field, Mem};
use pklab_coop::bw2::hook::{
    Call, Hook, COMPARE, COMPARE_STORE, FRAME_CALL, ORIGINAL_CALL, PARTNER_CALL, PAYLOAD, REQUEST,
    SCRATCH, STORY_SCRATCH, SYSTEM_SLOT,
};
use pklab_coop::bw2::party::{project, Member, Party};
use pklab_coop::bw2::story::{story, Orders};
use pklab_coop::bw2::wins::Blocks;
use pklab_live::nds::{MainRam, BASE, SIZE};
use pklab_net::pose::Pose;
use pklab_net::trade::LiveStory;
use pklab_rom::bw2_coop_rom::Bw2Rom;
use proptest::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use std::time::Duration;

const FIELD: u32 = 0x0220_0000;
const SLOTS: u32 = 0x0223_1000;
const SAVE: u32 = 0x0228_0000;
const MANAGER: u32 = 0x0223_0000;
const TICK: f64 = 1.0 / 60.0;

static GOLDEN: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("golden/coop_bw2.json")).unwrap());

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn int(value: &Value) -> i64 {
    value.as_i64().unwrap()
}

fn rom(game: &str, native: bool) -> Bw2Rom {
    let black = game == "POKEMON B2";
    let code = if black { *b"IREF" } else { *b"IRDF" };
    Bw2Rom {
        game: game.into(),
        code: if native { code } else { *b"IRXX" },
        field_marker: if black { 0x021804D8 } else { 0x021804F8 },
        actor_template: if black { 0x021CFCE0 } else { 0x021CFCF4 },
        spawn: if black { 0x02166885 } else { 0x021668A5 },
        move_: if black { 0x02167BDD } else { 0x02167BFD },
        remove: if black { 0x02166951 } else { 0x02166971 },
        field_bss: 0x021D0000,
        field_bss_size: 0x400,
    }
}

struct Game {
    ram: Vec<u8>,
    writes: Vec<(u32, Vec<u8>)>,
    rom: Bw2Rom,
}

impl MainRam for Game {
    fn bytes(&self) -> &[u8] {
        &self.ram
    }

    fn write(&mut self, offset: usize, data: &[u8]) {
        self.writes.push((BASE + offset as u32, data.to_vec()));
        self.ram[offset..offset + data.len()].copy_from_slice(data);
    }
}

impl Game {
    fn new(game: &str, native: bool, fixed: bool) -> Self {
        let key = format!("{game}|{}|{}", u8::from(native), u8::from(fixed));
        let mut found = Self {
            ram: vec![0; SIZE],
            writes: vec![],
            rom: rom(game, native),
        };
        for poke in GOLDEN["pokes"][&key].as_array().unwrap() {
            found.poke(int(&poke[0]) as u32, &unhex(poke[1].as_str().unwrap()));
        }
        found
    }

    fn poke(&mut self, at: u32, data: &[u8]) {
        let at = (at - BASE) as usize;
        self.ram[at..at + data.len()].copy_from_slice(data);
    }

    fn word(&self, at: u32) -> u32 {
        Mem(&self.ram).u32(at).unwrap()
    }

    fn bytes_at(&self, at: u32, len: usize) -> Vec<u8> {
        Mem(&self.ram).bytes(at, len).unwrap().to_vec()
    }

    fn run(&mut self) {
        if self.word(REQUEST) != 1 || self.bytes_at(FRAME_CALL, 4) != PARTNER_CALL {
            return;
        }
        let [who, payload, direction, function, _, gait] =
            [1, 2, 3, 4, 5, 6].map(|k| self.word(REQUEST + 4 * k));
        let mut result = 0;
        match function as usize {
            at if at == self.rom.spawn => {
                let id = self.bytes_at(payload, 2);
                let free = (0..8).map(|k| SLOTS + 0x100 * k);
                let free = free.into_iter().find(|at| self.word(*at) & 1 == 0);
                if let Some(at) = free {
                    self.poke(at, &[0; 0x100]);
                    self.poke(at, &[1]);
                    self.poke(at + 8, &id);
                    self.poke(at + 0xC, &[0xE7]);
                    self.poke(at + 0x84, &0x0226_0000_u32.to_le_bytes());
                    self.poke(at + 0x88, &MANAGER.to_le_bytes());
                    result = at;
                }
            }
            at if at == self.rom.move_ => {
                let place = self.bytes_at(payload, 12);
                self.poke(who + 0x44, &place);
                self.poke(who + 0x18, &(direction as u16).to_le_bytes());
            }
            at if at == self.rom.remove => self.poke(who, &[0; 4]),
            _ => {
                let own = if function == COMPARE | 1 { 0 } else { 36 };
                let records: Vec<[u32; 3]> = (0..direction)
                    .map(|k| [0, 4, 8].map(|part| self.word(payload + own + 12 * k + part)))
                    .collect();
                if records.iter().all(|[at, old, _]| self.word(*at) == *old) {
                    for [at, _, new] in records {
                        self.poke(at, &new.to_le_bytes());
                    }
                    result = 1;
                }
            }
        }
        self.poke(REQUEST + 20, &result.to_le_bytes());
        if gait != 0 {
            self.poke(who + 0x2A, &(gait as u16 - 1).to_le_bytes());
        }
        self.poke(REQUEST, &2u32.to_le_bytes());
    }

    fn field(&self) -> Field {
        Field::new(self.rom.clone()).unwrap()
    }

    fn log(&self) -> Vec<(u32, String)> {
        let log = self.writes.iter();
        log.map(|(at, data)| (*at, hex(data))).collect()
    }
}

fn wanted_log(value: &Value) -> Vec<(u32, String)> {
    let log = value.as_array().unwrap().iter();
    log.map(|write| {
        (
            int(&write[0]) as u32,
            write[1].as_str().unwrap().to_string(),
        )
    })
    .collect()
}

fn pose_of(values: &[Value]) -> Pose {
    let value = |k: usize| int(&values[k]) as i32;
    Pose {
        zone: value(0),
        x: value(1),
        height: value(2),
        z: value(3),
        facing: value(4) as u8,
        gait: Some(value(5) as u8),
        cap: None,
        battle: false,
    }
}

fn no_orders() -> Orders {
    story(Duration::ZERO).1
}

#[test]
fn reads_the_field_like_python() {
    let cases = GOLDEN["field"].as_array().unwrap();
    let mut seen = 0;
    for case in cases {
        let native = case["native"].as_bool().unwrap();
        let mut game = Game::new(case["game"].as_str().unwrap(), native, true);
        for change in case["changes"].as_array().unwrap() {
            game.poke(int(&change[0]) as u32, &unhex(change[1].as_str().unwrap()));
        }
        let wanted = case["found"].as_array().map(|found| Active {
            field: int(&found[0]) as u32,
            actor: int(&found[1]) as u32,
            pose: pose_of(&found[2..]),
        });
        seen += usize::from(wanted.is_some());
        assert_eq!(game.field().read(&game.ram, 10.0), wanted, "{case}");
    }
    assert!(seen > 100 && seen < cases.len());
}

#[test]
fn drives_a_partner_with_the_same_writes_as_python() {
    for case in GOLDEN["party"].as_array().unwrap() {
        let (native, fixed) = (case["native"] == true, case["static"] == true);
        let mut game = Game::new(case["game"].as_str().unwrap(), native, fixed);
        let mut party = Party::new(game.field(), fixed, no_orders());
        let mut now = 20.0;
        for step in case["steps"].as_array().unwrap() {
            now += 0.075;
            let member = Member {
                peer: "a".into(),
                seat: 2,
                pose: step.as_array().map(|pose| pose_of(pose)),
            };
            party.receive(vec![member], now);
            for _ in 0..8 {
                now += TICK;
                party.frame(&mut game, now).unwrap();
                game.run();
            }
        }
        for _ in 0..8 {
            now += TICK;
            party.frame(&mut game, now).unwrap();
            game.run();
        }
        assert_eq!(game.log(), wanted_log(&case["writes"]), "{fixed} {native}");
        let slots = Sha256::digest(game.bytes_at(SLOTS, 0x800));
        assert_eq!(hex(&slots), case["slots"].as_str().unwrap());
        assert!(party.is_gone(&game));
    }
}

#[test]
fn projects_the_partner_to_the_same_bits() {
    let mut game = Game::new("POKEMON B2", true, true);
    let mut seen = 0;
    for case in GOLDEN["project"].as_array().unwrap() {
        let ints = |value: &Value| -> Vec<u8> {
            let values = value.as_array().unwrap().iter();
            values
                .flat_map(|value| (int(value) as i32).to_le_bytes())
                .collect()
        };
        game.poke(0x0224_0100, &ints(&case[0]));
        game.poke(SLOTS + 0x144, &ints(&case[1]));
        let battle = case[2].as_bool().unwrap();
        let found = project(Mem(&game.ram), FIELD, SLOTS + 0x100, battle);
        let bits = found.map(|(x, y)| [hex(&x.to_le_bytes()), hex(&y.to_le_bytes())]);
        let wanted = case[3].as_array();
        let wanted = wanted.map(|pair| [0, 1].map(|k| pair[k].as_str().unwrap().to_string()));
        seen += usize::from(wanted.is_some());
        assert_eq!(bits, wanted, "{case}");
    }
    assert!(seen > 50, "{seen}");
}

#[test]
fn shares_gym_wins_like_python() {
    let mut refused = 0;
    for case in GOLDEN["wins"].as_array().unwrap() {
        let blocks = Blocks {
            events: unhex(case["events"].as_str().unwrap()),
            badges: int(&case["badges"]) as u32,
            pocket: unhex(case["pocket"].as_str().unwrap()),
        };
        let texts = |value: &Value| -> Option<Vec<String>> {
            let list = value.as_array()?.iter();
            Some(list.map(|text| text.as_str().unwrap().into()).collect())
        };
        let wins = blocks.wins();
        let wins = wins.map(|wins| wins.into_iter().map(String::from).collect());
        assert_eq!(wins, texts(&case["wins"]));
        let shared = texts(&case["shared"]).unwrap();
        let shared: Vec<&str> = shared.iter().map(String::as_str).collect();
        let medal = Some(int(&case["medal"]) as u32);
        match blocks.received(SAVE, medal, &shared) {
            Err(error) => {
                refused += 1;
                assert_eq!(case["error"], error.to_string());
            }
            Ok(records) => {
                assert_eq!(case["error"], Value::Null);
                let wanted = case["records"].as_array().map(|records| {
                    let records = records.iter().skip(6);
                    records
                        .map(|record| [0, 1, 2].map(|k| int(&record[k]) as u32))
                        .collect::<Vec<_>>()
                });
                assert_eq!(records, wanted);
            }
        }
    }
    assert!(refused > 20, "{refused}");
}

#[test]
fn applies_a_trade_through_the_game_like_python() {
    for case in GOLDEN["trade"].as_array().unwrap() {
        let fixed = case["static"] == true;
        let mut game = Game::new("POKEMON B2", true, fixed);
        let words: Vec<(usize, u32, u32)> = case["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| {
                let value = |k: usize| int(&word[k]) as u32;
                (value(0) as usize, value(1), value(2))
            })
            .collect();
        for (offset, old, new) in &words {
            let value = if case["applied"] == true { new } else { old };
            game.poke(SAVE + *offset as u32, &value.to_le_bytes());
        }
        for change in case["changes"].as_array().unwrap() {
            game.poke(int(&change[0]) as u32, &unhex(change[1].as_str().unwrap()));
        }
        let (story, orders) = story(Duration::from_secs(20));
        let mut party = Party::new(game.field(), fixed, orders);
        let (snapshot, outcome) = std::thread::scope(|scope| {
            let caller = scope.spawn(|| {
                let snapshot = match story.snapshot() {
                    Ok(raw) => hex(&Sha256::digest(raw)),
                    Err(error) => error.to_string(),
                };
                (
                    snapshot,
                    story.apply(&words).map_err(|error| error.to_string()),
                )
            });
            let mut now = 0.0;
            while !caller.is_finished() {
                now += TICK;
                party.frame(&mut game, now).unwrap();
                game.run();
                std::thread::yield_now();
            }
            caller.join().unwrap()
        });
        assert_eq!(case["snapshot"], snapshot);
        assert_eq!(
            case["outcome"].as_str(),
            outcome.err().as_deref(),
            "{}",
            case["changes"]
        );
        for _ in 0..4 {
            party.frame(&mut game, 0.0).unwrap();
        }
        assert_eq!(game.log(), wanted_log(&case["writes"]));
    }
}

fn hook(fixed: bool) -> (Game, Hook, (u32, u32)) {
    let mut game = Game::new("POKEMON B2", true, true);
    if !fixed {
        game.poke(FRAME_CALL, &ORIGINAL_CALL);
        game.poke(SCRATCH, &[0; 256]);
    }
    let mut hook = Hook::new(game.field(), fixed);
    let active = hook.field.read(&game.ram, 0.0).unwrap();
    (game, hook, active.scene())
}

fn spawn(scene: (u32, u32), game: &Game) -> Call<'static> {
    Call {
        scene,
        function: game.rom.spawn as u32,
        actor: MANAGER,
        payload: &[0; 36],
        direction: 0,
        scratch: STORY_SCRATCH,
    }
}

#[test]
fn a_fixed_hook_never_falls_back_to_patching_live_code() {
    let (mut game, mut hook, scene) = hook(true);
    game.poke(FRAME_CALL, &ORIGINAL_CALL);
    let call = spawn(scene, &game);
    assert!(hook.call(&mut game, &call).is_err());
    assert!(hook.store(&mut game, scene, &[[SAVE, 7, 9]]).is_err());
    assert!(game.writes.is_empty());
}

#[test]
fn a_fixed_hook_only_writes_data() {
    let (mut game, mut hook, scene) = hook(true);
    let code = game.bytes_at(SCRATCH, 0xFC);
    let call = spawn(scene, &game);
    assert!(hook.call(&mut game, &call).unwrap());
    game.run();
    assert_eq!(hook.step(&mut game), Some(Ok(SLOTS + 0x100)));
    game.poke(SAVE, &7u32.to_le_bytes());
    assert!(hook.store(&mut game, scene, &[[SAVE, 7, 9]]).unwrap());
    game.run();
    assert_eq!(hook.step(&mut game), Some(Ok(1)));
    assert!(hook.clear(&mut game).unwrap());
    for (at, data) in &game.writes {
        assert!(*at >= SYSTEM_SLOT && *at as usize + data.len() <= SCRATCH as usize + 0x800);
    }
    assert_eq!(game.word(SAVE), 9);
    assert_eq!(game.bytes_at(SCRATCH, 0xFC), code);
}

#[test]
fn a_busy_or_damaged_hook_is_never_overwritten() {
    let (mut game, mut hook, scene) = hook(true);
    for status in [1u32, 4] {
        game.poke(REQUEST, &status.to_le_bytes());
        assert!(hook.store(&mut game, scene, &[[SAVE, 7, 9]]).is_err());
    }
    game.poke(REQUEST, &[0; 4]);
    game.poke(COMPARE, &[0; 2]);
    assert!(hook.store(&mut game, scene, &[[SAVE, 7, 9]]).is_err());
    assert!(game.writes.is_empty());
}

#[test]
fn the_live_hook_restores_the_original_call() {
    let (mut game, mut hook, scene) = hook(false);
    game.poke(SAVE, &7u32.to_le_bytes());
    assert!(hook.store(&mut game, scene, &[[SAVE, 7, 9]]).unwrap());
    assert_eq!(game.bytes_at(PAYLOAD, 36), COMPARE_STORE);
    game.run();
    assert_eq!(hook.step(&mut game), Some(Ok(1)));
    for _ in 0..3 {
        assert!(!hook.is_free());
        assert_eq!(hook.step(&mut game), None);
    }
    assert!(hook.is_free());
    assert_eq!(game.word(SAVE), 9);
    assert_eq!(game.bytes_at(FRAME_CALL, 4), ORIGINAL_CALL);
    assert_eq!(game.bytes_at(SCRATCH, 0x800), [0; 0x800]);
}

#[test]
fn a_timed_out_command_does_not_run_later() {
    let (mut game, mut hook, scene) = hook(true);
    assert!(hook.store(&mut game, scene, &[[SAVE, 7, 9]]).unwrap());
    let answer = (0..100).find_map(|_| hook.step(&mut game));
    let answer = answer.unwrap().unwrap_err();
    assert!(answer.contains("did not finish"));
    assert_eq!(game.word(REQUEST), 0);
}

#[test]
fn an_order_given_up_by_its_caller_is_never_applied() {
    let mut game = Game::new("POKEMON B2", true, true);
    let (story, orders) = story(Duration::from_millis(5));
    let mut party = Party::new(game.field(), true, orders);
    game.poke(SAVE + 0x18E08, &7u32.to_le_bytes());
    assert_eq!(
        story.apply(&[(0x18E08, 7, 9)]).unwrap_err().to_string(),
        "coop_trade_live_field"
    );
    for image in 0..5 {
        party.frame(&mut game, f64::from(image)).unwrap();
        game.run();
    }
    assert_eq!(game.word(SAVE + 0x18E08), 7);
}

#[test]
fn every_partner_gets_its_own_actor_and_extra_ones_are_removed() {
    for fixed in [true, false] {
        let mut game = Game::new("POKEMON B2", true, fixed);
        let mut party = Party::new(game.field(), fixed, no_orders());
        let member = |seat: u8, x: i32| Member {
            peer: format!("p{seat}"),
            seat,
            pose: Some(Pose {
                zone: 489,
                x: x << 16,
                z: 12 << 16,
                facing: 1,
                gait: Some(0),
                ..Pose::default()
            }),
        };
        let members = |x: i32| vec![member(1, x), member(2, x + 1), member(3, x + 2)];
        let mut now = 1.0;
        let mut play = |party: &mut Party, game: &mut Game, images: usize| {
            for _ in 0..images {
                now += TICK;
                party.frame(game, now).unwrap();
                game.run();
            }
            now
        };
        for x in 9..14 {
            let now = play(&mut party, &mut game, 30);
            party.receive(members(x), now);
        }
        play(&mut party, &mut game, 200);
        let shown = |game: &Game| -> Vec<(u16, i32)> {
            let mut found: Vec<(u16, i32)> = (1..8)
                .map(|k| SLOTS + 0x100 * k)
                .filter(|at| game.word(*at) & 1 != 0)
                .map(|at| (game.word(at + 8) as u16, game.word(at + 0x44) as i32 >> 16))
                .collect();
            found.sort_unstable();
            found
        };
        assert_eq!(
            shown(&game),
            [(0xFA, 15), (0xFB, 14), (0xFC, 13)],
            "{fixed}"
        );
        assert_eq!(party.heads(&game.ram).len(), 3);
        let copy = game.bytes_at(SLOTS + 0x100, 0x100);
        game.poke(SLOTS + 0x500, &copy);
        play(&mut party, &mut game, 120);
        assert_eq!(shown(&game).len(), 3, "{fixed}");
        party.leave(now);
        for _ in 0..200 {
            party.frame(&mut game, now).unwrap();
            game.run();
        }
        assert!(shown(&game).is_empty() && party.is_gone(&game), "{fixed}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn hostile_memory_and_poses_never_panic(
        fill in prop::sample::select(vec![0u8, 0xFF, 0x02]),
        len in prop::sample::select(vec![0usize, 0x100, 0x5344, SIZE - 1, SIZE]),
        pokes in prop::collection::vec((0usize..60, any::<u32>()), 0..12),
        poses in prop::collection::vec(any::<(i32, i32, i32, i32, u8, Option<u8>, bool, u8)>(), 0..6),
        clean in any::<bool>(),
        fixed in any::<bool>(),
    ) {
        let mut game = Game::new("POKEMON B2", true, fixed);
        let spots = GOLDEN["pokes"]["POKEMON B2|1|1"].as_array().unwrap();
        for (spot, value) in pokes {
            game.poke(int(&spots[spot % spots.len()][0]) as u32, &value.to_le_bytes());
        }
        if !clean {
            game.ram = vec![fill; len];
        }
        let mut party = Party::new(game.field(), fixed, no_orders());
        let members = poses.iter().map(|(zone, x, height, z, facing, gait, battle, seat)| Member {
            peer: "x".into(),
            seat: *seat % 5,
            pose: Some(Pose {
                zone: if clean { 489 } else { *zone },
                x: *x,
                height: *height,
                z: *z,
                facing: *facing,
                gait: *gait,
                cap: None,
                battle: *battle,
            }),
        });
        party.receive(members.collect(), 0.0);
        for image in 0..12 {
            let _ = party.frame(&mut game, f64::from(image) * 0.2);
            party.heads(&game.ram);
            party.local_head(&game.ram);
            if game.ram.len() == SIZE && clean {
                let status = game.word(REQUEST);
                if status == 1 {
                    game.poke(REQUEST, &2u32.to_le_bytes());
                }
            }
        }
    }
}
