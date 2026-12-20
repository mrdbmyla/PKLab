import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from games import GAMES
from nds_reader import NDS_RAM, NDS_RAM_SIZE, NdsReader


PARTY = 0x02234954


class FakePm:
    def __init__(self, base, zone):
        self.base = base
        self.ram = bytearray(NDS_RAM_SIZE)
        party_offset = PARTY - NDS_RAM
        struct.pack_into("<H", self.ram, party_offset + 0x1AF58, zone)
        struct.pack_into("<H", self.ram, party_offset + 0x1AF5E, 788)
        struct.pack_into("<H", self.ram, party_offset + 0x1AF66, 722)

    def read_ushort(self, address):
        return struct.unpack_from("<H", self.ram, address - self.base)[0]


class Location5GTests(unittest.TestCase):
    def read_location(self, zone):
        reader = NdsReader.__new__(NdsReader)
        reader.base = 0x10000000
        reader.game = GAMES["POKEMON W"]
        reader.pm = FakePm(reader.base, zone)
        return reader.read_location(PARTY)

    def test_white_reads_the_location_relative_to_the_party(self):
        self.assertEqual(self.read_location(317), {"zone": 317, "x": 788, "y": 722})

    def test_white_rejects_zone_zero_with_otherwise_valid_coordinates(self):
        self.assertIsNone(self.read_location(0))
