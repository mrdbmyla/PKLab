import ast
import hashlib
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import save_fixtures as F
import save_repair as R
import save_copies as C
from test_save_repair_api import APP, load_app

KEY = "POKEMON B"


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def gen5(name="Ash", box=1, family="BW", hours=12):
    raw = F.make_gen5(family, party=[F.make_pk45(5)])
    text = (name + "\uffff").encode("utf-16le").ljust(16, b"\0")
    raw[0x19404:0x19414] = text
    raw[0x19424:0x19427] = bytes((hours, 0, 34))
    raw[0x400 + 0xE00] = box
    F.gen5_seal(raw, family)
    d = F.SE.GEN5_BLOCKS[family]["backup"]
    raw[d:2 * d] = raw[0:d]
    return bytes(raw)


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        self.path = str(self.dir / "Noire.sav")
        self.current, self.old = gen5(box=2, hours=20), gen5(box=1)
        Path(self.path).write_bytes(self.current)

    def put(self, name, raw=None):
        (self.dir / name).write_bytes(self.old if raw is None else raw)
        return name

    def snapshot(self):
        return {p.name: p.read_bytes() for p in self.dir.iterdir() if p.is_file()}

    def row(self, name, key=KEY):
        return next(c for c in C.list_copies(self.path, key)["copies"] if c["name"] == name)

    def restore(self, name, **kw):
        args = {"sha256": sha(self.current), "copy_sha256": sha((self.dir / name).read_bytes()), "key": KEY, **kw}
        return C.restore_copy(self.path, name, **args)


