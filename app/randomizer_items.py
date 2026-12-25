def other(rng, pool, old):
    return rng.choice([x for x in pool if x != old] or [old])


def mix(rng, old):
    new = list(old)
    rng.shuffle(new)
    for i, item in enumerate(old):
        if new[i] != item:
            continue
        places = [j for j in range(len(old)) if old[j] != item and new[j] != item]
        if places:
            j = rng.choice(places)
            new[i], new[j] = new[j], new[i]
    return new


def mix_where(rng, old, movable):
    mixed = iter(mix(rng, [x for x in old if movable(x)]))
    return [next(mixed) if movable(x) else x for x in old]


def renew_shops(rng, old, lists, movable, pool):
    for i, sold in enumerate(old):
        for k, item in enumerate(sold):
            if lists[i][k] != item or not movable(item):
                continue
            places = [(a, b) for a, other_sold in enumerate(old) for b, was in enumerate(other_sold)
                      if movable(was) and was != item and lists[a][b] != item
                      and (a == i or (lists[a][b] not in lists[i] and item not in lists[a]))]
            if places:
                a, b = rng.choice(places)
                lists[i][k], lists[a][b] = lists[a][b], item
                continue
            fresh = [x for x in pool if x not in lists[i]]
            if fresh:
                lists[i][k] = rng.choice(fresh)


def gift_note(log, mode, changed):
    log.append(f"Objets donnés par les personnages : {changed} " + ("mélangés" if mode == "shuffle" else "aléatoires")
               + " (Master Ball, Poké Ball, CT/CS, objets rares et objets demandés ensuite gardés ; les dialogues peuvent citer l'ancien objet)")


def no_gifts(log):
    log.append("Objets donnés par les personnages : NON modifiés dans ce jeu")
