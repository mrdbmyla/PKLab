import math
import os
import random
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "app"))
import hardcore as H
import randomizer as R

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

    def abilities(self, s):
        return [66, 0, 94]

    def move(self, m):
        t, c, p = MOVES.get(m, (NORMAL, 0, 0))
        return {"type": t, "cat": c, "power": p, "acc": 100, "pp": 10}


def brain(types=(FIRE, 2), learn=None, gen=4, seed=1, vanilla=True, tm=None, limit=30):
    learn = learn or {6: [(33, 1), (52, 5), (53, 30), (104, 1), (12, 1), (45, 1), (153, 40), (63, 45)],
                      **{s: [(399, 20), (55, 5), (57, 30), (33, 1)] for s in range(10, 16)}}
    return H.Brain(Game({6: types}, learn), gen, tm or {0: 89, 1: 76}, {}, random.Random(seed), limit, 412, {}, None, vanilla)


class HardcoreTest(unittest.TestCase):
    def build(self, sets=None, **kw):
        b = brain(**kw)
        if sets is not None:
            b.sets = {"6": sets}
        return b, b.build(6, 0, set())

    def test_moves_are_unique_and_never_banned(self):
        for seed in range(30):
            _, out = self.build([], seed=seed)
            moves = [m for m in out["moves"] if m]
            self.assertEqual(len(out["moves"]), 4)
            self.assertEqual(len(set(moves)), len(moves))
            self.assertFalse(set(moves) & {12, 104, 153})

    def test_chosen_set_is_used_as_is(self):
        chosen = [[57, 89, 14, 85], [53], [234], 13, 66, ""]
        b, out = self.build([chosen])
        self.assertEqual(out, {"moves": [57, 89, 14, 85], "item": 234, "nature": 13, "ability": 0})

    def test_unusable_moves_are_replaced_by_the_next_ones(self):
        _, out = self.build([[[57, 237, 226, 999], [89, 53], [], 3, 94, ""]])
        self.assertEqual(out["moves"][:3], [57, 89, 53])
        self.assertTrue(out["moves"][3])
        self.assertEqual(out["ability"], 2)

    def test_filler_does_not_repeat_a_type_first(self):
        b, out = self.build([[[57, 89, 85], [], [], 3, 66, ""]])
        self.assertEqual(out["moves"][:3], [57, 89, 85])
        last = b.move(out["moves"][3])
        self.assertTrue(not last["cat"] or last["type"] not in {b.move(m)["type"] for m in (57, 89, 85)})

    def test_nature_never_lowers_a_used_attack(self):
        lowered = {1: {5, 10, 15, 20}, 2: {3, 8, 13, 23}}
        for role in ("Staller", "Bulky Support", "Wallbreaker", "Fast Attacker", "Setup Sweeper"):
            for seed in range(20):
                b, out = self.build([[[], [57, 89, 85, 53, 14, 200], [], -1, 0, role]], seed=seed)
                for m in out["moves"]:
                    self.assertNotIn(out["nature"], lowered.get(b.move(m)["cat"], ()))

    def test_ability_missing_from_the_game_is_left_alone(self):
        _, out = self.build([[[57, 89, 85, 53], [], [273], 3, 62, ""]])
        self.assertIsNone(out["ability"])
        self.assertNotEqual(out["item"], 273)

    def test_role_pool_only_uses_its_moves(self):
        for seed in range(20):
            _, out = self.build([[[], [57, 89, 85, 53, 14], [234], -1, 66, "Setup Sweeper"]], seed=seed)
            self.assertLessEqual(set(out["moves"]), {57, 89, 85, 53, 14})

    def test_attack_follows_the_randomized_type(self):
        self.assertIn(57, brain(types=(WATER, WATER)).build(6, 0)["moves"])
        self.assertIn(399, brain(types=(DARK, DARK)).build(6, 0)["moves"])

    def test_choice_item_never_comes_with_a_status_move(self):
        for moves in ([57, 89, 85, 14], [57, 89, 85, 53]):
            _, out = self.build([[moves, [], [287, 234], 3, 66, ""]])
            self.assertEqual(out["item"], 234 if 14 in moves else 287)

    def test_sets_are_dropped_when_types_changed(self):
        self.assertTrue(brain().strat_sets(6, 0, 6))
        self.assertEqual(brain(types=(WATER, WATER)).strat_sets(6, 0, 6), [])
        self.assertEqual(brain(vanilla=False).strat_sets(6, 0, 6), [])

    def test_metronome_mode_is_kept(self):
        b = brain()
        b.metronome = True
        self.assertEqual(b.build(6, 0, set())["moves"], [118, 0, 0, 0])

    def test_species_without_moves(self):
        b = H.Brain(Game({}, {}), 4, {}, {}, random.Random(1), 30, 412, {})
        b.sets = {}
        self.assertEqual(b.build(9, 0)["moves"], [33, 0, 0, 0])

    def test_type_chart_by_generation(self):
        self.assertEqual(H.effect(5, DARK, 8), .5)
        self.assertEqual(H.effect(6, DARK, 8), 1)
        self.assertEqual(H.effect(6, 15, 17), 0)
        self.assertEqual(H.effect(5, 15, 17), 1)
        self.assertEqual(math.prod(H.effect(7, ELECTRIC, t) for t in (WATER, 2)), 4)

    def test_rom_without_randomization_is_not_called_random(self):
        off = {k: "off" if isinstance(v, str) else v for k, v in R.DEFAULTS.items()}
        self.assertEqual(R.rom_label(dict(off, hardcore=True, levelCap=True)), "Hardcore")
        self.assertNotEqual(R.rom_label(dict(off, hardcore=True, wild="zone")), "Hardcore")
        self.assertNotEqual(R.rom_label(off), "Hardcore")

    def test_ivs_rise_with_the_level(self):
        curve = [H.trainer_iv(lv) for lv in range(1, 101)]
        self.assertEqual(curve, sorted(curve))
        self.assertEqual((H.trainer_iv(5), H.trainer_iv(12), H.trainer_iv(50), H.trainer_iv(100)), (1, 6, 31, 31))
        self.assertEqual([H.iv_byte(v) * 31 // 255 for v in range(32)], list(range(32)))
        self.assertEqual((H.iv_byte(0), H.iv_byte(31)), (0, 255))

    def test_xy_oras_read_the_low_five_bits_of_the_iv_byte(self):
        self.assertEqual([H.iv_byte6(0, v) for v in (0, 6, 16, 31)], [0, 6, 16, 31])
        self.assertEqual((H.iv_byte6(250, 6), H.iv_byte6(250, 31), H.iv_byte6(160, 6)), (26, 31, 6))

    def test_only_the_ace_of_a_boss_is_perfect(self):
        h = H.Hardcore.__new__(H.Hardcore)
        h.brain, h.base, h.lines, h.trainers, h.mons, h.items = brain(), {}, [], 0, 0, 0
        for cat, wanted in (("Boss", [6, 31, 6]), ("Regular", [6, 7, 6])):
            mons = [{"s": 6, "lv": lv, "item": 0} for lv in (12, 14, 12)]
            h.equip(cat, mons, "Albert")
            self.assertEqual([m["ivs"] for m in mons], wanted)

    def test_gold_class_ivs_never_drop_and_never_make_a_shiny(self):
        self.assertEqual(H.class_dvs(b"\x9a\x77", 9), b"\x9a\x77")
        self.assertEqual(H.class_dvs(b"\x9a\x77", 60), b"\xff\xff")
        for old in (b"\0\0", b"\xea\xaa", b"\x98\x88"):
            for lv in range(1, 101):
                a, b = H.class_dvs(old, lv)
                self.assertFalse(a & 15 == 10 and b == 0xAA and a >> 4 & 2, (old, lv))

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
            for sets in block["sets"].values():
                for moves, more, items, nature, ability, role in sets:
                    self.assertTrue(len(moves) >= 3 or len(moves) + len(more) >= 1)
                    self.assertTrue(-1 <= nature < 25 and (gen > 2 or nature < 0 and not ability))
            self.assertIn("leftovers", block["items"])


if __name__ == "__main__":
    unittest.main()