class ListTests(Base):
    def test_only_names_created_by_pklab_are_listed(self):
        good = ["Noire.sav.bak", "Noire.sav.avant_restauration", "Noire.sav.avant_shiny4_garde",
                "Noire.sav.avant_reparation-20261221-120000", "Noire.sav.avant_reparation-20261221-120000-2",
                "Noire.sav.avant_retour-20261221-130000", "Noire.sav.1766300000.bak", "Noire.sav.ab_9xy01.bak",
                "Noire.ml1.sav.bak", "Noire.ml1.sav.ab_9xy01.bak"]
        for n in good + ["Noire2.sav.bak", "Noire.sav.bak.txt", "Noire.ml1", "Blanche.sav", "Noire.sav.avant_retour-x",
                         "XNoire.sav.bak", "Noire.sav.old", "Noire.ml12.sav.bak"]:
            self.put(n)
        (self.dir / "Noire.sav.12345.bak").mkdir()
        before = self.snapshot()
        self.assertEqual({c["name"] for c in C.list_copies(self.path, KEY)["copies"]}, set(good))
        self.assertEqual(self.snapshot(), before)

    def test_row_details(self):
        self.put("Noire.sav.avant_reparation-20261221-120000")
        self.put("Noire.sav.bak", self.current)
        out = C.list_copies(self.path, KEY)
        self.assertEqual(out["sha256"], sha(self.current))
        row = self.row("Noire.sav.avant_reparation-20261221-120000")
        self.assertEqual((row["state"], row["size"], row["identical"], row["refusal"], row["sha256"]),
                         ("ok", 0x80000, False, None, sha(self.old)))
        self.assertEqual((row["player"]["name"], row["player"]["playtime"]), ("Ash", [12, 34]))
        self.assertEqual(__import__("time").localtime(row["date"] / 1000)[:6], (2026, 12, 21, 12, 0, 0))
        same = self.row("Noire.sav.bak")
        self.assertTrue(same["identical"])
        self.assertEqual(same["refusal"], C.IDENTICAL)

    def test_newest_first(self):
        for n in ("Noire.sav.avant_retour-20200101-000000", "Noire.sav.avant_retour-20260101-000000",
                  "Noire.sav.1600000000.bak"):
            self.put(n)
        self.assertEqual([c["name"] for c in C.list_copies(self.path, KEY)["copies"]],
                         ["Noire.sav.avant_retour-20260101-000000", "Noire.sav.1600000000.bak",
                          "Noire.sav.avant_retour-20200101-000000"])

    def test_refusals(self):
        broken = bytearray(self.old)
        broken[0x3400 + 0x20] ^= 0xFF
        for raw, reason in ((bytes(broken), C.DAMAGED), (b"\xFF" * 0x80000, C.BLANK), (b"", C.UNSUPPORTED),
                            (self.old[:1000], C.UNSUPPORTED), (b"x" * (2 << 20), C.UNSUPPORTED),
                            (gen5(family="B2W2"), C.OTHER_GAME), (bytes(F.make_gen3()), C.OTHER_GAME)):
            with self.subTest(reason=reason, size=len(raw)):
                self.put("Noire.sav.bak", raw)
                self.assertEqual(self.row("Noire.sav.bak")["refusal"], reason)
                before = self.snapshot()
                with self.assertRaises(ValueError):
                    self.restore("Noire.sav.bak")
                self.assertEqual(self.snapshot(), before)

    def test_game_is_compared_without_rom(self):
        self.put("Noire.sav.bak", gen5(family="B2W2"))
        self.assertEqual(self.row("Noire.sav.bak", None)["refusal"], C.OTHER_GAME)
        self.put("Noire.sav.bak")
        self.assertIsNone(self.row("Noire.sav.bak", None)["refusal"])

    def test_unreadable_current_needs_the_rom(self):
        Path(self.path).write_bytes(b"\xFF" * 0x80000)
        self.put("Noire.sav.bak")
        self.assertEqual(self.row("Noire.sav.bak", None)["refusal"], C.UNKNOWN_GAME)
        self.assertIsNone(self.row("Noire.sav.bak", KEY)["refusal"])

    def test_other_trainer_is_flagged(self):
        self.put("Noire.sav.bak", gen5(name="Red"))
        row = self.row("Noire.sav.bak")
        self.assertIsNone(row["refusal"])
        self.assertEqual(row["warnings"], [C.OTHER_TRAINER])

    def test_playtime_of_each_generation(self):
        for raw in (F.make_gen2(), F.make_gen3(), F.make_gen4(), F.make_gen5(), F.make_gen6(), F.make_gen7("SM"),
                    F.make_gen7("USUM")):
            with self.subTest(size=len(raw)):
                player = C._player(bytes(raw), None)
                self.assertIsNotNone(player)
                self.assertIn(player["playtime"], (None, [0, 0]) if len(raw) == 0x65600 else ([0, 0],))


