use crate::console::Console;
use crate::mon::{soul_identity, Mon};
use crate::order::Refusal;
use std::collections::BTreeSet;

pub(crate) fn party<const N: usize>(
    console: &mut dyn Console,
    party: &[Mon],
    wanted: &BTreeSet<String>,
    first_status: u32,
    stride: u32,
    status_bytes: usize,
) -> Result<BTreeSet<String>, Refusal> {
    let ids: Vec<_> = party.iter().map(soul_identity).collect();
    let mut edits = vec![];
    let mut standing = 0;
    for (slot, (mon, id)) in party.iter().zip(&ids).enumerate() {
        let target = id.as_ref().filter(|id| wanted.contains(*id));
        if target.is_some_and(|id| {
            ids.iter()
                .filter(|other| other.as_ref() == Some(id))
                .count()
                != 1
        }) {
            return Err(Refusal::Changed);
        }
        if mon.egg || mon.hp == 0 {
            continue;
        }
        let Some(id) = target else {
            standing += 1;
            continue;
        };
        let at = first_status + slot as u32 * stride;
        let mut old = [0; N];
        console.read_work_ram(at, &mut old);
        let mut new = old;
        new.get_mut(..status_bytes).ok_or(Refusal::Unknown)?.fill(0);
        new.last_chunk_mut::<2>().ok_or(Refusal::Unknown)?.fill(0);
        edits.push((at, old, new, id));
    }
    if standing == 0 {
        return Ok(BTreeSet::new());
    }
    for (i, (at, _, new, _)) in edits.iter().enumerate() {
        console.write_work_ram(*at, new);
        let mut found = [0; N];
        console.read_work_ram(*at, &mut found);
        if found != *new {
            for (at, old, _, _) in edits.iter().take(i + 1).rev() {
                console.write_work_ram(*at, old);
            }
            return Err(Refusal::Write);
        }
    }
    Ok(edits.into_iter().map(|(_, _, _, id)| id.clone()).collect())
}
