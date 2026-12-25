import os
import random
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))

import randomizer
import randomizer_ctr
import randomizer_gen2
import randomizer_items as items


class RandomizerItems(unittest.TestCase):
    def test_field_items_never_keep_their_item(self):
        old = [17] * 6 + [18] * 3 + [25, 26, 27, 28, 328, 329, 420]
        for seed in range(200):
            for mode in ("shuffle", "random"):
                new = randomizer._new_field_items(random.Random(seed), mode, old)
                self.assertEqual(new[-1], 420)
                self.assertFalse([a for a, b in zip(old[:-1], new) if a == b], (seed, mode))
                if mode == "shuffle":
                    self.assertEqual(sorted(new), sorted(old))

    def test_mix_keeps_the_fewest_when_one_item_dominates(self):
        old = [1, 1, 1, 1, 2, 3]
        for seed in range(100):
            self.assertEqual(sum(a == b for a, b in zip(old, items.mix(random.Random(seed), old))), 2)

    def test_shops_change_without_duplicates(self):
        old = [[4, 10, 11, 12], [4, 10, 13], [11, 14]]
        for seed in range(200):
            lists = [list(x) for x in old]
            items.renew_shops(random.Random(seed), old, lists, lambda it: it != 4, [10, 11, 12, 13, 14, 15])
            for a, b in zip(old, lists):
                self.assertEqual([x == y for x, y in zip(a, b)], [x == 4 for x in a])
                self.assertEqual(len(set(b)), len(b))

    def test_ctr_padding_stays_out_of_the_mix(self):
        self.assertEqual(randomizer_ctr._used_rows([17, 18, 19] + [17] * 40), [17, 18, 19])
        self.assertEqual(randomizer_ctr._used_rows([18, 17, 17]), [18, 17, 17])

    def test_gen2_gift_scripts(self):
        rom = bytearray(0x200)
        rom[0x20:0x26] = bytes([0x9E, 104, 1, 8, 0, 0x50])
        rom[0x40:0x46] = bytes([0x9E, 173, 1, 8, 0, 0x50])
        rom[0x60:0x65] = bytes([0x21, 173, 8, 0, 0x50])
        rom[0x80:0x86] = bytes([0x9E, 104, 1, 8, 0, 0x90])
        self.assertEqual(randomizer_gen2._given_items(rom, 0x9E), [0x21])


if __name__ == "__main__":
    unittest.main()
