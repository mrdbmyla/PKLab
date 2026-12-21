from pathlib import Path
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import save_editor
import tracker
from nds_reader import NdsReader


PARTY = 0x02210000


def boxed(pid, species):
    blocks = {k: bytearray(32) for k in "ABCD"}
    struct.pack_into("<H", blocks["A"], 0, species)
    return save_editor.pk45_pack(struct.pack("<IHH", pid, 0, 0), blocks, b"")


class Memory:
    def __init__(self, key="B2"):
        self.pm = self
        self.reader = NdsReader(self, 0, "POKEMON " + key)
        self.reader._party_at = lambda addr: addr == PARTY
        self.reader._save_data_plausible = lambda addr: True
        self.data = bytearray(0x400000)
        self.calls = []
        self.fail = False

    def read_bytes(self, addr, size):
        self.calls.append((addr, size))
        if self.fail:
            raise OSError("disconnected")
        return bytes(self.data[addr:addr + size])

    def put(self, offset, raw):
        pos = PARTY - 0x02000000 + offset
        self.data[pos:pos + len(raw)] = raw


class BoxReaderTests(unittest.TestCase):
    def test_first_next_and_last_slot_in_one_read(self):
        for key, base, stride, count in [
                *((k, -0x18A08, 4096, 24) for k in ("B2", "W2", "B", "W")),
                ("D", 0xC06C, 4080, 18), ("P", 0xC06C, 4080, 18), ("PL", 0xCE90, 4080, 18),
                ("HG", 0xF668, 4096, 18), ("SS", 0xF668, 4096, 18)]:
            with self.subTest(key=key):
                mem = Memory(key)
                mem.put(base, boxed(1, 25))
                mem.put(base + stride, boxed(2, 4))
                mem.put(base + (count - 1) * stride + 29 * 136, boxed(3, 7))
                self.assertEqual(mem.reader.boxed_matches(PARTY, {1: 25, 2: 4, 3: 7}), {1, 2, 3})
                self.assertEqual(len(mem.calls), 1)

    def test_checksum_species_and_unrelated_pid(self):
        mem = Memory()
        raw = bytearray(boxed(42, 25))
        raw[18] ^= 1
        mem.put(-0x18A08, raw)
        mem.put(-0x18A08 + 136, boxed(43, 7))
        mem.put(-0x18A08 + 272, boxed(44, 25))
        self.assertIsNone(mem.reader.boxed_matches(PARTY, {42: 25}))
        self.assertEqual(mem.reader.boxed_matches(PARTY, {43: 25}), set())

    def test_unavailable_short_or_implausible(self):
        mem = Memory()
        mem.fail = True
        self.assertIsNone(mem.reader.boxed_matches(PARTY, {42: 25}))
        mem.fail = False
        mem.data = bytearray(1)
        self.assertIsNone(mem.reader.boxed_matches(PARTY, {42: 25}))
        mem.reader._save_data_plausible = lambda addr: False
        self.assertIsNone(mem.reader.boxed_matches(PARTY, {42: 25}))
        self.assertEqual(len(mem.calls), 2)


def mon(pid, species):
    return {"pid": pid, "species": species, "hpCur": 10, "hpMax": 10, "level": 5}


class SoulBoxTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.t = tracker.Tracker(tmp.name, str)
        self.mem = Memory()
        self.party = [mon(i, 1) for i in range(1, 7)]
        self.foes = [mon(42, 25), mon(43, 7)]
        self.tick(100, boxes=False)
        self.t.soul_status("rom", "S", active=True)

    def tick(self, now, foes=(), boxes=True):
        opts = {"box_source": (self.mem.reader, PARTY)} if boxes else {}
        with patch.object(tracker.time, "time", return_value=now):
            self.t.update("rom", list(enumerate(foes)), [{"mon": m} for m in self.party],
                          "wild" if foes else None, "Route", soul_zone=1, soul_field=not foes, **opts)

    def entry(self):
        return self.t.data["soul_runs"]["S"]["z1"]

    def test_double_second_enters_party(self):
        self.party.pop()
        self.tick(101, self.foes, boxes=False)
        self.party.append(self.foes[1])
        self.tick(102, boxes=False)
        self.assertEqual(self.entry()["st"], "alive")
        self.assertEqual((self.entry()["sp"], self.entry()["id"]), (7, "p43"))

    def test_box_before_expiry_then_withdrawal_is_not_a_gift(self):
        self.tick(101)
        self.assertFalse(self.mem.calls)
        self.tick(102, self.foes)
        self.tick(102.05, self.foes)
        self.assertEqual(len(self.mem.calls), 1)
        self.tick(107)
        self.mem.put(-0x18A08 + 4096, boxed(43, 7))
        self.tick(114)
        self.assertEqual((self.entry()["st"], self.entry()["sp"], self.entry()["id"]), ("alive", 7, "p43"))
        self.assertIn("p43", self.t.data["seen"])
        self.party[-1] = self.foes[1]
        self.tick(115)
        self.assertEqual(self.t.data["captures"], 1)
        self.assertEqual([e["k"] for e in self.t.data["events"] if e["k"] in ("gift", "capture")], ["capture"])
        self.assertEqual(len(self.mem.calls), 3)

    def test_existing_pid_cannot_count_as_capture(self):
        self.mem.put(-0x18A08, boxed(42, 25))
        self.tick(101, self.foes)
        self.tick(106)
        self.tick(113)
        self.assertEqual(self.entry()["st"], "miss")
        self.assertEqual(self.t.data["captures"], 0)

    def test_second_target_appears_between_scans(self):
        self.tick(101, self.foes[:1])
        self.tick(101.1, self.foes)
        self.mem.put(-0x18A08, boxed(43, 7))
        self.tick(102)
        self.assertEqual(self.entry()["st"], "alive")
        self.assertEqual(self.entry()["id"], "p43")

    def test_reader_change_invalidates_reference(self):
        self.tick(101, self.foes)
        previous = self.mem
        self.mem = Memory()
        self.mem.put(-0x18A08, boxed(42, 25))
        self.tick(106)
        self.tick(113)
        self.assertEqual(len(previous.calls), 1)
        self.assertEqual(self.entry()["st"], "miss")
        self.assertEqual(self.t.data["captures"], 0)

    def test_no_scan_without_wild_pid(self):
        self.tick(101, [mon(None, 25)])
        self.tick(106)
        self.assertFalse(self.mem.calls)

    def test_session_closed_during_read_discards_result(self):
        self.tick(101, self.foes)

        def close_session(address, targets):
            self.assertFalse(self.t.lock.locked())
            self.t.soul_status("rom", "S", active=False)
            return {42}

        self.mem.reader.boxed_matches = close_session
        self.tick(102)
        self.assertIsNone(self.t.soul_session)
        self.assertEqual(self.t.data["captures"], 0)

    def test_failed_reference_cannot_count_as_empty(self):
        self.mem.fail = True
        self.tick(101, self.foes)
        self.mem.fail = False
        self.mem.put(-0x18A08, boxed(42, 25))
        self.tick(106)
        self.tick(113)
        self.assertEqual(self.entry()["st"], "miss")
        self.assertEqual(self.t.data["captures"], 0)

    def test_failed_followup_keeps_party_detection(self):
        self.party.pop()
        self.tick(101, self.foes)
        self.mem.fail = True
        self.tick(103)
        self.party.append(self.foes[0])
        self.tick(104)
        self.assertEqual(self.entry()["id"], "p42")
        self.assertEqual(self.t.data["captures"], 1)
