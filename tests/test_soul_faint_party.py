from pathlib import Path
import struct
import sys
from types import SimpleNamespace
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import save_editor as SE
from nds_reader import NdsReader

PARTY = 0x2234000


def mon(pid, species):
    head = struct.pack("<IHH", pid, 0, 0)
    blk = {c: bytearray(32) for c in "ABCD"}
    struct.pack_into("<H", blk["A"], 0, species)
    extra = bytearray(84)
    struct.pack_into("<HH", extra, 6, 10, 10)
    return SE.pk45_pack(head, blk, extra)


def reader(mons):
    memory = bytearray(0x400000)
    struct.pack_into("<I", memory, PARTY - 4 - 0x2000000, len(mons))
    for i, raw in enumerate(mons):
        at = PARTY - 0x2000000 + 220 * i
        memory[at:at + 220] = raw
    r = NdsReader.__new__(NdsReader)
    r.game = {"slot_size": 220}
    r.host = lambda address: address - 0x2000000
    r.u32 = lambda address: struct.unpack_from("<I", memory, address - 0x2000000)[0]
    r.pm = SimpleNamespace(read_bytes=lambda a, n: bytes(memory[a:a + n]),
                           write_bytes=lambda a, data, n: memory.__setitem__(slice(a, a + n), data))
    hp = lambda i: struct.unpack_from("<H", SE.pk45_unpack(bytes(memory[PARTY - 0x2000000 + 220 * i:][:220]))[2], 6)[0]
    return r, hp


class FaintPartyTests(unittest.TestCase):
    def test_knocks_out_the_linked_pokemon(self):
        r, hp = reader([mon(1, 25), mon(2, 4)])
        self.assertEqual(r.faint_party(PARTY, {"p1"}), {"p1"})
        self.assertEqual((hp(0), hp(1)), (0, 10))
        self.assertEqual(r.faint_party(PARTY, {"p1"}), set())

    def test_ambiguous_identity_is_left_alone(self):
        r, hp = reader([mon(7, 25), mon(7, 4)])
        self.assertEqual(r.faint_party(PARTY, {"p7"}), set())
        self.assertEqual((hp(0), hp(1)), (10, 10))


if __name__ == "__main__":
    unittest.main()
