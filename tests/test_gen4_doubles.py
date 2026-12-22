import os
import struct
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, "app"), os.path.join(ROOT, "tests")]

import nature_ds
import nds_rebuild as N
import randomizer as R
import randomizer_gen4 as R4
from level_cap_ds import _bl, _bl_target
from test_level_cap_ds import make_rom, put
from test_nature_ds import arm9

LOAD = 0x02000000
TAIL, TWO, COUNT, FREE = 0x1900, 0x1980, 0x1A80, 0x1AC0
SITE = TAIL + 14
KEYS = ("POKEMON D", "POKEMON P", "POKEMON PL", "POKEMON HG", "POKEMON SS")


def code_for():
    code = arm9(False)
    put(code, TAIL, bytes.fromhex("0098016809980143009801600498"), _bl(LOAD + SITE, LOAD + FREE), bytes.fromhex("12b0f8bd"))
    put(code, TWO, bytes.fromhex("08b5"), _bl(LOAD + TWO + 2, LOAD + COUNT), bytes.fromhex("022801db012008bd002008bd"))
    return code


def rom_for(key):
    return make_rom(key, bytes(0x100), code_for(), unit=0)


class Rom:
    def __init__(self, rom, key):
        self.rom, self.key, self.p = rom, key, {"trdata": "trdata"}


def trainer(mons, kind=0):
    return struct.pack("<4B4H2I", 0, 5, 0, mons, 0, 0, 0, 0, 7, kind)


def run_hook(code, start, kind, partner, players, enemies):
    reg, stack, mem, calls = [0x500] + [0] * 7, [0x1000], {}, []
    mem.update({0x1000: kind, 0x1004: 0x2000, 0x1008: 0x3000, 0x1020: partner})
    alive = {0x2000: players, 0x3000: enemies}
    pc, equal = start, False
    for _ in range(100):
        op = struct.unpack_from("<H", code, pc)[0]
        pc += 2
        if op == 0xB510:
            stack[:0] = [reg[4], 0]
        elif op == 0xBD10:
            return mem[0x1000], calls, len(stack)
        elif op >> 11 == 0x13:
            reg[op >> 8 & 7] = stack[op & 0xFF]
        elif op >> 11 == 0x1E:
            target = _bl_target(code[pc - 2:pc + 2], LOAD + pc - 2) - LOAD
            calls.append((target, reg[0]))
            reg[0] = int(alive[reg[0]] >= 2) if target == TWO else 0xBAD
            pc += 2
        elif op >> 11 == 0x0D:
            reg[op & 7] = mem[reg[op >> 3 & 7] + 4 * (op >> 6 & 31)]
        elif op >> 11 == 0x0C:
            mem[reg[op >> 3 & 7] + 4 * (op >> 6 & 31)] = reg[op & 7]
        elif op >> 11 == 5:
            equal = reg[op >> 8 & 7] == op & 0xFF
        elif op >> 11 == 4:
            reg[op >> 8 & 7] = op & 0xFF
        elif op >> 8 in (0xD0, 0xD1):
            if equal == (op >> 8 == 0xD0):
                pc += 2 + 2 * (op & 0xFF)
        else:
            raise AssertionError(hex(op))
    raise AssertionError("boucle")


