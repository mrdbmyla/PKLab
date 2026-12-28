use pklab_coop::ctr::{spot_of, Walker};
use pklab_live::ctr::Spot;
use pklab_net::pose::Pose;

fn at(zone: u16, x: f32, y: f32, z: f32) -> Option<Spot> {
    Some(Spot {
        zone,
        point: [x, y, z],
        is_girl: false,
    })
}

fn walked(zone: u16) -> Option<Pose> {
    let mut walker = Walker::default();
    walker.pose(at(zone, 423.0, 3.0, 459.0));
    walker.pose(at(zone, 423.0, 3.0, 477.0))
}

#[test]
fn a_position_is_carried_both_ways_within_the_limits_of_the_wire() {
    let edge = 0x2000 << 16;
    for point in [
        [423.0, 3.0, 459.0],
        [0.0, 0.0, 0.0],
        [-69_999.5, -69_999.5, -69_999.5],
        [69_999.5, 69_999.5, 69_999.5],
        [12.125, -3.5, 0.00048828125],
    ] {
        let mut walker = Walker::default();
        let [x, y, z] = point;
        walker.pose(at(242, x, y, z - 18.0));
        let pose = walker.pose(at(242, x, y, z)).unwrap();
        assert!((0..edge).contains(&pose.x) && (0..edge).contains(&pose.z));
        assert!((-edge..edge).contains(&pose.height));
        assert_eq!(spot_of(&pose), at(242, x, y, z));
    }
}

#[test]
fn a_zone_or_a_coordinate_the_wire_cannot_hold_gives_no_pose() {
    for zone in [2, 614] {
        assert_eq!(walked(zone).unwrap().zone, i32::from(zone));
    }
    for zone in [0, 1, 615, u16::MAX] {
        assert_eq!(walked(zone), None, "{zone}");
    }
    for bad in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        200_000.0,
        -200_000.0,
    ] {
        for axis in 0..3 {
            let mut point = [1.0, 2.0, 3.0];
            point[axis] = bad;
            let mut walker = Walker::default();
            walker.pose(at(242, 1.0, 2.0, 3.0));
            walker.pose(at(242, 20.0, 2.0, 3.0));
            let sent = walker.pose(at(242, point[0], point[1], point[2]));
            assert_eq!(sent, None, "{bad} {axis}");
        }
    }
}

#[test]
fn nothing_is_sent_until_a_step_tells_which_way_the_player_looks() {
    let mut walker = Walker::default();
    assert_eq!(walker.pose(at(242, 100.0, 0.0, 100.0)), None);
    assert_eq!(walker.pose(at(242, 100.0, 0.0, 100.0)), None);
    assert_eq!(walker.pose(at(242, 100.0, 9.0, 100.0)), None);
}

#[test]
fn the_facing_follows_the_longest_part_of_a_step_and_stays_while_standing() {
    let mut walker = Walker::default();
    walker.pose(at(242, 100.0, 0.0, 100.0));
    let mut facing = |x, z| walker.pose(at(242, x, 0.0, z)).map(|pose| pose.facing);
    assert_eq!(facing(100.0, 82.0), Some(0));
    assert_eq!(facing(100.0, 100.0), Some(1));
    assert_eq!(facing(82.0, 101.0), Some(2));
    assert_eq!(facing(100.0, 99.0), Some(3));
    assert_eq!(facing(100.0, 99.0), Some(3));
    assert_eq!(facing(100.5, 99.5), Some(3));
    assert_eq!(facing(110.0, 109.0), Some(3));
}

#[test]
fn a_slow_step_is_seen_once_it_adds_up() {
    let mut walker = Walker::default();
    walker.pose(at(242, 100.0, 0.0, 100.0));
    assert_eq!(walker.pose(at(242, 100.0, 0.0, 100.6)), None);
    let pose = walker.pose(at(242, 100.0, 0.0, 101.2)).unwrap();
    assert_eq!(pose.facing, 1);
}

#[test]
fn a_menu_sends_nothing_and_the_player_keeps_facing_the_same_way() {
    let mut walker = Walker::default();
    walker.pose(at(242, 100.0, 0.0, 100.0));
    assert!(walker.pose(at(242, 100.0, 0.0, 118.0)).is_some());
    assert_eq!(walker.pose(None), None);
    assert_eq!(walker.pose(at(242, 100.0, 0.0, 118.0)).unwrap().facing, 1);
    assert_eq!(walker.pose(None), None);
    assert_eq!(walker.pose(at(242, 300.0, 0.0, 118.0)).unwrap().facing, 1);
    assert_eq!(walker.pose(at(242, 318.0, 0.0, 118.0)).unwrap().facing, 3);
}

#[test]
fn a_player_is_seen_in_a_new_zone_before_the_next_step() {
    let mut walker = Walker::default();
    walker.pose(at(242, 100.0, 0.0, 100.0));
    assert!(walker.pose(at(242, 100.0, 0.0, 118.0)).is_some());
    let arrived = walker.pose(at(243, 100.0, 0.0, 136.0)).unwrap();
    assert_eq!((arrived.zone, arrived.facing), (243, 1));
    assert_eq!(walker.pose(at(243, 100.0, 0.0, 154.0)).unwrap().facing, 1);
}

#[test]
fn the_sex_travels_and_an_older_partner_stays_a_girl() {
    for is_girl in [false, true] {
        let mut here = at(242, 1.0, 0.0, 1.0).unwrap();
        here.is_girl = is_girl;
        let mut walker = Walker::default();
        walker.pose(Some(here));
        here.point[0] = 19.0;
        let mut pose = walker.pose(Some(here)).unwrap();
        assert_eq!(spot_of(&pose), Some(here));
        pose.cap = None;
        assert!(spot_of(&pose).unwrap().is_girl);
    }
}
