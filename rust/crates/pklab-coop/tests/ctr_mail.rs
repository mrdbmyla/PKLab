use pklab_coop::ctr::mail::{address, friends, Postman, CAPACITY, HEADER, SIZE};
use pklab_coop::ctr::Walker;
use pklab_coop::place::map_code;
use pklab_live::ctr::{Memory, Span, Spot};
use pklab_net::pose::Pose;

const AT: u32 = 0x1000;

struct Ram {
    bytes: Vec<u8>,
    writes: usize,
    is_locked: bool,
}

impl Ram {
    fn holding(header: &[u8]) -> Self {
        let mut bytes = vec![0; SIZE];
        bytes[..header.len()].copy_from_slice(header);
        Self {
            bytes,
            writes: 0,
            is_locked: false,
        }
    }

    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes[at..at + 4].try_into().unwrap())
    }
}

impl Memory for Ram {
    fn read(&mut self, spans: &[Span]) -> Vec<Option<Vec<u8>>> {
        let read = |&(at, size): &Span| {
            let from = at.checked_sub(AT)? as usize;
            self.bytes.get(from..from + size).map(<[u8]>::to_vec)
        };
        spans.iter().map(read).collect()
    }

    fn write(&mut self, at: u32, raw: &[u8]) -> bool {
        if self.is_locked {
            return false;
        }
        let from = (at - AT) as usize;
        self.bytes[from..from + raw.len()].copy_from_slice(raw);
        self.writes += 1;
        true
    }
}

fn spot(zone: u16, x: f32) -> Spot {
    Spot {
        zone,
        point: [x, 2.0, 30.0],
        is_girl: false,
    }
}

fn pose(zone: u16, x: f32) -> Pose {
    let mut walker = Walker::default();
    let mut before = spot(zone, x);
    before.point[2] -= 18.0;
    walker.pose(Some(before));
    walker.pose(Some(spot(zone, x))).unwrap()
}

fn far(players: &[(&str, Pose)]) -> Vec<(String, Pose)> {
    let players = players.iter();
    players
        .map(|(peer, pose)| ((*peer).to_owned(), pose.clone()))
        .collect()
}

#[test]
fn only_the_game_with_a_planned_address_has_a_mailbox() {
    assert_eq!(address("POKEMON OR"), Some(0x006A_F100));
    assert_eq!(address("POKEMON AS"), Some(0x006A_F100));
    assert_eq!(address("POKEMON Y"), Some(0x0066_1100));
    assert_eq!(address("POKEMON X"), Some(0x0066_1100));
    assert_eq!(address("POKEMON S"), Some(0x006A_4100));
    assert_eq!(address("POKEMON M"), Some(0x006A_4100));
    assert_eq!(address("POKEMON US"), Some(0x006D_5100));
    assert_eq!(address("POKEMON UM"), Some(0x006D_5100));
    assert_eq!(address("CRYSTAL"), None);
}

#[test]
fn mailbox_preserves_the_remote_running_gait_with_facing() {
    let mut running = pose(6, 1.0);
    running.gait = Some(2);
    let facing = running.facing;
    let friends = friends(Some(spot(6, 0.0)), &far(&[("a", running)]));
    let mut ram = Ram::holding(&HEADER);
    assert!(Postman::default().deliver(&mut ram, AT, &friends));
    assert_eq!(ram.bytes[22] & 3, facing);
    assert_eq!(ram.bytes[22] >> 2, 2);
}

#[test]
fn mailbox_preserves_the_remote_walking_gait_with_facing() {
    let mut walking = pose(6, 1.0);
    walking.gait = Some(1);
    let facing = walking.facing;
    let friends = friends(Some(spot(6, 0.0)), &far(&[("a", walking)]));
    let mut ram = Ram::holding(&HEADER);
    assert!(Postman::default().deliver(&mut ram, AT, &friends));
    assert_eq!(ram.bytes[22] & 3, facing);
    assert_eq!(ram.bytes[22] >> 2, 1);
}

#[test]
fn mailbox_updates_gait_between_remote_steps() {
    let mut walking = pose(6, 1.0);
    walking.gait = Some(1);
    let mut postman = Postman::default();
    let mut ram = Ram::holding(&HEADER);
    assert!(postman.deliver(
        &mut ram,
        AT,
        &friends(Some(spot(6, 0.0)), &far(&[("a", walking)])),
    ));
    let mut running = pose(6, 2.0);
    running.gait = Some(2);
    assert!(postman.deliver(
        &mut ram,
        AT,
        &friends(Some(spot(6, 0.0)), &far(&[("a", running)])),
    ));
    assert_eq!(ram.bytes[22] >> 2, 2);
}

#[test]
fn nothing_is_written_into_a_game_that_does_not_carry_the_mailbox() {
    let friends = friends(Some(spot(6, 0.0)), &far(&[("a", pose(6, 1.0))]));
    let mut old = HEADER;
    old[4] = 0;
    let mut small = HEADER;
    small[6] = 1;
    for header in [[0; 8], old, small] {
        let mut ram = Ram::holding(&header);
        assert!(!Postman::default().deliver(&mut ram, AT, &friends));
        assert_eq!(ram.writes, 0);
    }
    let mut ram = Ram::holding(&HEADER);
    assert!(!Postman::default().deliver(&mut ram, 0x9000, &friends));
    assert_eq!(ram.writes, 0);
    ram.is_locked = true;
    assert!(!Postman::default().deliver(&mut ram, AT, &friends));
}