class RestoreTests(Base):
    def test_restore_keeps_every_copy_and_the_current_state(self):
        self.put("Noire.sav.bak", b"original-bak")
        self.put("Noire.sav.avant_restauration")
        before = self.snapshot()
        res = self.restore("Noire.sav.avant_restauration", now=1_700_000_000)
        self.assertEqual(Path(self.path).read_bytes(), self.old)
        self.assertEqual(Path(res["backup"]).read_bytes(), self.current)
        self.assertRegex(os.path.basename(res["backup"]), r"^Noire\.sav\.avant_retour-\d{8}-\d{6}$")
        after = self.snapshot()
        self.assertEqual(len(after), len(before) + 1)
        for n in before:
            if n != "Noire.sav":
                self.assertEqual(after[n], before[n])
        self.current = self.old
        res2 = self.restore(os.path.basename(res["backup"]), now=1_700_000_000)
        self.assertNotEqual(res2["backup"], res["backup"])
        self.assertEqual(Path(self.path).read_bytes(), before["Noire.sav"])

    def test_no_bak_is_created(self):
        self.put("Noire.sav.avant_restauration")
        self.restore("Noire.sav.avant_restauration")
        self.assertFalse((self.dir / "Noire.sav.bak").exists())

    def test_names_outside_the_list_are_refused(self):
        sub = self.dir / "sub"
        sub.mkdir()
        (sub / "Noire.sav.bak").write_bytes(self.old)
        self.put("Autre.sav")
        before = self.snapshot()
        for name in ("sub/Noire.sav.bak", "sub\\Noire.sav.bak", "../Noire.sav.bak", "Autre.sav", "Noire.sav", "",
                     str(sub / "Noire.sav.bak"), "Noire.sav.bak", "Noire.sav.bak\0", None, 3):
            with self.subTest(name=name), self.assertRaises(ValueError):
                C.restore_copy(self.path, name, sha(self.current), sha(self.old), KEY)
        self.assertEqual(self.snapshot(), before)

    def test_symlinks_are_ignored(self):
        self.put("cible.sav")
        try:
            os.symlink(self.dir / "cible.sav", self.dir / "Noire.sav.bak")
        except OSError:
            self.skipTest("liens symboliques indisponibles")
        self.assertEqual(C.list_copies(self.path, KEY)["copies"], [])

    def test_link_entries_are_skipped_without_privileges(self):
        self.put("Noire.sav.bak")
        real = os.scandir

        class Entry:
            def __init__(self, e):
                self.e, self.name, self.path = e, e.name, e.path

            def is_symlink(self):
                return self.name.endswith(".bak")

            def is_file(self, follow_symlinks=True):
                return True

            def stat(self, follow_symlinks=True):
                return self.e.stat()

        class Scan:
            def __init__(self, p):
                self.entries = [Entry(e) for e in real(p)]

            def __enter__(self):
                return iter(self.entries)

            def __exit__(self, *a):
                return False

        with patch.object(C.os, "scandir", Scan):
            self.assertEqual(C.find_copies(self.path), [])

    def test_changed_files_are_refused(self):
        self.put("Noire.sav.bak")
        before = self.snapshot()
        with self.assertRaises(ValueError):
            self.restore("Noire.sav.bak", sha256="0" * 64)
        with self.assertRaises(ValueError):
            self.restore("Noire.sav.bak", copy_sha256="0" * 64)
        self.assertEqual(self.snapshot(), before)

    def test_save_written_after_the_backup_is_kept(self):
        self.put("Noire.sav.bak")
        real = R._write_backup

        def then_game_writes(path, raw, *a):
            out = real(path, raw, *a)
            Path(path).write_bytes(b"E" * 0x80000)
            return out

        with patch.object(R, "_write_backup", then_game_writes), self.assertRaises(ValueError):
            self.restore("Noire.sav.bak")
        self.assertEqual(Path(self.path).read_bytes(), b"E" * 0x80000)

    def test_emulator_started_meanwhile_stops_the_write(self):
        self.put("Noire.sav.bak")

        def check():
            raise ValueError("émulateur ouvert")

        with self.assertRaisesRegex(ValueError, "émulateur ouvert"):
            self.restore("Noire.sav.bak", check=check)
        self.assertEqual(Path(self.path).read_bytes(), self.current)
        self.assertFalse([n for n in os.listdir(self.dir) if n.startswith(".pklab-")])

    def test_save_written_during_the_emulator_check_is_kept(self):
        self.put("Noire.sav.bak")
        with self.assertRaises(ValueError):
            self.restore("Noire.sav.bak", check=lambda: Path(self.path).write_bytes(b"E" * 0x80000))
        self.assertEqual(Path(self.path).read_bytes(), b"E" * 0x80000)
        self.assertFalse([n for n in os.listdir(self.dir) if n.startswith(".pklab-")])

    def test_failed_replace_keeps_the_save(self):
        self.put("Noire.sav.bak")
        with patch.object(os, "replace", side_effect=OSError("injected")), self.assertRaises(OSError):
            self.restore("Noire.sav.bak")
        self.assertEqual(Path(self.path).read_bytes(), self.current)
        self.assertEqual((self.dir / "Noire.sav.bak").read_bytes(), self.old)

    def test_unwritable_backup_stops_everything(self):
        self.put("Noire.sav.bak")
        before = self.snapshot()
        with patch.object(R, "_write_backup", side_effect=OSError("disque plein")), self.assertRaises(OSError):
            self.restore("Noire.sav.bak")
        self.assertEqual(self.snapshot(), before)


