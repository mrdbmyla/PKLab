use super::*;
use crate::opts::FULL;
use serde_json::json;

#[test]
fn the_report_names_level_evolutions() {
    let note = |on: bool| {
        let options = json!({"trainers": "off", "evolveByLevel": on, "fullyEvolvedAt": 30});
        let opts = Opts::new(&options, FULL).expect("options");
        trainers_note(&opts, "3 équipes", "")
    };
    let last = ", complètement évolués dès le Nv. 30";
    let level = ", Pokémon évolués selon leur niveau";
    assert_eq!(note(false), format!("Dresseurs : off, 3 équipes{last}"));
    assert_eq!(
        note(true),
        format!("Dresseurs : off, 3 équipes{level}{last}")
    );
}
fn evolutions(s: u16) -> Res<Vec<Evo>> {
    let rows: &[(u16, u16, u16)] = match s {
        4 => &[(4, 16, 5)],
        5 => &[(4, 36, 6)],
        25 => &[(7, 83, 26)],
        133 => &[(4, 20, 134), (4, 20, 135)],
        _ => &[],
    };
    let evo = |&(method, param, target): &(u16, u16, u16)| Evo {
        method,
        param,
        target,
    };
    Ok(rows.iter().map(evo).collect())
}

fn followed(line: &[u16], stage: usize, level: Option<u8>) -> u16 {
    let line = line.to_vec();
    let follow = Follow { line, stage };
    follow.species(evolutions, level).expect("lignée")
}

#[test]
fn the_rival_starter_evolves_along_its_own_line() {
    let line = [4, 5, 6];
    let made = |stage, level| followed(&line, stage, Some(level));
    assert_eq!([15, 16, 35, 36, 48].map(|l| made(0, l)), [4, 5, 5, 6, 6]);
    assert_eq!([10, 35, 36].map(|l| made(1, l)), [5, 5, 6]);
    assert_eq!(made(2, 5), 6);
    assert_eq!([0, 1, 2].map(|stage| followed(&line, stage, None)), line);
    assert_eq!([39, 40].map(|l| followed(&[25, 26], 0, Some(l))), [25, 26]);
    assert_eq!(followed(&[133, 135], 0, Some(30)), 135);
    assert_eq!(followed(&[133, 134], 0, Some(30)), 134);
    assert_eq!(followed(&[150], 2, Some(50)), 150);
    let empty = Follow {
        line: Vec::new(),
        stage: 0,
    };
    assert!(empty.species(evolutions, Some(50)).is_err());
}

#[test]
fn new_starters_alone_reach_the_rival() {
    let wanted = |rival: bool, starters: Option<&[(u16, u16)]>| {
        let options = json!({"trainers": "off", "rivalStarter": rival});
        trainers_wanted(&Opts::new(&options, FULL).expect("options"), starters)
    };
    assert!(wanted(true, Some(&[(495, 4)])));
    assert!(!wanted(false, Some(&[(495, 4)])));
    assert!(!wanted(true, None));
}
