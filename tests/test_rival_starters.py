import functools
import os
import random
import struct
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))
import i18n
import randomizer as R
import randomizer_gen2 as G2
import randomizer_gen3 as G3
import randomizer_gen4 as G4
import randomizer_gen6 as G6
import randomizer_gen7 as G7

STARTERS = {2: G2.STARTERS, 3: G3.STARTERS3["E"], 4: G4.STARTERS4["dp"], 5: R.STARTERS, 6: G6.STARTERS["XY"], 7: G7.STARTERS}
CHOSEN = (4, 133, 1)
OFF = {k: "off" if isinstance(v, str) else False if isinstance(v, bool) else 0 if isinstance(v, int) else v
       for k, v in R.DEFAULTS.items()}


def lines(gen):
    level = G2.EVO_LEVEL if gen == 2 else 4
    out = {4: [(level, 16, 5)], 5: [(level, 36, 6)], 1: [(level, 16, 2)], 2: [(level, 32, 3)],
           133: [(level, 20, 134), (level, 20, 135)]}
    for first in STARTERS[gen]:
        out[first] = [(level, 17, first + 1)]
        out[first + 1] = [(level, 36, first + 2)]
    return out


class Fake:
    def __init__(self, gen, teams):
        self.evos, self.max = lines(gen), 807
        self.rom, self.key = bytearray(0x4000), "POKEMON D"
        self.p = {"trdata": "data", "trpoke": "poke", "seal": 0}
        self.teams = teams

    def evolutions(self, s):
        return self.evos.get(s, [])

    def abilities(self, _):
        return [0, 0]

    def types(self, _):
        return 0, 0

    def class_names(self):
        return ["Rival"]

    def trainers(self):
        return [0x100 + 40 * i for i in range(len(self.teams))]

    def nat(self, s):
        return s

    internal = nat

    def spans(self, _, what):
        size, first = (8, 0x100) if what == "data" else (48, 0x1000)
        return [(first + size * i, first + size * (i + 1)) for i in range(len(self.teams) + 1)]


class Six(G6.Gen6Rom):
    __init__, evolutions, types = Fake.__init__, Fake.evolutions, Fake.types


class Seven(G7.Gen7Rom):
    __init__, evolutions, types = Fake.__init__, Fake.evolutions, Fake.types


def play(gen, teams, starters=CHOSEN, seed=1, **options):
    opts, log, rng = {**OFF, "rivalStarter": True, **options}, [], random.Random(seed)
    chosen = dict(zip(STARTERS[gen], starters)) if starters else None
    pre = {t: s for s, row in lines(gen).items() for _, _, t in row}
    common = (rng, opts, [10], {}, log, str)
    if gen in (6, 7):
        g = (Six if gen == 6 else Seven)(gen, teams)
        g.family, g.class_names = "XY", ["Dresseur"]
        g.tr_data = [b""] + [bytes([0, 0, 0, len(t)]) for t in teams]
        if gen == 6:
            g.tr_poke = [b""] + [b"".join(struct.pack("<4H", 0, lv, s, 0) for s, lv in t) for t in teams]
            made = G6._trainers(g, *common, None, chosen, R)[0][1:]
            return [[struct.unpack_from("<H", b, 8 * k + 4)[0] for k in range(len(t))] for b, t in zip(made, teams)], log
        g.tr_poke = [b""] + [b"".join(struct.pack("<14x2H14x", lv, s) for s, lv in t) for t in teams]
        made = G7._trainers(g, *common, None, chosen, R)[0]
        blobs = [made.get(i + 1, g.tr_poke[i + 1]) for i in range(len(teams))]
        return [[struct.unpack_from("<H", b, 32 * k + 16)[0] for k in range(len(t))] for b, t in zip(blobs, teams)], log
    g = Fake(gen, teams)
    kinds = (R._type_list, None, None)
    if gen == 2:
        spots = [[0x1000 + 48 * i + 2 * k for k in range(len(t))] for i, t in enumerate(teams)]
        for place, team in zip(spots, teams):
            for at, (s, lv) in zip(place, team):
                g.rom[at:at + 2] = bytes([lv, s])
        g.trainer_groups = [(min(G2.RIVAL_CLASSES), [("?", [(at, None, None) for at in place]) for place in spots])]
        G2._trainers(g, *common, None, chosen, R)
        return [[g.rom[at + 1] for at in place] for place in spots], log
    size = {3: 8, 4: 6, 5: 8}[gen]
    starts = [0x1000 + 48 * (i + (gen > 3)) for i in range(len(teams))]
    for i, (start, team) in enumerate(zip(starts, teams)):
        if gen == 3:
            g.rom[0x100 + 40 * i + 32] = len(team)
            struct.pack_into("<I", g.rom, 0x100 + 40 * i + 36, G3.GBA + start)
        else:
            g.rom[0x100 + 8 * (i + 1) + 3] = len(team)
        for k, (s, lv) in enumerate(team):
            struct.pack_into("<HH", g.rom, start + size * k + 2, lv, s)
    with patch.object(R, "narc_spans", g.spans), patch.object(R, "_class_names", lambda _: ["Rival"]), \
            patch.object(G4, "class_names", lambda _: ["Rival"]):
        if gen == 3:
            G3.randomize_trainers(g, *common, None, *kinds, STARTERS[3], chosen, pre)
        elif gen == 4:
            G4.randomize_trainers(g, *common, None, *kinds, chosen, pre)
        else:
            R._randomize_trainers(g, *common, chosen)
    return [[struct.unpack_from("<H", g.rom, start + size * k + 4)[0] for k in range(len(t))]
            for start, t in zip(starts, teams)], log