class RestoreOriginalTests(Base):
    def app(self, **kw):
        ns = load_app(self.path, **kw)
        node = next(n for n in ast.parse(APP.read_bytes()).body
                    if isinstance(n, ast.FunctionDef) and n.name == "save_restore")
        ns.update(save_copies=C, Path=Path)
        exec(compile(ast.Module(body=[node], type_ignores=[]), "app.py", "exec"), ns)
        return ns, lambda: ns["_save_editor_mutation"](ns["save_restore"], {"path": self.path})

    def test_second_click_never_loses_the_recent_game(self):
        self.put("Noire.sav.bak")
        ns, click = self.app()
        first, second = click(), click()
        self.assertTrue(first["ok"] and second["ok"], (first, second))
        self.assertEqual((first["changed"], second["changed"], second["kept"]), (True, False, None))
        self.assertRegex(first["kept"], r"^Noire\.sav\.avant_restauration-\d{8}-\d{6}$")
        self.assertEqual((self.dir / first["kept"]).read_bytes(), self.current)
        self.assertEqual(Path(self.path).read_bytes(), self.old)
        self.assertEqual(len(self.snapshot()), 3)
        self.assertEqual(ns["events"], [self.path])

    def test_old_fixed_name_is_kept_and_both_are_listed(self):
        self.put("Noire.sav.bak")
        self.put("Noire.sav.avant_restauration", b"ancienne")
        first = self.app()[1]()
        Path(self.path).write_bytes(gen5(box=9))
        second = self.app()[1]()
        self.assertNotEqual(first["kept"], second["kept"])
        self.assertEqual((self.dir / "Noire.sav.avant_restauration").read_bytes(), b"ancienne")
        self.assertEqual((self.dir / first["kept"]).read_bytes(), self.current)
        rows = {c["name"]: c["kind"] for c in C.list_copies(self.path, KEY)["copies"]}
        self.assertEqual(rows, {"Noire.sav.bak": "origine", "Noire.sav.avant_restauration": "restauration",
                                first["kept"]: "restauration", second["kept"]: "restauration"})

    def test_refusals_write_nothing(self):
        self.put("Noire.sav.bak")
        before = self.snapshot()
        for kw in ({"emulators": True}, {"running": True}):
            r = self.app(**kw)[1]()
            self.assertFalse(r["ok"])
            self.assertTrue("Quitte" in r["error"])
        ns, click = self.app()
        for bad in ({}, {"path": 3}, {"path": self.path + "x"}):
            self.assertFalse(ns["save_restore"](bad)["ok"])
        self.assertEqual(self.snapshot(), before)
        self.put("Noire.sav.bak", b"")
        self.assertFalse(click()["ok"])
        self.assertEqual(Path(self.path).read_bytes(), self.current)

    def test_save_written_meanwhile_is_kept(self):
        self.put("Noire.sav.bak")
        real = R._write_backup

        def then_game_writes(path, raw, *a):
            out = real(path, raw, *a)
            Path(path).write_bytes(b"E" * 0x80000)
            return out

        with patch.object(R, "_write_backup", then_game_writes):
            self.assertFalse(self.app()[1]()["ok"])
        self.assertEqual(Path(self.path).read_bytes(), b"E" * 0x80000)


