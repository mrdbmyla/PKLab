import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from coop_trade_live import LiveSave, _BridgeLive
from social_relay import SocialError


class LiveSafetyTests(unittest.TestCase):
    def test_second_write_failure_restores_all_regions(self):
        memory = bytearray(b"abcd")
        failed = False
        def write(address, data):
            nonlocal failed
            if address == 2 and not failed:
                failed = True
                memory[address] = data[0]
                raise OSError("injected")
            memory[address:address + len(data)] = data
        live = LiveSave(memory, [(0, 4, 0)], lambda a, n: bytes(memory[a:a+n]), write, 4)
        with self.assertRaises((OSError, SocialError)):
            live.apply([(0, b"ab", b"AB"), (2, b"cd", b"CD")])
        self.assertEqual(memory, b"abcd")

    def test_bridge_second_swap_failure_restores_first(self):
        memory = bytearray(b"abcd")
        failed = False
        def call(request):
            nonlocal failed
            parts = request.split(":")
            address = int(parts[1], 16)
            if parts[0] == "peek":
                return memory[address:address + int(parts[2], 16)].hex()
            before, after = bytes.fromhex(parts[2]), bytes.fromhex(parts[3])
            if address == 2 and not failed:
                failed = True
                return None
            if memory[address:address + len(before)] != before:
                return None
            memory[address:address + len(after)] = after
            return ""
        live = _BridgeLive(memory, [(0, 4, 0)], call, 3)
        with self.assertRaises(SocialError):
            live.apply([(0, b"ab", b"AB"), (2, b"cd", b"CD")])
        self.assertEqual(memory, b"abcd")

    def test_out_of_region_rejected_before_write(self):
        memory = bytearray(b"abcd")
        live = LiveSave(memory, [(0, 2, 0)], lambda a, n: bytes(memory[a:a+n]),
                        lambda a, d: memory.__setitem__(slice(a, a+len(d)), d), 4)
        with self.assertRaises(SocialError):
            live.apply([(2, b"cd", b"CD")])
        self.assertEqual(memory, b"abcd")


if __name__ == "__main__":
    unittest.main()