def every_generation(test):
    @functools.wraps(test)
    def run(self):
        for gen, starters in STARTERS.items():
            with self.subTest(generation=gen):
                test(self, gen, *starters)
    return run


class RivalStarters(unittest.TestCase):
    @every_generation
    def test_the_rival_follows_new_starters_when_trainers_are_kept(self, gen, a, b, c):
        self.assertEqual(play(gen, [[(a, 5)], [(a + 1, 20)], [(c + 2, 40)]])[0], [[4], [5], [3]])

    @every_generation
    def test_the_rival_keeps_its_starters_when_the_option_is_off(self, gen, a, b, c):
        self.assertEqual(play(gen, [[(a, 5)], [(a + 1, 20)]], rivalStarter=False)[0], [[a], [a + 1]])

    @every_generation
    def test_the_new_starter_evolves_with_its_level(self, gen, a, b, c):
        teams = [[(a, 15)], [(a, 16)], [(a, 48)], [(a + 1, 35)], [(a + 1, 36)], [(c + 1, 33)], [(a + 2, 10)]]
        self.assertEqual(play(gen, teams, evolveByLevel=True)[0], [[4], [5], [6], [5], [6], [3], [6]])
        self.assertEqual(play(gen, teams)[0], [[4], [4], [4], [5], [5], [2], [6]])

    @every_generation
    def test_changed_levels_are_the_ones_that_count(self, gen, a, b, c):
        self.assertEqual(play(gen, [[(a + 1, 32)]], evolveByLevel=True, trainerLevels=50)[0], [[6]])

    @every_generation
    def test_every_fight_keeps_the_same_branch(self, gen, a, b, c):
        made = {play(gen, [[(b, 30)]] * 6, seed=seed, evolveByLevel=True)[0][i][0] for seed in range(8) for i in range(6)}
        self.assertEqual(made, {134})

    @every_generation
    def test_original_starters_evolve_too(self, gen, a, b, c):
        for rival in (True, False):
            made = play(gen, [[(a, 21)], [(a + 1, 39)], [(a, 10)]], None, evolveByLevel=True, rivalStarter=rival)[0]
            self.assertEqual(made, [[a + 1], [a + 2], [a]])

    @every_generation
    def test_the_report_names_the_option(self, gen, a, b, c):
        text = ", Pokémon évolués selon leur niveau"
        on, off = (play(gen, [[(a, 5)]], None, evolveByLevel=v, trainerLevels=10)[1][-1] for v in (True, False))
        self.assertIn("Dresseurs : off", on)
        self.assertIn(text, on)
        self.assertNotIn(text, off)
        for lang, words in (("en", "Pokémon evolved according to their level"), ("es", "Pokémon evolucionados según su nivel")):
            self.assertIn(words, i18n.tr(on, lang))


if __name__ == "__main__":
    unittest.main()