class RubySapphireTests(unittest.TestCase):
    def test_battle_tower_data_is_not_an_emerald_key(self):
        for emerald, word in ((False, 0), (False, 0x00120034), (True, 0), (True, 0x89ABCDEF)):
            with self.subTest(emerald=emerald, word=word):
                raw = bytes(F.make_gen3_rse(emerald, word))
                sv = F.SE.open_save_bytes(raw)
                self.assertEqual((sv.family, sv.trainer()["money"]), ("RSE", 3000))
                self.assertEqual(F.SE.save_family(sv), "E" if emerald else "RS")
                F.SE.set_money(sv, 4321)
                self.assertEqual(F.SE.open_save_bytes(F.SE.save_bytes(sv, raw)).trainer()["money"], 4321)


class RubyOrEmeraldEditorTests(unittest.TestCase):
    def opened(self, raw, key=None):
        return F.SE.open_save_bytes(bytes(raw), key)

    def test_rom_of_the_other_game_opens_read_only(self):
        for emerald, wrong in ((True, "POKEMON RUBY"), (True, "POKEMON SAPP"), (False, "POKEMON EMER")):
            with self.subTest(emerald=emerald, wrong=wrong):
                self.assertEqual(self.opened(F.make_gen3_rse(emerald, 5), wrong).read_only, F.SE.ROM_MISMATCH)

    def test_matching_rom_or_no_rom_stays_editable(self):
        for emerald, keys in ((True, (None, "POKEMON EMER")), (False, (None, "POKEMON RUBY", "POKEMON SAPP"))):
            for key in keys:
                for word in (0, 5, 0x89ABCDEF):
                    with self.subTest(emerald=emerald, key=key, word=word):
                        self.assertIsNone(self.opened(F.make_gen3_rse(emerald, word), key).read_only)

    def test_impossible_money_opens_read_only(self):
        for money, expected in ((999999, None), (1000000, F.SE.GEN3_UNSURE)):
            for emerald in (True, False):
                with self.subTest(money=money, emerald=emerald):
                    self.assertEqual(self.opened(F.make_gen3_rse(emerald, 5, money)).read_only, expected)

    def test_emerald_hack_without_its_marker_is_not_written(self):
        raw = F.make_gen3_rse(False, 0x5A17B0C1, 3000 ^ 0x5A17B0C1)
        for key in (None, "POKEMON EMER"):
            with self.subTest(key=key):
                self.assertTrue(self.opened(raw, key).read_only)


class RubyOrEmeraldCopyTests(unittest.TestCase):
    def verdict(self, current, copy, key=None):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "jeu.sav")
            Path(path).write_bytes(current)
            Path(path + ".bak").write_bytes(copy)
            row = C.list_copies(path, key)["copies"][0]
            return row["refusal"], row["warnings"]

    def test_ruby_and_emerald_are_not_mixed(self):
        ruby, tower, ruby2 = (bytes(F.make_gen3_rse(False, w, m)) for w, m in ((0, 3000), (0x120034, 3000), (0, 10)))
        emerald, zero = (bytes(F.make_gen3_rse(True, w, 77)) for w in (0x89ABCDEF, 0))
        for key in (None, "POKEMON RUBY", "POKEMON SAPP"):
            for copy in (emerald, zero):
                self.assertEqual(self.verdict(ruby, copy, key)[0], C.OTHER_GAME)
            for current, copy in ((ruby, tower), (tower, ruby2), (ruby, ruby2)):
                self.assertEqual(self.verdict(current, copy, key), (None, []))
        for key in (None, "POKEMON EMER"):
            self.assertEqual(self.verdict(emerald, tower, key)[0], C.OTHER_GAME)
            self.assertEqual(self.verdict(emerald, zero, key), (None, []))

    def test_save_that_contradicts_its_rom_only_warns(self):
        emerald, ruby = bytes(F.make_gen3_rse(True, 5)), bytes(F.make_gen3_rse(False))
        self.assertEqual(self.verdict(emerald, ruby, "POKEMON RUBY"), (None, [C.MAYBE_OTHER]))


