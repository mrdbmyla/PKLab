import json
import struct
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import nds_reader as nds

BASE = 0x02200000


class Mine5(unittest.TestCase):
    def active(self, groups, style, party=4):
        size = 0x100000
        ram = bytearray(size)
        for g, slots in enumerate(groups):
            for i, n in enumerate(slots):
                struct.pack_into("<I", ram, 0x38F80 + g * 0x1C + i * 4, BASE + 0x90000 + n * 0x10)
                struct.pack_into("<I", ram, 0x90000 + n * 0x10, BASE + 0xA0000 + n * 0x100)
            struct.pack_into("<I", ram, 0x38F80 + g * 0x1C + 0x18, len(slots))
        ram[0x76978] = style
        reader = nds.NdsReader(SimpleNamespace(pm=SimpleNamespace(read_bytes=lambda a, n: bytes(ram[a - BASE:a - BASE + n]))), 0, "POKEMON B2")
        mon = lambda n: {"pid": 100 + n, "ot": 1, "hpMax": 50 + n}
        mons = [mon(n) for n in range(party)]
        with patch.object(reader, "host", side_effect=lambda a: a), patch.object(reader, "in_ram", side_effect=lambda a: BASE <= a < BASE + size), \
                patch.object(reader, "u32", side_effect=lambda a: struct.unpack_from("<I", ram, a - BASE)[0]), \
                patch.object(reader, "decode", side_effect=lambda a: mon((a - BASE - 0xA0000) // 0x100)):
            reader._mark_mine5(BASE, mons)
        return [i for i, m in enumerate(mons) if m.get("active")]

    def test_single_uses_the_switched_in_pokemon(self):
        self.assertEqual(self.active([[2, 1, 0, 3], [9]], 0), [2])

    def test_double_marks_two(self):
        self.assertEqual(self.active([[1, 3, 0, 2], [9, 10]], 1), [1, 3])

    def test_multi_ignores_the_partner(self):
        self.assertEqual(self.active([[1, 0], [9], [20, 21], [10]], 1), [1])

    def test_unknown_table_marks_nothing(self):
        self.assertEqual(self.active([], 0), [])


def mon(species, hp=20, **extra):
    return {"species": species, "level": 5, "hpCur": hp, "hpMax": 20, "pid": species, "ability": None, "nature": None,
            "ivs": dict.fromkeys(("hp", "atk", "def", "spa", "spd", "spe"), 1), **extra}


class Output(unittest.TestCase):
    def write(self, foes, party, kind, me=None, seen=()):
        state = SimpleNamespace(hack_mode=False, minimap_bundle=None, catch_ctx=None, last_signature=None, last_write_time=0, tick=0,
                                player_empty_streak=0, last_player_entries=[], log=self.fail)
        tracked = SimpleNamespace(update=lambda *a, **k: None, fight=lambda *a: (1, me), seen_foes=lambda: list(seen))
        with patch.object(app, "TRACKER", tracked):
            app.State._write_output(state, "EMERALD", [(str(i), m) for i, m in enumerate(foes)],
                                          [{"label": str(i), "mon": m, "name": "", "t1": 1, "t2": None} for i, m in enumerate(party)], kind)
        return json.loads(state.last_output_json)

    def flags(self, rows):
        return [m["id"] for m in rows if m.get("active")]

    def test_double_battle_flags_both_sides(self):
        out = self.write([mon(1, active=True), mon(4, active=True)], [mon(7), mon(25, active=True), mon(6, active=True)], "wild")
        self.assertEqual((self.flags(out["mons"]), self.flags(out["playerMons"])), ([1, 4], [25, 6]))

    def test_tracker_names_the_active_one_when_the_game_does_not(self):
        out = self.write([mon(1)], [mon(7), mon(25)], "wild", me=app.tracker.mon_key(mon(25)))
        self.assertEqual((self.flags(out["mons"]), self.flags(out["playerMons"])), ([1], [25]))

    def test_fainted_or_outside_battle_is_never_active(self):
        out = self.write([mon(1)], [mon(7, 0, active=True)], "wild")
        self.assertEqual(self.flags(out["playerMons"]), [])
        self.assertEqual(self.flags(self.write([], [mon(7, active=True)], None)["playerMons"]), [])

    def test_trainer_never_reveals_an_unseen_pokemon(self):
        foes = [mon(1, 0), mon(4, active=True), mon(150), mon(151)]
        out = self.write(foes, [mon(7)], "trainer", seen=[app.tracker.mon_key(foes[0]), app.tracker.mon_key(foes[1])])
        self.assertEqual(([m["id"] for m in out["mons"]], [m["id"] for m in out["foeBench"]], out["foeUnseen"]), ([4], [1], 2))
        self.assertFalse({150, 151} & {m["id"] for m in out["mons"] + out["foeBench"]})


class Catch(unittest.TestCase):
    def shown(self, gen, balls):
        def odds(ctx, *_):
            return {"gen": gen, "balls": [{"item": i, "qty": q, "pct": 20} for i, q in ctx["balls"] or [] if q > 0]}
        state = SimpleNamespace(_catch_odds=odds)
        return app.State._catch_shown(state, {"gen": gen, "balls": balls}, "JEU", {}, [], 0)

    def test_bag_balls_are_used_when_present(self):
        out = self.shown(5, [[2, 3]])
        self.assertEqual([b["item"] for b in out["balls"]], [2])
        self.assertNotIn("noBall", out)

    def test_poke_ball_is_the_reference_without_balls(self):
        for gen, ball in ((2, 5), (3, 4), (5, 4), (7, 4)):
            for balls, why in (([], "none"), ([[2, 0]], "none"), (None, "unread")):
                out = self.shown(gen, balls)
                self.assertEqual(([b["item"] for b in out["balls"]], out["noBall"]), ([ball], why))

    def test_unknown_species_shows_nothing(self):
        state = SimpleNamespace(_catch_odds=lambda *a: None)
        self.assertIsNone(app.State._catch_shown(state, {"gen": 5, "balls": []}, "JEU", {}, [], 0))


class Layout(unittest.TestCase):
    def test_ds_ratio_follows_the_screen_layout(self):
        for settings, want in (({}, 2 / 3), ({"ScreenLayout": 1}, 2 / 3), ({"ScreenLayout": 2}, 8 / 3), ({"ScreenSizing": 4}, 4 / 3), ({"ScreenLayout": 3}, 2)):
            self.assertAlmostEqual(app._ds_ratio(settings), want, places=3)

    def place(self, band, social=None, width=1920):
        with patch.multiple(app, CURRENT_CANVAS_HWND=1, OWN_HWND=2, CURRENT_SIDEBAR_PX=320, CURRENT_BAND_PX=band, _SOCIAL_GAME_LAYOUT=social,
                            _SOCIAL_GAME_CLIPPED=None, _LAST_RESIZE_PARAMS=None, _EMBED_PLACED=(1, (0, 0, 1, 1)), _SOCIAL_GAME_DISABLED={9}), \
                patch.object(app, "_user32"), patch.object(app, "_client_size", return_value=(width, 1009)), \
                patch.object(app.shiny4, "active", return_value=False), patch.object(app.shiny4, "_clip"), patch.object(app, "_fit_and_center") as fit:
            app._resize_embedded_canvas()
        return fit.call_args.args[2:]

    def test_bands_surround_the_game(self):
        self.assertEqual(self.place(480), (800, 48, 640, 961))
        self.assertEqual(self.place(0), (320, 48, 1600, 961))
        self.assertEqual(self.place(900, width=1000), (560, 48, 200, 961))

    def test_friends_drawer_keeps_the_whole_area(self):
        self.assertEqual(self.place(480, (0.0, False))[:3], (320, 48, 1600))

    def test_hostile_band_is_ignored(self):
        with patch.object(app, "resize_embedded_canvas"):
            for bad in ("9", None, -5, 1e9, float("nan"), True):
                app.set_sidebar_collapsed(False, bad)
                self.assertEqual(app.CURRENT_BAND_PX, 0)
            app.set_sidebar_collapsed(False, 480.4)
            self.assertEqual(app.CURRENT_BAND_PX, 480)
            app.set_sidebar_collapsed(False)


if __name__ == "__main__":
    unittest.main()
