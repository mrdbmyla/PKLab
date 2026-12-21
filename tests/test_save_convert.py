import ast
import hashlib
import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import save_fixtures as F
import save_repair as R
import save_convert as V
from test_save_repair_api import APP, load_app


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def dsv(raw, pad=None, version=0):
    return raw + V.DSV_TEXT + struct.pack("<6I", len(raw), len(raw) if pad is None else pad, 6, 3, 0, version) + V.DSV_COOKIE


def sps(raw, signed=False, broken=False):
    header = b"POKEMON EMERBPEE" + bytes((0, 0, 0x9A, 0x30, 1)) + b"\0" * 7
    fields = b"".join(struct.pack("<I", len(f)) + f for f in (b"POKEMON EMER", b"12/21/2026", b""))
    total = V._shark_sum(header, raw, signed) ^ broken
    return V.SPS_MAGIC + fields + struct.pack("<I", len(raw) + 0x1C) + header + raw + struct.pack("<I", total)


def gsv(raw, kind=6):
    head = bytearray(0x430)
    head[:8] = V.GSV_MAGIC
    head[0xC:0x18] = b"POKEMON EMER"
    struct.pack_into("<I", head, 0x1C, kind)
    head[0x42C:0x430] = V.GSV_FOOTER
    return bytes(head) + raw


def duc2(raw):
    head = bytearray(0xA4)
    head[4:12] = b"POKEMON\0"
    head[0xA3] = 0xC0
    return bytes(head) + raw


GEN2C, GEN2G = bytes(F.make_gen2("C")), bytes(F.make_gen2("GS"))
GEN3, GEN4, GEN5 = bytes(F.make_gen3()), bytes(F.make_gen4()), bytes(F.make_gen5("BW"))
GEN5B, GEN6, GEN7, GEN7U = (bytes(F.make_gen5("B2W2")), bytes(F.make_gen6()), bytes(F.make_gen7("SM")),
                            bytes(F.make_gen7("USUM")))
ALL = {"2C": GEN2C, "2G": GEN2G, "3": GEN3, "4": GEN4, "5": GEN5, "5B": GEN5B, "6": GEN6, "7": GEN7, "7U": GEN7U}
CLOCK = struct.pack("<10I", 1, 2, 3, 4, 0, 1, 2, 3, 4, 0) + struct.pack("<Q", 1_766_000_000)