class ClockTests(unittest.TestCase):
    def test_copy_without_clock_is_flagged(self):
        clock = bytes(range(1, 49))
        plain, other = bytes(F.make_gen2("GS")), bytearray(F.make_gen2("GS"))
        other[0x7F00] ^= 1
        other = bytes(other)
        for current, copy, expected in ((plain + clock, other, [C.NO_CLOCK]), (plain + clock, other + clock, []),
                                        (plain, other, []), (plain, other + clock, []),
                                        (plain + b"\xFF" * 48, other, []), (plain + clock, other + b"\0" * 48, [C.NO_CLOCK])):
            with self.subTest(current=len(current), copy=len(copy)), tempfile.TemporaryDirectory() as d:
                path = os.path.join(d, "or.sav")
                Path(path).write_bytes(current)
                Path(path + ".bak").write_bytes(copy)
                row = C.list_copies(path)["copies"][0]
                self.assertEqual((row["refusal"], row["warnings"]), (None, expected))


class ApiTests(Base):
    def api(self, **kw):
        ns = load_app(self.path, **kw)
        nodes = [n for n in ast.parse(APP.read_bytes()).body
                 if isinstance(n, ast.FunctionDef) and n.name in ("save_copies_list", "save_copy_restore")]
        self.assertEqual(len(nodes), 2)
        ns["save_copies"] = C
        exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
        return ns

    def body(self, **kw):
        return {"path": self.path, "name": "Noire.sav.bak", "sha256": sha(self.current), "copySha256": sha(self.old), **kw}

    def test_list_and_restore(self):
        self.put("Noire.sav.bak")
        ns = self.api()
        r = ns["save_copies_list"]({"path": self.path})
        self.assertTrue(r["ok"], r)
        self.assertEqual([c["name"] for c in r["copies"]], ["Noire.sav.bak"])
        self.assertFalse(str(self.dir) in repr(r["copies"]))
        r = ns["_save_editor_mutation"](ns["save_copy_restore"], self.body())
        self.assertTrue(r["ok"], r)
        self.assertEqual((self.dir / r["backup"]).read_bytes(), self.current)
        self.assertEqual(Path(self.path).read_bytes(), self.old)
        self.assertEqual(ns["events"], [self.path])

    def test_refusals(self):
        self.put("Noire.sav.bak")
        before = self.snapshot()
        for kw in ({"running": True}, {"emulators": True}):
            ns = self.api(**kw)
            r = ns["_save_editor_mutation"](ns["save_copy_restore"], self.body())
            self.assertFalse(r["ok"])
            self.assertTrue("Quitte" in r["error"])
        ns = self.api()
        for bad in ({"path": self.path + "x"}, {"path": 3}, {"name": None}, {"name": ["a"]}, {"sha256": 1},
                    {"copySha256": None}):
            self.assertFalse(ns["save_copy_restore"](self.body(**bad))["ok"])
        for bad in ({}, {"path": 3}, {"path": self.path + "x"}):
            self.assertFalse(ns["save_copies_list"](bad)["ok"])
        ns["_TRADE_FILES"].pending = lambda p: True
        self.assertEqual(ns["_save_editor_mutation"](ns["save_copy_restore"], self.body())["error"], "coop_trade_pending")
        self.assertEqual(self.snapshot(), before)

    def test_emulator_is_checked_again_before_writing(self):
        self.put("Noire.sav.bak")
        ns = self.api()
        answers = iter((False, True))
        ns["_emulators_running"] = lambda: next(answers)
        self.assertFalse(ns["save_copy_restore"](self.body())["ok"])
        self.assertEqual(Path(self.path).read_bytes(), self.current)

    def test_routes(self):
        source = APP.read_text(encoding="utf-8")
        self.assertTrue('"/api/save-copies"' in source)
        self.assertTrue("_save_editor_mutation(save_copy_restore," in source)


if __name__ == "__main__":
    unittest.main()
