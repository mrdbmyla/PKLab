use pklab_data::{pyjson, pyrand::PyRandom};
use serde_json::Value;

fn golden() -> Value {
    serde_json::from_str(include_str!("golden/pyrand.json")).unwrap()
}

fn float(value: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(value.as_str().unwrap(), 16).unwrap())
}

fn size(value: &Value) -> usize {
    value.as_u64().unwrap() as usize
}

fn list(value: &Value) -> Vec<usize> {
    value.as_array().unwrap().iter().map(size).collect()
}

fn check(seed: &str, mut rng: PyRandom, ops: &Value) {
    let ops = ops.as_array().unwrap();
    assert_eq!(ops.len(), 400);
    for (step, op) in ops.iter().enumerate() {
        let place = format!("graine {seed:.40?}, pas {step}, {}", op[0]);
        match op[0].as_str().unwrap() {
            "random" => assert_eq!(rng.random().to_bits(), float(&op[1]).to_bits(), "{place}"),
            "bits" => assert_eq!(
                rng.getrandbits(size(&op[1]) as u32).to_string(),
                op[2],
                "{place}"
            ),
            "below" => {
                let n = op[1].as_str().unwrap().parse().unwrap();
                assert_eq!(rng.below(n).to_string(), op[2], "{place}");
            }
            "range" => {
                let (a, b) = (op[1].as_i64().unwrap(), op[2].as_i64().unwrap());
                assert_eq!(rng.range(a, b), op[3].as_i64().unwrap(), "{place}");
            }
            "choice" => {
                let items: Vec<usize> = (0..size(&op[1])).collect();
                assert_eq!(*rng.choice(&items), size(&op[2]), "{place}");
            }
            "weights" => {
                let weights: Vec<f64> = op[1].as_array().unwrap().iter().map(float).collect();
                assert_eq!(rng.weighted_index(&weights), size(&op[2]), "{place}");
            }
            "shuffle" => {
                let mut items: Vec<usize> = (0..size(&op[1])).collect();
                rng.shuffle(&mut items);
                assert_eq!(items, list(&op[2]), "{place}");
            }
            "sample" => {
                let items: Vec<usize> = (0..size(&op[1])).collect();
                assert_eq!(rng.sample(&items, size(&op[2])), list(&op[3]), "{place}");
            }
            other => panic!("operation inconnue {other}"),
        }
    }
}

#[test]
fn text_seeds_match_python() {
    let golden = golden();
    let cases = golden["texts"].as_array().unwrap();
    assert_eq!(cases.len(), 9);
    for case in cases {
        let seed = case[0].as_str().unwrap();
        check(seed, PyRandom::from_text(seed), &case[1]);
    }
}

#[test]
fn integer_seeds_match_python() {
    let golden = golden();
    let cases = golden["ints"].as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for case in cases {
        let seed = case[0].as_str().unwrap();
        check(seed, PyRandom::from_int(seed.parse().unwrap()), &case[1]);
    }
}

#[test]
fn float_text_matches_python() {
    let golden = golden();
    let cases = golden["floats"].as_array().unwrap();
    assert!(cases.len() >= 5000);
    for case in cases {
        assert_eq!(
            pyjson::float_repr(float(&case[0])),
            case[1].as_str().unwrap()
        );
    }
}

#[test]
fn json_text_matches_python() {
    let golden = golden();
    for case in golden["documents"].as_array().unwrap() {
        let value: Value = serde_json::from_str(case[0].as_str().unwrap()).unwrap();
        assert_eq!(pyjson::dumps_sorted(&value), case[1].as_str().unwrap());
        assert_eq!(pyjson::dumps(&value), case[2].as_str().unwrap());
    }
}
