use pklab_coop::place::{key_of, map_code, partners, Look, Place, Player};
use pklab_net::pose::Pose;
use proptest::prelude::*;
use serde_json::{json, Value};
use std::collections::HashMap;

fn int(value: &Value) -> i32 {
    value.as_i64().unwrap().try_into().unwrap()
}

fn pose(value: &Value) -> Option<Pose> {
    value.as_array().map(|fields| Pose {
        zone: int(&fields[0]),
        x: int(&fields[1]),
        height: int(&fields[2]),
        z: int(&fields[3]),
        ..Pose::default()
    })
}

fn place(value: &Value) -> Option<Place> {
    value.as_array().map(|fields| Place {
        code: fields[0].as_u64().unwrap() as u32,
        x: int(&fields[1]),
        y: int(&fields[2]),
        look: Look {
            look: int(&fields[3][0]) as u16,
            face: int(&fields[3][1]) as u8,
            gait: int(&fields[3][2]) as u8,
        },
    })
}

fn player(value: &Value) -> Player {
    Player {
        peer: value[0].as_str().unwrap().into(),
        nickname: value[1].as_str().unwrap().into(),
        battle: value[2].as_bool().unwrap(),
        color: value[3].as_str().map(str::to_string),
        pose: pose(&value[4]),
        raw: pose(&value[5]),
    }
}

#[test]
fn partners_are_placed_like_python() {
    let golden: Value = serde_json::from_str(include_str!("golden/coop_place.json")).unwrap();
    for code in golden["codes"].as_array().unwrap() {
        let ours = map_code(code[0].as_str().unwrap(), code[1].as_str().unwrap());
        assert_eq!(json!(ours), code[2], "{code}");
    }
    let mut visible = 0;
    for case in golden["cases"].as_array().unwrap() {
        let place = place(&case[0]);
        assert_eq!(
            place.and_then(|place| place.pose()),
            pose(&case[3]),
            "{case}"
        );
        let links: HashMap<_, _> = case[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|link| {
                (
                    (int(&link[0]), int(&link[1])),
                    (int(&link[2]), int(&link[3])),
                )
            })
            .collect();
        let players: Vec<_> = case[2].as_array().unwrap().iter().map(player).collect();
        let ours = partners(players.clone(), place.as_ref(), &links);
        for ((partner, player), seen) in ours.iter().zip(&players).zip(case[4].as_array().unwrap())
        {
            let at = partner.at.unzip();
            assert_eq!(
                json!([
                    partner.here,
                    at.0,
                    at.1,
                    partner.look,
                    partner.face,
                    partner.gait
                ]),
                *seen,
                "{case}"
            );
            assert_eq!(
                (
                    &partner.peer,
                    &partner.nickname,
                    partner.battle,
                    &partner.color
                ),
                (&player.peer, &player.nickname, player.battle, &player.color)
            );
            visible += usize::from(partner.here);
        }
        assert_eq!(ours.len(), case[4].as_array().unwrap().len());
    }
    assert!(visible > 100);
}

proptest! {
    #[test]
    fn hostile_poses_never_panic(numbers in any::<[i32; 4]>(), code in any::<u32>(), shift in any::<(i32, i32)>()) {
        let [zone, x, height, z] = numbers;
        let pose = Some(Pose { zone, x, height, z, ..Pose::default() });
        let player = Player { raw: pose.clone(), pose, ..Player::default() };
        let place = Place { code, x: 1, y: 1, look: Look::default() };
        let links = HashMap::from([((zone, height), shift), (key_of(code), shift)]);
        prop_assert!(partners(vec![player], Some(&place), &links)[0].here);
    }
}
