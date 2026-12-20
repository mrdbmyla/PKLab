import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import social_relay


class Trickle:
    def __init__(self, data, clock, step):
        self.data, self.clock, self.step = data, clock, step

    def read1(self, size):
        self.clock[0] += self.step
        chunk, self.data = self.data[:1], self.data[1:]
        return chunk


class RelayBodyTests(unittest.TestCase):
    def read(self, data, length, step):
        clock = [0.0]
        stream = Trickle(data, clock, step)
        return social_relay.read_body(stream, length, 10.0, clock=lambda: clock[0])

    def test_complete_body_is_returned(self):
        self.assertEqual(self.read(b'{"a": 1}', 8, 0.1), b'{"a": 1}')

    def test_slow_body_is_cut_at_the_deadline(self):
        with self.assertRaises(TimeoutError):
            self.read(b"x" * 33000, 33000, 7.0)

    def test_short_body_is_invalid(self):
        with self.assertRaises(ValueError):
            self.read(b"{}", 8, 0.1)


if __name__ == "__main__":
    unittest.main()
