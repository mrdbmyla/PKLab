mod support;

use pklab_rom::bw2_coop_rom::{layout_digest, Layout};
use pklab_rom::ctr::family::Family;
use pklab_rom::gen4::tweaks::doubles_edits;
use pklab_rom::nds::code::{arm9_read, arm9_write, overlay_read, overlay_write};
use pklab_rom::nds::{blz, content_end, replace_file};
use pklab_rom::{
    level_cap_ctr, level_cap_ds, level_cap_gb, nature_ctr, nature_ds, nature_gb, RomError,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use support::{root, sha};

type Made = Result<Value, RomError>;
type Writer<const N: usize> = fn(&mut [u8; N], Option<u8>, Option<u8>) -> Result<(), RomError>;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn blobs(rows: &Value) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for row in rows.as_array().expect("entrées") {
        let mut data = match row["base"].as_u64() {
            Some(base) => out[base as usize].clone(),
            None => vec![0; row["len"].as_u64().expect("taille") as usize],
        };
        for part in row["parts"].as_array().expect("morceaux") {
            let at = part[0].as_u64().expect("place") as usize;
            let times = part[1].as_u64().expect("nombre") as usize;
            let bytes = unhex(part[2].as_str().expect("octets")).repeat(times);
            data[at..at + bytes.len()].copy_from_slice(&bytes);
        }
        out.push(data);
    }
    out
}

struct Call<'a> {
    args: &'a Value,
    blobs: &'a [Vec<u8>],
    rom: Vec<u8>,
    log: Vec<String>,
}

impl Call<'_> {
    fn blob(&self, i: usize) -> &[u8] {
        &self.blobs[self.int(i)]
    }

    fn int(&self, i: usize) -> usize {
        self.args[i].as_u64().expect("entier") as usize
    }

    fn text(&self, i: usize) -> &str {
        self.args[i].as_str().expect("texte")
    }

    fn opt(&self, i: usize) -> Option<u8> {
        self.args[i].as_u64().map(|x| x as u8)
    }

    fn caps(&self, i: usize) -> Vec<u8> {
        serde_json::from_value(self.args[i].clone()).expect("plafonds")
    }

    fn family(&self, i: usize) -> Family {
        match self.text(i) {
            "XY" => Family::Xy,
            "ORAS" => Family::Oras,
            "SM" => Family::Sm,
            _ => Family::Usum,
        }
    }

    fn entry<const N: usize>(&mut self, write: Writer<N>) -> Made {
        let (at, nature, ability) = (self.int(1), self.opt(2), self.opt(3));
        let mut entry: [u8; N] = self.rom[at..at + N].try_into().expect("entrée");
        write(&mut entry, nature, ability)?;
        self.rom[at..at + N].copy_from_slice(&entry);
        Ok(Value::Null)
    }

    fn run(&mut self, name: &str) -> Made {
        let mut log = Vec::new();
        let made = match name {
            "level_cap_ds.patch" => {
                let (key, caps) = (self.text(1).to_string(), self.caps(2));
                json!(level_cap_ds::patch(&mut self.rom, &key, &caps, &mut log))
            }
            "level_cap_ds.original_overlay" => {
                match level_cap_ds::original_overlay(&self.rom, self.text(1)) {
                    None => Value::Null,
                    Some(x) => json!({
                        "number": x.number, "file": x.file, "data": sha(&x.data), "entry": sha(&x.entry)
                    }),
                }
            }
            "level_cap_gb.patch" => {
                let (key, caps) = (self.text(1).to_string(), self.caps(2));
                json!(level_cap_gb::patch(&mut self.rom, &key, &caps, &mut log))
            }
            "level_cap_ctr.patch" => {
                let caps = self.caps(2);
                records(level_cap_ctr::patch(
                    &self.rom,
                    self.family(1),
                    &caps,
                    &mut log,
                ))
            }
            "level_cap_ctr.branch" => {
                json!(level_cap_ctr::branch(
                    self.int(0),
                    self.int(1),
                    self.int(2) as u32
                )?)
            }
            "level_cap_ctr.branch_target" => {
                json!(level_cap_ctr::branch_target(
                    self.int(0),
                    self.int(1) as u32
                ))
            }
            "nature_ds.patch" => {
                let key = self.text(1).to_string();
                json!(nature_ds::patch(&mut self.rom, &key, &mut log))
            }
            "nature_ds.write" => {
                let (at, key) = (self.int(1), self.text(2).to_string());
                let (nature, ability) = (self.opt(3), self.opt(4));
                let member = self.rom.get_mut(at..).unwrap_or_default();
                nature_ds::write(member, &key, nature, ability)?;
                Value::Null
            }
            "nature_ds.original_arm9" => {
                let filler = self.args[2].as_u64().map(|_| self.blob(2));
                let code = nature_ds::restore_arm9(&self.rom, self.int(1), filler);
                sha(&code).into()
            }
            "nature_ds._store" => {
                let edits = self.args[3].as_array().expect("modifications").iter();
                let edits = edits.map(|e| {
                    let at = e[0].as_u64().expect("place") as usize;
                    (at, unhex(e[1].as_str().expect("octets")))
                });
                let (code, module) = (self.blob(1).to_vec(), self.int(2));
                nature_ds::store(&mut self.rom, &code, module, &edits.collect())?;
                Value::Null
            }
            "nature_gb.patch" => {
                let key = self.text(1).to_string();
                json!(nature_gb::patch(&mut self.rom, &key, &mut log))
            }
            "nature_gb.mark" => json!(nature_gb::mark(self.opt(0), self.opt(1))?),
            "nature_ctr.patch" => records(nature_ctr::patch(&self.rom, self.family(1), &mut log)),
            "nature_ctr.write6" => self.entry(nature_ctr::write6)?,
            "nature_ctr.write7" => self.entry(nature_ctr::write7)?,
            "nature_ctr.read6" => {
                let at = self.int(1);
                let entry = self.rom[at..at + 4].try_into().expect("entrée");
                json!(nature_ctr::read6(&entry))
            }
            "nds_rebuild.replace_file" => {
                let (path, data) = (self.text(1).to_string(), self.blob(2).to_vec());
                json!(replace_file(&mut self.rom, &path, &data)?)
            }
            "nds_rebuild.overlay_write_compressed" => {
                let (index, data) = (self.int(1), self.blob(2).to_vec());
                overlay_write(&mut self.rom, index, &data)?;
                Value::Null
            }
            "nds_rebuild.arm9_read" => {
                let (code, module) = arm9_read(&self.rom)?;
                json!([sha(&code), module])
            }
            "nds_rebuild.arm9_write" => {
                let (code, module) = (self.blob(1).to_vec(), self.int(2));
                arm9_write(&mut self.rom, &code, module)?;
                Value::Null
            }
            "nds_rebuild.overlay_read" => sha(&overlay_read(&self.rom, self.int(1))?).into(),
            "nds_rebuild.blz_compress" => {
                let prefix = self.args[1].as_u64().unwrap_or(0) as usize;
                json!(blz::compress(&self.rom, prefix)?.map(|data| sha(&data)))
            }
            "nds_rebuild.blz_decompress" => sha(&blz::decompress(&self.rom)?).into(),
            "nds_rebuild._content_end" => json!(content_end(&self.rom)?),
            "randomizer_gen4._doubles_edits" => records(doubles_edits(&self.rom, self.int(1))?),
            "bw2_coop_rom._layout_digest" => {
                let layout = Layout {
                    tms: self.int(1),
                    tutors: self.int(2),
                    shiny: None,
                };
                let places = |_: &[u8], path: &str| Ok(if path == "a/0/5/6" { 2 } else { 3 });
                json!(layout_digest(&self.rom, &layout, &places, &[0, 1])?)
            }
            other => panic!("{other}"),
        };
        self.log = log;
        Ok(made)
    }
}

