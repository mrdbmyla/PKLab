import json
import random
import struct
import subprocess
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, r"C:\pkmn\app")
import live_nds as L


def fill(rng, world, party, game):
    start, targets = party + game["box_offset"], {}
    for _ in range(rng.randrange(1, 8)):
        mon = L.Mon(rng, game["gen"], (1, 2))
        mon.sum, mon.species = rng.random() < 0.97, rng.randrange(1, 494)
        box, slot = rng.randrange(-1, game["box_count"] + 1), rng.randrange(30)
        at = start + box * game["box_stride"] + slot * 136
        world.put(at, mon.raw(236)[:136])
        targets[mon.pid] = mon.species if rng.random() < 0.8 else mon.species + 1
        if rng.random() < 0.5:
            targets[rng.getrandbits(32)] = 25
    return targets


def main():
    rust = subprocess.Popen([sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    seen = {"trouvés": 0, "vide": 0, "refus": 0}
    for seed in range(int(sys.argv[2]) if len(sys.argv) > 2 else 180):
        rng, key = random.Random(seed), L.KEYS[seed % len(L.KEYS)]
        ram = bytearray(L.SIZE)
        world = L.World(rng, key, ram, False)
        world.render()
        reader = L.nds.NdsReader.locate(L.Mem(ram), (L.HOST, key))
        if not reader:
            continue
        party, game = world.party_at(), L.GAMES[key]
        targets = fill(rng, world, party, game)
        asked = party if rng.random() < 0.9 else party + 4
        wanted = reader.boxed_matches(asked, targets)
        wanted = None if wanted is None else sorted(wanted)
        head = json.dumps({"key": key, "party": asked, "targets": list(targets.items())}).encode()
        rust.stdin.write(struct.pack("<I", len(head)) + head + ram)
        rust.stdin.flush()
        found = json.loads(rust.stdout.readline() or b'"arret"')
        if wanted != found:
            raise SystemExit(f"écart {seed} {key} Python {wanted} Rust {found}")
        seen["refus" if wanted is None else "trouvés" if wanted else "vide"] += 1
    rust.stdin.close()
    print("aucun écart", seen)


main()