class AnalyseTests(unittest.TestCase):
    def check(self, raw, status, message=None, out=None, key=None):
        r = V.analyse(raw, key)
        self.assertEqual(r["status"], status, r["message"])
        if message:
            self.assertEqual(r["message"], message)
        if status == "convertible":
            self.assertEqual(r["out"], out)
        else:
            self.assertIsNone(r["out"])
        return r

    def test_normal_sizes_are_never_errors(self):
        for name, raw in ALL.items():
            with self.subTest(name):
                self.check(raw, "normal", V.NORMAL)
        for tail in (CLOCK, CLOCK[:44], b"\0" * 16, b"\xFF" * 48):
            self.check(GEN2C + tail, "normal", V.NORMAL)
        self.check(GEN3 + CLOCK[:16], "normal", V.NORMAL)
        for n in (0x8000, 0x20000, 0x80000, 0x65600):
            self.check(b"\xFF" * n, "normal", V.NORMAL)
            self.check(b"\0" * n, "normal", V.NORMAL)

    def test_known_containers_give_back_the_exact_save(self):
        cases = [(dsv(GEN4), GEN4, "dsv"), (dsv(GEN5), GEN5, "dsv"), (dsv(GEN5B), GEN5B, "dsv"), (duc2(GEN5), GEN5, "duc"),
                 (V.DUC_MAGIC + b"\0" * 484 + GEN4, GEN4, "duc"), (sps(GEN3), GEN3, "sps"),
                 (sps(GEN3, signed=True), GEN3, "sps"), (gsv(GEN3), GEN3, "gsv")]
        for raw, out, kind in cases:
            with self.subTest(kind=kind, size=len(raw)):
                self.check(raw, "convertible", V.FORMATS[kind], out)

    def test_broken_containers_are_refused(self):
        for raw in (dsv(GEN5, pad=0x40000), dsv(GEN5, version=1), V.DSV_COOKIE, GEN5 + V.DSV_COOKIE, sps(GEN3, broken=True),
                    sps(GEN3)[:-5], V.SPS_MAGIC, V.SPS_MAGIC + b"\xFF" * 64, gsv(GEN3, kind=9), gsv(GEN3)[:-1], V.GSV_MAGIC):
            with self.subTest(size=len(raw)):
                self.check(raw, "inconnu", V.BAD_WRAP)
        self.check(V.NOCASH_MAGIC + b"\x1a" + b"x" * 5000, "inconnu", V.NOCASH)
        self.check(dsv(b"x" * 0x80000), "inconnu", V.UNKNOWN)
        self.check(duc2(os.urandom(0x80000)), "inconnu", V.UNKNOWN)

    def test_unknown_data_after_a_container_is_never_dropped(self):
        for wrap, kind in ((sps, "sps"), (gsv, "gsv")):
            with self.subTest(kind=kind):
                self.check(wrap(GEN3) + b"\0" * 40 + b"data", "inconnu", V.EXTRA)
                self.check(wrap(GEN3) + b"x", "inconnu", V.EXTRA)
                for pad in (b"\0", b"\xFF"):
                    self.check(wrap(GEN3) + pad * 40, "convertible", V.FORMATS[kind], GEN3)

    def test_empty_padding_is_removed(self):
        for name, raw in ALL.items():
            for pad in (b"\xFF", b"\0"):
                with self.subTest(name=name, pad=pad):
                    self.check(raw + pad * 0x1234, "convertible", V.TOO_LONG, raw)
        self.check(GEN2C + CLOCK + b"\0" * 5000, "convertible", V.TOO_LONG, GEN2C + CLOCK)
        self.check(GEN2C + CLOCK[:44] + b"\xFF" * 5000, "convertible", V.TOO_LONG, GEN2C + CLOCK[:44])
        self.check(GEN3 + CLOCK[:16] + b"\xFF" * 5000, "convertible", V.TOO_LONG, GEN3 + CLOCK[:16])

    def test_unknown_tail_is_never_removed(self):
        for raw in ALL.values():
            self.check(raw + b"\xFF" * 300 + b"data" + b"\xFF" * 300, "inconnu", V.EXTRA)

    def test_short_files_are_completed_only_when_whole(self):
        cases = [(GEN2C, 0x7E30), (GEN2G, 0x7E6F), (GEN3, 0x1C000), (GEN3, 0x1F800), (GEN5, 0x40000), (GEN5B, 0x60000),
                 (GEN4, 0x60000)]
        for raw, n in cases:
            with self.subTest(size=len(raw), n=n):
                r = self.check(raw[:n], "convertible", V.TOO_SHORT, raw[:n] + b"\xFF" * (len(raw) - n))
                self.assertIn(R.diagnose_bytes(r["out"])["state"], V.GOOD)

    def test_missing_data_is_named(self):
        r = self.check(GEN2C[:0x6000], "perdu", V.LOST)
        self.assertEqual(r["missing"], ["Boîtes du PC coupées : 8, 9, 10, 11, 12, 13, 14."])
        r = self.check(GEN2G[:0x7E6E], "perdu", V.LOST)
        self.assertEqual(r["missing"], ["Copie de secours interne coupée."])
        r = self.check(GEN3[:0x9000], "perdu", V.LOST)
        self.assertTrue(any("sections absentes" in m for m in r["missing"]), r["missing"])
        r = self.check(GEN4[:0x18000], "perdu", V.LOST)
        self.assertTrue(r["missing"])

    def test_cut_newer_slot_is_announced(self):
        r = self.check(GEN3[:0xE000], "convertible", V.TOO_SHORT, GEN3[:0xE000] + b"\xFF" * 0x12000)
        self.assertEqual(r["notes"], [V.NOTE_NEWER, V.NOTE_EXTRAS])
        r = V.analyse(GEN3[:0x1A000])
        self.assertEqual((r["status"], r["notes"][0]), ("convertible", V.NOTE_OLDER))

    def test_ds_save_cut_at_a_gba_size_is_not_called_normal(self):
        self.check(GEN5[:0x20000], "normal", V.NORMAL_UNKNOWN)
        for raw, n, key, size in ((GEN5, 0x20000, "POKEMON B", 512), (GEN6, 0x20000, "POKEMON X", 405),
                                  (GEN3, 0x8000, "POKEMON EMER", 128)):
            r = self.check(b"\x01" + raw[1:n], "perdu", V.LOST, key=key)
            if raw is not GEN3:
                self.assertEqual(r["missing"], [f"Taille du fichier : 128 Ko, au lieu de {size} Ko."])
        self.check(GEN5[:0x8000], "normal", V.NORMAL_UNKNOWN)
        r = self.check(GEN4[:0x20000], "convertible", V.TOO_SHORT, GEN4[:0x20000] + b"\xFF" * 0x60000)
        self.assertEqual(r["notes"], [V.NOTE_NEWER, V.NOTE_EXTRAS])

    def test_3ds_saves_are_never_completed(self):
        for raw in (GEN6, GEN7, GEN7U):
            self.check(raw[:-0x100], "inconnu")

    def test_garbage_and_empty(self):
        self.check(b"", "inconnu", V.EMPTY)
        for n in (1, 100, 0x7FFF, 0x12345, 0x90000):
            self.check(b"\x5A" * n, "inconnu", V.UNKNOWN)
            self.check(b"\xFF" * n, "inconnu", V.UNKNOWN)

    def test_other_game_than_the_rom_is_refused(self):
        self.check(dsv(GEN5), "inconnu", R.ROM_MISMATCH, key="POKEMON W2")
        self.check(GEN5 + b"\0" * 99, "inconnu", R.ROM_MISMATCH, key="POKEMON W2")
        self.check(dsv(GEN5), "convertible", None, GEN5, key="POKEMON B")

    def test_healthy_save_of_another_console_beside_a_rom(self):
        self.check(GEN2C, "inconnu", R.ROM_MISMATCH, key="POKEMON B")
        self.check(GEN3, "inconnu", R.ROM_MISMATCH, key="POKEMON B")
        self.check(GEN5, "normal", V.NORMAL, key="POKEMON W2")
        for raw, key in ((GEN2C, "CRYSTAL"), (GEN3, "POKEMON EMER"), (GEN4, "POKEMON PL"), (GEN5, "POKEMON B"),
                         (GEN6, "POKEMON X"), (GEN7, "POKEMON S"), (GEN7U, "POKEMON US")):
            self.check(raw, "normal", V.NORMAL, key=key)

    def test_damaged_save_in_a_container_keeps_its_bytes(self):
        raw = bytearray(GEN5)
        raw[0x3420] ^= 0xFF
        r = self.check(dsv(bytes(raw)), "convertible", None, bytes(raw))
        self.assertEqual(r["notes"], [V.NOTE_DAMAGED])


class ConvertFileTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        self.path = str(self.dir / "Noire.dsv")
        self.raw = dsv(GEN5)
        Path(self.path).write_bytes(self.raw)

    def names(self):
        return sorted(os.listdir(self.dir))

    def test_new_file_beside_and_original_untouched(self):
        (self.dir / "Noire.sav").write_bytes(b"partie du jeu")
        a = V.convert_file(self.path, sha(self.raw), now=1_700_000_000)
        b = V.convert_file(self.path, sha(self.raw), now=1_700_000_000)
        self.assertNotEqual(a["path"], b["path"])
        for r in (a, b):
            self.assertRegex(os.path.basename(r["path"]), r"^Noire\.converti-\d{8}-\d{6}(-2)?\.sav$")
            self.assertEqual(Path(r["path"]).read_bytes(), GEN5)
        self.assertEqual(Path(self.path).read_bytes(), self.raw)
        self.assertEqual((self.dir / "Noire.sav").read_bytes(), b"partie du jeu")
        self.assertEqual(len(self.names()), 4)

    def test_check_writes_nothing(self):
        r = V.check_file(self.path)
        self.assertEqual((r["status"], r["size"], r["newSize"], r["sha256"]),
                         ("convertible", len(self.raw), 0x80000, sha(self.raw)))
        self.assertFalse("out" in r)
        self.assertEqual(self.names(), ["Noire.dsv"])

    def test_refusals_create_nothing(self):
        with self.assertRaises(ValueError):
            V.convert_file(self.path, "0" * 64)
        Path(self.path).write_bytes(GEN5)
        with self.assertRaises(ValueError):
            V.convert_file(self.path, sha(GEN5))
        Path(self.path).write_bytes(b"\0" * (V.MAX_SIZE + 1))
        with self.assertRaises(ValueError):
            V.check_file(self.path)
        self.assertEqual(self.names(), ["Noire.dsv"])

    def test_failures_leave_no_partial_file(self):
        with patch.object(os, "fsync", side_effect=OSError("disque plein")), self.assertRaises(OSError):
            V.convert_file(self.path, sha(self.raw))
        self.assertEqual(self.names(), ["Noire.dsv"])
        real = R.create_dated

        def then_original_changes(*a):
            out = real(*a)
            Path(self.path).write_bytes(b"autre")
            return out

        with patch.object(R, "create_dated", then_original_changes), self.assertRaises(ValueError):
            V.convert_file(self.path, sha(self.raw))
        self.assertEqual(self.names(), ["Noire.dsv"])