fn records(rows: Vec<(usize, Vec<u8>)>) -> Value {
    rows.iter()
        .map(|(at, data)| json!([at, sha(data)]))
        .collect()
}

fn golden(name: &str) -> Value {
    let path = root().join("rust/crates/pklab-rom/tests/golden").join(name);
    serde_json::from_slice(&std::fs::read(path).expect("golden")).expect("json")
}

#[test]
fn every_call_of_the_python_suite_gives_the_same_bytes() {
    let golden = golden("patches.json");
    let blobs = blobs(&golden["blobs"]);
    let (mut failed, mut done) = (Vec::new(), BTreeMap::<&str, usize>::new());
    for (i, row) in golden["calls"]
        .as_array()
        .expect("appels")
        .iter()
        .enumerate()
    {
        let name = row["call"].as_str().expect("nom");
        let bytes = !name.contains("branch") && !name.ends_with("mark");
        let mut call = Call {
            args: &row["args"],
            blobs: &blobs,
            rom: Vec::new(),
            log: Vec::new(),
        };
        if bytes {
            call.rom = call.blob(0).to_vec();
        }
        let made = call.run(name);
        *done.entry(name).or_default() += 1;
        let same = match (&made, row["error"].as_str()) {
            (Ok(made), None) => *made == row["ok"],
            (Err(_), Some("")) => true,
            (Err(error), Some(wanted)) => error.to_string() == wanted,
            _ => false,
        };
        let log = row.get("log").is_none_or(|log| *log == json!(call.log));
        let after = row.get("after").is_none_or(|x| *x == sha(&call.rom));
        if !(same && log && after) {
            let wanted = row.get("error").unwrap_or(&row["ok"]);
            failed.push(format!(
                "{i} {name} {} : {made:?} / {wanted} ; {:?} / {} ; octets {after}",
                row["args"], call.log, row["log"]
            ));
        }
    }
    println!("{done:?}");
    assert!(done.len() >= 25, "{done:?}");
    assert!(failed.is_empty(), "{}\n{}", failed.len(), failed.join("\n"));
}

#[test]
fn golden_entries_are_rebuilt_exactly() {
    let golden = golden("patches.json");
    for (row, data) in golden["blobs"]
        .as_array()
        .expect("entrées")
        .iter()
        .zip(blobs(&golden["blobs"]))
    {
        assert_eq!(row["sha"], sha(&data));
    }
}
