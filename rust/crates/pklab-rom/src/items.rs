use crate::error::Res;
use crate::pick::Picker;
use crate::py::or_first;
use crate::run::Run;

pub fn other<T: Copy + PartialEq>(picker: &mut Picker, pool: &[T], old: T) -> Res<T> {
    let fresh = pool.iter().copied().filter(|item| *item != old).collect();
    picker.one(&or_first(fresh, || vec![old]))
}

pub fn mix<T: Copy + PartialEq>(picker: &mut Picker, old: &[T]) -> Vec<T> {
    let mut new = old.to_vec();
    picker.rng.shuffle(&mut new);
    for (i, item) in old.iter().enumerate() {
        if new[i] != *item {
            continue;
        }
        let places = (0..old.len()).filter(|j| old[*j] != *item && new[*j] != *item);
        let places: Vec<usize> = places.collect();
        if !places.is_empty() {
            let place = *picker.rng.choice(&places);
            new.swap(i, place);
        }
    }
    new
}

pub fn mix_where<T: Copy + PartialEq>(
    picker: &mut Picker,
    old: &[T],
    movable: impl Fn(&T) -> bool,
) -> Vec<T> {
    let free: Vec<T> = old.iter().copied().filter(|item| movable(item)).collect();
    let mut mixed = mix(picker, &free).into_iter();
    let place = |item: &T| {
        let next = movable(item).then(|| mixed.next()).flatten();
        next.unwrap_or(*item)
    };
    old.iter().map(place).collect()
}

pub fn renew_shops<T: Copy + PartialEq>(
    picker: &mut Picker,
    old: &[Vec<T>],
    lists: &mut [Vec<T>],
    movable: impl Fn(&T) -> bool,
    pool: &[T],
) -> Res<()> {
    for i in 0..old.len() {
        for k in 0..old[i].len() {
            let item = old[i][k];
            if lists[i][k] != item || !movable(&item) {
                continue;
            }
            let mut places = Vec::new();
            for (a, sold) in old.iter().enumerate() {
                for (b, was) in sold.iter().enumerate() {
                    let now = lists[a][b];
                    let apart = a == i || !lists[i].contains(&now) && !lists[a].contains(&item);
                    if movable(was) && *was != item && now != item && apart {
                        places.push((a, b, now));
                    }
                }
            }
            if !places.is_empty() {
                let (a, b, now) = *picker.rng.choice(&places);
                lists[a][b] = item;
                lists[i][k] = now;
                continue;
            }
            let fresh = pool.iter().copied().filter(|x| !lists[i].contains(x));
            let fresh: Vec<T> = fresh.collect();
            if !fresh.is_empty() {
                lists[i][k] = picker.one(&fresh)?;
            }
        }
    }
    Ok(())
}

pub fn gift_note(run: &mut Run, changed: usize) {
    let how = if run.opts.is("fieldItems", "shuffle") {
        "mélangés"
    } else {
        "aléatoires"
    };
    run.note(format!(
        "Objets donnés par les personnages : {changed} {how} (Master Ball, Poké Ball, CT/CS, objets rares et objets demandés ensuite gardés ; les dialogues peuvent citer l'ancien objet)"
    ));
}

pub fn no_gifts(run: &mut Run) {
    run.note("Objets donnés par les personnages : NON modifiés dans ce jeu");
}
