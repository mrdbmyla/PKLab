import math
import os
import random
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "app"))
import hardcore as H

NORMAL, FIRE, WATER, GRASS, ELECTRIC, PSYCHIC, DARK = 0, 9, 10, 11, 12, 13, 16
MOVES = {33: (NORMAL, 1, 40), 53: (FIRE, 2, 90), 52: (FIRE, 2, 40), 57: (WATER, 2, 90), 55: (WATER, 2, 40), 76: (GRASS, 2, 120),
         89: (4, 1, 100), 85: (ELECTRIC, 2, 90), 92: (3, 0, 0), 14: (NORMAL, 0, 0), 104: (NORMAL, 0, 0), 12: (NORMAL, 1, 1),
         63: (NORMAL, 2, 150), 153: (NORMAL, 1, 250), 399: (DARK, 2, 80), 45: (NORMAL, 0, 0), 412: (GRASS, 2, 90)}


class Game:
    tm_count = 92

    def __init__(self, types, learn, stats=(80, 60, 80, 90, 110, 80)):
        self._types, self._learn, self._stats = types, learn, list(stats)

    def types(self, s):
        return self._types.get(s, (NORMAL, NORMAL))

    def stats(self, s):
        return self._stats

    def learnset(self, s):
        return self._learn.get(s, [])

    def tm_bits(self, s):
        return 0b11 if s == 6 else 0

    def move(self, m):
        t, c, p = MOVES.get(m, (NORMAL, 0, 0))
        return {"type": t, "cat": c, "power": p, "acc": 100, "pp": 10}


def brain(types=(FIRE, 2), learn=None, gen=4, seed=1, vanilla=True, tm=None, limit=30):
    learn = learn or {6: [(33, 1), (52, 5), (53, 30), (104, 1), (12, 1), (45, 1), (153, 40), (63, 45)],
                      **{s: [(399, 20), (55, 5), (57, 30), (33, 1)] for s in range(10, 16)}}
    return H.Brain(Game({6: types}, learn), gen, tm or {0: 89, 1: 76}, {}, random.Random(seed), limit, 412, {}, None, vanilla)


