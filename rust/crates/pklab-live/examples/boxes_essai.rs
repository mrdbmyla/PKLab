use pklab_live::nds::{Game, Reader, SIZE};
use serde_json::{json, Value};
use std::io::{Read, Write};

fn main() {
    let mut input = std::io::stdin().lock();
    let mut size = [0; 4];
    while input.read_exact(&mut size).is_ok() {
        let mut head = vec![0; u32::from_le_bytes(size) as usize];
        let mut ram = vec![0; SIZE];
        input.read_exact(&mut head).unwrap();
        input.read_exact(&mut ram).unwrap();
        let head: Value = serde_json::from_slice(&head).unwrap();
        let game = Game::of(head["key"].as_str().unwrap()).unwrap();
        let party = head["party"].as_u64().unwrap() as u32;
        let targets = head["targets"].as_array().unwrap().iter();
        let targets = targets
            .map(|pair| {
                (
                    pair[0].as_u64().unwrap() as u32,
                    pair[1].as_u64().unwrap() as u16,
                )
            })
            .collect();
        let found = Reader::locate(&ram, game, 8);
        println!(
            "{}",
            json!(found.and_then(|found| found.boxed_matches(&ram, party, &targets)))
        );
        std::io::stdout().flush().unwrap();
    }
}