#[test]
fn a_friend_is_written_after_the_header_with_a_beat() {
    let friends = friends(Some(spot(6, 0.0)), &far(&[("alice", pose(6, 12.5))]));
    let mut ram = Ram::holding(&HEADER);
    let mut postman = Postman::default();
    assert!(postman.deliver(&mut ram, AT, &friends));
    assert_eq!(&ram.bytes[..8], HEADER);
    assert_eq!((ram.word(8), ram.word(12)), (1, 1));
    assert_ne!(ram.word(16), 0);
    assert_eq!(&ram.bytes[20..24], [6, 0, 1, 0]);
    let point = [12.5_f32, 2.0, 30.0].map(f32::to_le_bytes).concat();
    assert_eq!(&ram.bytes[24..36], point);
    assert!(ram.bytes[36..].iter().all(|byte| *byte == 0));
    assert!(postman.deliver(&mut ram, AT, &friends));
    assert_eq!(ram.word(8), 2);
}

#[test]
fn a_friend_glides_between_two_steps_and_jumps_when_far() {
    let here = Some(spot(6, 0.0));
    let mut ram = Ram::holding(&HEADER);
    let mut postman = Postman::default();
    let mut seen = |x| {
        let friends = friends(here, &far(&[("alice", pose(6, x))]));
        assert!(postman.deliver(&mut ram, AT, &friends));
        let shown = postman.shown();
        assert_eq!(shown.len(), 1);
        let friend = shown.first().unwrap();
        assert_eq!(friend.0, map_code("friend", "alice"));
        assert_eq!(friend.1.point.first().unwrap().to_bits(), ram.word(24));
        f32::from_bits(ram.word(24))
    };
    assert_eq!(seen(100.0), 100.0);
    let steps: Vec<f32> = (0..7).map(|_| seen(106.0)).collect();
    for (step, wanted) in steps
        .iter()
        .zip([101.0, 102.0, 103.0, 104.0, 105.0, 106.0, 106.0])
    {
        assert!((step - wanted).abs() < 0.01, "{steps:?}");
    }
    assert_eq!(seen(300.0), 300.0);
}

#[test]
fn a_friend_who_leaves_is_erased() {
    let here = Some(spot(6, 0.0));
    let mut ram = Ram::holding(&HEADER);
    let mut postman = Postman::default();
    let one = friends(here, &far(&[("alice", pose(6, 12.5))]));
    assert!(postman.deliver(&mut ram, AT, &one));
    assert!(postman.deliver(&mut ram, AT, &friends(here, &[])));
    assert_eq!((ram.word(8), ram.word(12)), (2, 0));
    assert!(ram.bytes[16..].iter().all(|byte| *byte == 0));
}

#[test]
fn only_friends_who_can_be_shown_here_are_kept() {
    let here = Some(spot(6, 0.0));
    let crowd = far(&[
        ("a", pose(6, 1.0)),
        ("b", pose(7, 2.0)),
        ("c", pose(6, 3.0)),
        ("d", pose(6, 4.0)),
        ("e", pose(6, 5.0)),
    ]);
    assert_eq!(friends(here, &crowd).len(), CAPACITY);
    let mut backwards = crowd.clone();
    backwards.reverse();
    assert_eq!(friends(here, &crowd), friends(here, &backwards));
    assert_eq!(friends(None, &crowd).len(), CAPACITY);
    assert!(friends(Some(spot(8, 0.0)), &crowd).is_empty());

    let sound = pose(6, 1.0);
    let hostile = far(&[
        (
            "turned",
            Pose {
                facing: 4,
                ..sound.clone()
            },
        ),
        (
            "lost",
            Pose {
                x: i32::MIN,
                ..sound.clone()
            },
        ),
        (
            "beyond",
            Pose {
                x: i32::MAX,
                ..sound.clone()
            },
        ),
        (
            "high",
            Pose {
                height: i32::MAX,
                ..sound.clone()
            },
        ),
        ("nowhere", Pose { zone: 700, ..sound }),
    ]);
    assert!(friends(here, &hostile).is_empty());
    let twice = far(&[("a", pose(6, 1.0)), ("a", pose(6, 2.0))]);
    assert_eq!(friends(here, &twice).len(), 1);
}

#[test]
fn a_remote_friend_is_kept_when_the_local_position_is_temporarily_unavailable() {
    let remote = far(&[("alice", pose(6, 12.5))]);
    assert_eq!(friends(None, &remote).len(), 1);
}

#[test]
fn a_battle_hides_the_sex_without_changing_the_look() {
    let mut ram = Ram::holding(&HEADER);
    let mut postman = Postman::default();
    let mut show = |cap: Option<u8>, x: f32| {
        let seen = Pose { cap, ..pose(6, x) };
        let friends = friends(Some(spot(6, 0.0)), &far(&[("a", seen)]));
        assert!(postman.deliver(&mut ram, AT, &friends));
        ram.bytes[HEADER.len() + 8 + 7]
    };
    assert_eq!(show(None, 1.0), 1);
    assert_eq!(show(Some(0), 1.0), 0);
    assert_eq!(show(None, 1.0), 0);
    assert_eq!(show(None, 900.0), 0);
    assert_eq!(show(Some(1), 900.0), 1);
    assert_eq!(show(None, 901.0), 1);
}

#[test]
fn an_unplanned_game_stays_closed() {
    assert_eq!(address("POKEMON Z"), None);
}