class HardcoreTest(unittest.TestCase):
    def test_moves_are_known_unique_and_never_banned(self):
        for lv in (5, 15, 30, 60):
            for cat in H.CATS:
                b = brain(seed=lv).build(6, 0, lv, cat, set())
                moves = [m for m in b["moves"] if m]
                self.assertEqual(len(b["moves"]), 4)
                self.assertEqual(len(set(moves)), len(moves))
                if lv >= 30:
                    self.assertFalse(set(moves) & {12, 104, 153})

    def test_attack_follows_the_randomized_type(self):
        moves = brain(types=(WATER, WATER)).build(6, 0, 40, "Regular")["moves"]
        self.assertIn(57, moves)
        moves = brain(types=(DARK, DARK)).build(6, 0, 40, "Regular")["moves"]
        self.assertIn(399, moves)

    def test_early_trainers_stay_beatable(self):
        for cat in H.CATS:
            for m in brain().build(6, 0, 10, cat)["moves"]:
                self.assertLessEqual(MOVES[m][2] if m else 0, 65)

    def test_regular_trainers_hold_nothing(self):
        self.assertEqual(brain().build(6, 0, 50, "Regular", set())["item"], 0)
        self.assertNotEqual(brain().build(6, 0, 50, "Boss", set())["item"], 0)

    def test_choice_item_never_comes_with_a_status_move(self):
        for seed in range(80):
            b = brain(seed=seed)
            r = b.build(6, 0, 60, "Boss", set())
            if r["item"] in H.ATTACK_ONLY:
                self.assertTrue(all(m and MOVES[m][1] for m in r["moves"]))

    def test_sets_are_dropped_when_types_changed(self):
        self.assertTrue(brain().strat_sets(6, 0, 6))
        self.assertEqual(brain(types=(WATER, WATER)).strat_sets(6, 0, 6), [])
        self.assertEqual(brain(vanilla=False).strat_sets(6, 0, 6), [])

    def test_metronome_mode_is_kept(self):
        b = brain()
        b.metronome = True
        self.assertEqual(b.build(6, 0, 50, "Boss", set())["moves"], [118, 0, 0, 0])

    def test_species_without_moves(self):
        b = H.Brain(Game({}, {}), 4, {}, {}, random.Random(1), 30, 412, {})
        self.assertEqual(b.build(9, 0, 5, "Regular")["moves"], [33, 0, 0, 0])

    def test_type_chart_by_generation(self):
        self.assertEqual(H.effect(5, DARK, 8), .5)
        self.assertEqual(H.effect(6, DARK, 8), 1)
        self.assertEqual(H.effect(6, 15, 17), 0)
        self.assertEqual(H.effect(5, 15, 17), 1)
        self.assertEqual(math.prod(H.effect(7, ELECTRIC, t) for t in (WATER, 2)), 4)

    def test_team_size_grows_with_level_and_never_shrinks(self):
        self.assertEqual([H.team_size("Boss", 2, lv) for lv in (8, 14, 30, 50)], [2, 3, 5, 6])
        self.assertEqual(H.team_size("Regular", 1, 60), 1)
        for n in range(1, 7):
            for lv in range(1, 101):
                for cat in H.CATS:
                    self.assertTrue(n <= H.team_size(cat, n, lv) <= 6)

    def test_level_caps_never_go_down(self):
        levels = {1: 14, 2: 12, 3: 30, 4: None}
        self.assertEqual(H.level_caps([[1], [2], [3, 1], [4], []], levels.get), [14, 14, 30, 30, 30])

    def test_cap_receives_the_final_levels(self):
        class Module:
            STEPS = {"JEU": [[1], [2, 3]]}
            seen = None

            @classmethod
            def patch(cls, target, key, caps, log):
                cls.seen = (target, key, caps)
                return True
        self.assertTrue(H.apply_cap(Module, "JEU", b"rom", {1: 12, 2: 20, 3: 25}.get, []))
        self.assertEqual(Module.seen, (b"rom", "JEU", [12, 25]))
        self.assertEqual(H.bosses(Module, "JEU"), {1, 2, 3})
        self.assertEqual(H.bosses(Module, "AUTRE"), set())

    def test_every_game_has_a_level_cap(self):
        import level_cap_ctr
        import level_cap_ds
        import level_cap_gb
        import randomizer
        import randomizer_gen6
        import randomizer_gen7
        self.assertEqual(set(level_cap_ctr.STEPS), {*randomizer_gen6.FAMILY.values(), *randomizer_gen7.FAMILY.values()})
        self.assertEqual(set(level_cap_gb.STEPS), set(level_cap_gb.TITLES))
        self.assertTrue({"POKEMON EMER", "POKEMON FIRE", "POKEMON LEAF", "POKEMON RUBY", "POKEMON SAPP"} <= set(randomizer.GBA_CAP_KEYS))
        self.assertEqual(len(level_cap_ds.STEPS), 9)

    def test_wild_zone_too_big_keeps_one_replacement_per_species(self):
        import ctr_rom
        import randomizer_gen7 as G7
        before = struct.pack("<6I", 10, 10, 11, 0, 11, 10)
        d = bytearray(struct.pack("<6I", 50 | 1 << 16, 51, 52, 0, 53, 54))
        pairs = {(99, 99)}
        packed = G7._one_per_species(d, before, [(0, False, [0, 4, 8, 12, 16]), (0, True, [20])], pairs, 807)
        self.assertEqual(struct.unpack("<6I", ctr_rom.lz11(packed)), (50 | 1 << 16, 50, 52, 0, 52, 54))
        self.assertEqual(pairs, {(10, 50), (11, 52), (10, 54)})

    def test_data_covers_every_generation(self):
        data = H._load()
        for gen, count in ((2, 251), (3, 386), (4, 493), (5, 649), (6, 721), (7, 807)):
            block = data[str(gen)]
            self.assertEqual(len(block["types"]), count)
            self.assertGreater(len(block["sets"]), 130)
            self.assertIn("leftovers", block["items"])


if __name__ == "__main__":
    unittest.main()
