use super::family::Family;
use super::text::{is_plain, lines, pack, Line};
use crate::error::Res;
use crate::opts::Opts;
use crate::run::Run;
use indexmap::IndexMap;

pub type Sources = IndexMap<String, Vec<(usize, Vec<u8>)>>;

fn jobs(family: Family, opts: &Opts) -> Res<Vec<(&'static str, usize)>> {
    let keys = [
        ("shuffleTrainerNames", "dresseurs"),
        ("shuffleClassNames", "classes de dresseurs"),
    ];
    let jobs = keys.into_iter().zip(family.shared()?.name_texts);
    let on = jobs.filter(|((key, _), _)| opts.on(key));
    Ok(on.map(|((_, label), i)| (label, *i)).collect())
}

pub fn files(family: Family, opts: &Opts) -> Res<(Vec<String>, Vec<usize>)> {
    let wanted: Vec<usize> = jobs(family, opts)?.into_iter().map(|j| j.1).collect();
    let shared = family.shared()?;
    let mut paths = Vec::new();
    if !wanted.is_empty() {
        let path = |lang: &u8| format!("{}{lang}", shared.names);
        paths.extend(shared.langs.iter().map(path));
    }
    Ok((paths, wanted))
}

fn usual_length(texts: &[(&String, &Vec<u8>, Vec<Line>)]) -> usize {
    let mut counts = IndexMap::<usize, usize>::new();
    for (_, _, text) in texts {
        *counts.entry(text.len()).or_default() += 1;
    }
    let mut best = (0, 0);
    for (len, count) in counts {
        if count > best.1 {
            best = (len, count);
        }
    }
    best.0
}

pub fn shuffle(
    sources: &Sources,
    family: Family,
    run: &mut Run,
) -> Res<Vec<(String, usize, Vec<u8>)>> {
    let jobs = jobs(family, &run.opts)?;
    let (mut out, mut done) = (Vec::new(), Vec::new());
    for (label, i) in &jobs {
        let mut texts = Vec::new();
        for (path, files) in sources {
            let file = files.iter().find(|(k, raw)| k == i && !raw.is_empty());
            if let Some((_, raw)) = file {
                texts.push((path, raw, lines(raw)?));
            }
        }
        if texts.is_empty() {
            continue;
        }
        let count = usual_length(&texts);
        texts.retain(|t| t.2.len() == count);
        let plain = |j: &usize| texts.iter().all(|t| is_plain(&t.2[*j].chars));
        let places: Vec<usize> = (1..count).filter(plain).collect();
        let mut order = places.clone();
        run.picker.rng.shuffle(&mut order);
        let mut langs = 0;
        for (path, raw, text) in &texts {
            let mut new = text.clone();
            for (a, b) in places.iter().zip(&order) {
                new[*a] = text[*b].clone();
            }
            let data = pack(&new);
            if data.len() == raw.len() {
                out.push((path.to_string(), *i, data));
                langs += 1;
            }
        }
        done.push(format!("{label} ({} noms, {langs} langues)", places.len()));
    }
    if !jobs.is_empty() {
        let what = if done.is_empty() {
            "rien trouvé".to_string()
        } else {
            done.join(", ")
        };
        run.note(format!("Noms mélangés : {what}"));
    }
    Ok(out)
}
