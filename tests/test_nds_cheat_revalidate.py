import ast
import unittest
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


def load(ns):
    tree = ast.parse(APP.read_bytes())
    names = ("give_cheat_item_nds", "_nds_party_valid")
    nodes = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in names]
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
    return ns


class FakePm:
    def __init__(self):
        self.writes = []

    def read_uint(self, addr):
        return 0

    def write_uint(self, addr, value):
        self.writes.append(addr)

    def write_bytes(self, addr, data, size):
        self.writes.append(addr)


class FakeReader:
    gen = 5

    def __init__(self, valid):
        self.valid = valid

    def _party_at(self, party, empty=False):
        return self.valid == ("empty" if empty else True)

    def _save_data_plausible(self, party, empty=False):
        return True

    def save_addr(self, party, field):
        return party + 0x100

    def host(self, addr):
        return addr


class NdsCheatRevalidateTests(unittest.TestCase):
    def run_cheat(self, valid, cheat):
        pm = FakePm()
        state = type("S", (), {})()
        state.nds, state.nds_party_addr, state.mem = FakeReader(valid), 0x02200000, type("M", (), {"pm": pm})()
        ns = load({"STATE": state, "MAX_MONEY": 999999, "_log_ignored": lambda: None})
        return ns["give_cheat_item_nds"](cheat), pm.writes

    def test_stale_party_blocks_every_write(self):
        for cheat in ({"money": True}, {"repel": True}):
            with self.subTest(cheat=cheat):
                (ok, _), writes = self.run_cheat(False, cheat)
                self.assertFalse(ok)
                self.assertEqual(writes, [])

    def test_valid_party_still_writes(self):
        (ok, _), writes = self.run_cheat(True, {"money": True})
        self.assertTrue(ok)
        self.assertEqual(len(writes), 1)

    def test_empty_party_save_still_accepts_money(self):
        (ok, _), writes = self.run_cheat("empty", {"money": True})
        self.assertTrue(ok)
        self.assertEqual(len(writes), 1)

    def test_heal_revalidates_nds_party(self):
        text = APP.read_text(encoding="utf-8")
        heal = text.split("def heal_party():", 1)[1].split("\ndef ", 1)[0]
        self.assertLess(heal.index("_nds_party_valid("), heal.index("STATE.nds.heal_party("))


if __name__ == "__main__":
    unittest.main()