class ApiTests(ConvertFileTests):
    def api(self):
        ns = load_app(self.path)
        nodes = [n for n in ast.parse(APP.read_bytes()).body
                 if isinstance(n, ast.FunctionDef) and n.name in ("save_size_check", "save_size_convert")]
        self.assertEqual(len(nodes), 2)
        ns.update(save_convert=V, SAVE_PICKED=[])
        exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
        return ns

    def test_check_then_convert_adds_the_copy_to_the_list(self):
        ns = self.api()
        r = ns["save_size_check"]({"path": self.path})
        self.assertTrue(r["ok"], r)
        r = ns["save_size_convert"]({"path": self.path, "sha256": r["sha256"]})
        self.assertTrue(r["ok"], r)
        self.assertEqual(ns["SAVE_PICKED"], [r["path"]])
        self.assertEqual((r["name"], r["folder"]), (os.path.basename(r["path"]), str(self.dir)))
        self.assertEqual(ns["events"], [])

    def test_refused_requests(self):
        ns = self.api()
        for body in ({}, {"path": 3}, {"path": self.path + "x"}):
            self.assertFalse(ns["save_size_check"](body)["ok"])
            self.assertFalse(ns["save_size_convert"]({"sha256": sha(self.raw), **body})["ok"])
        for bad in (None, 3, "0" * 64):
            self.assertFalse(ns["save_size_convert"]({"path": self.path, "sha256": bad})["ok"])
        self.assertEqual(ns["SAVE_PICKED"], [])
        self.assertEqual(self.names(), ["Noire.dsv"])

    def test_routes_and_file_filter(self):
        source = APP.read_text(encoding="utf-8")
        for text in ('"/api/save-size"', '"/api/save-convert"', "*.sav;*.dsv;*.duc;*.srm;*.sps;*.gsv"):
            self.assertTrue(text in source, text)


if __name__ == "__main__":
    unittest.main()