class Gen4DoublesTests(unittest.TestCase):
    def apply(self, rom, key, trainers=(), on=True):
        table = bytearray()
        spans = []
        for data in trainers:
            spans.append((len(rom) + len(table), len(rom) + len(table) + len(data)))
            table += data
        full = bytearray(rom) + table
        real = R.narc_spans
        R.narc_spans = lambda _, path: spans
        log = []
        try:
            R4.make_doubles(Rom(full, key), {"doubleBattles": on}, log)
        finally:
            R.narc_spans = real
        self.assertEqual(bytes(full[len(rom):]), bytes(table))
        return full[:len(rom)], log

    def test_trainer_data_stays_single_and_the_real_count_is_logged(self):
        team = [trainer(3), trainer(1), trainer(2), trainer(6), trainer(4, 2), b"\0" * 4]
        for key in KEYS:
            _, log = self.apply(rom_for(key), key, team)
            self.assertEqual(len(log), 1)
            self.assertTrue(log[0].startswith("Combats doubles : 2 dresseurs"), log[0])

    def test_double_only_when_both_sides_have_two_healthy_pokemon(self):
        for key in KEYS:
            rom, _ = self.apply(rom_for(key), key)
            code = N.arm9_read(rom)[0]
            start = _bl_target(code[SITE:SITE + 4], LOAD + SITE) - LOAD
            for players in (0, 1, 2, 6):
                for enemies in (0, 1, 2, 6):
                    kind, calls, depth = run_hook(code, start, 1, 0, players, enemies)
                    self.assertEqual(kind, 3 if players > 1 and enemies > 1 else 1)
                    self.assertEqual((calls[0], depth), ((FREE, 0x500), 3))
            for kind in (0, 2, 3, 0x13, 0x4B, 0x81):
                self.assertEqual(run_hook(code, start, kind, 0, 6, 6)[0], kind)
            self.assertEqual(run_hook(code, start, 1, 9, 6, 6)[0], 1)

    def test_only_the_hook_and_its_call_change_and_twice_is_the_same(self):
        for key in KEYS:
            rom = rom_for(key)
            before = N.arm9_read(rom)[0]
            once, _ = self.apply(rom, key)
            after = N.arm9_read(once)[0]
            start = _bl_target(after[SITE:SITE + 4], LOAD + SITE) - LOAD
            changed = {i for i in range(len(before)) if before[i] != after[i]}
            self.assertLessEqual(changed, set(range(SITE, SITE + 4)) | set(range(start, start + len(R4.DOUBLES_CODE) + 8)))
            twice, log = self.apply(once, key)
            self.assertEqual(twice, once)
            self.assertTrue(log[0].startswith("Combats doubles : 0 dresseurs"))

    def test_lives_with_the_nature_hook_in_both_orders(self):
        for key in KEYS:
            for first in (True, False):
                rom, log = rom_for(key), []
                if first:
                    self.assertTrue(nature_ds.patch(rom, key, log))
                rom, _ = self.apply(rom, key)
                self.assertTrue(nature_ds.patch(rom, key, log))
                code = N.arm9_read(rom)[0]
                start = _bl_target(code[SITE:SITE + 4], LOAD + SITE) - LOAD
                self.assertEqual(run_hook(code, start, 1, 0, 2, 2)[0], 3)
                again, log = self.apply(rom, key)
                self.assertEqual(again, rom)
                self.assertNotIn("NON", log[0])
                self.assertTrue(nature_ds.patch(rom, key, []))

    def test_unknown_code_changes_nothing_and_says_so(self):
        def broken(at, value=None):
            rom = rom_for("POKEMON PL")
            code, module = N.arm9_read(rom)
            code = bytearray(code)
            code[at] ^= 0xFF
            N.arm9_write(rom, bytes(code), module)
            return rom
        hooked, _ = self.apply(rom_for("POKEMON PL"), "POKEMON PL")
        code, module = N.arm9_read(hooked)
        forged = bytearray(code)
        forged[code.find(R4.DOUBLES_MAGIC) - 4] ^= 1
        N.arm9_write(hooked, bytes(forged), module)
        wrong = rom_for("POKEMON PL")
        for rom, key in ((broken(TAIL + 4), "POKEMON PL"), (broken(TWO + 6), "POKEMON PL"), (hooked, "POKEMON PL"),
                         (wrong, "POKEMON D")):
            after, log = self.apply(rom, key, [trainer(3), trainer(3)])
            self.assertEqual(after, rom)
            self.assertEqual(len(log), 1)
            self.assertTrue(log[0].startswith("Combats doubles : NON appliqués ("), log[0])

    def test_option_off_does_nothing(self):
        rom = rom_for("POKEMON D")
        self.assertEqual(self.apply(rom, "POKEMON D", on=False), (rom, []))


if __name__ == "__main__":
    unittest.main()
