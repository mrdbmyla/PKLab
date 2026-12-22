import os
import random
import struct
import sys
import unittest
from unittest.mock import patch

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, "app"), os.path.join(ROOT, "tests")]

import nature_ds as S
import nds_rebuild as N
from level_cap_ds import _bl, _bl_target
from test_level_cap_ds import make_rom, put

LOAD = 0x02000000
CREATE, FINISH, NATURE = LOAD + 0xE00, LOAD + 0x1800, LOAD + 0x1A00
SITES = [0x1000 + 0x100 * i for i in range(4)]


def secure():
    rng = random.Random(4)
    out = bytearray(rng.choice(range(1, 0xD0)) for _ in range(0x800))
    for i in range(12):
        put(out, 0x40 + 0x98 * i, bytes((i, 0xDF, 0x70, 0x47)))
    return out


def arm9(gen5):
    code = secure() + bytes(0x1800)
    for site in SITES:
        if gen5:
            put(code, site, bytes.fromhex("d2885b780498211c"), _bl(LOAD + site + 8, FINISH))
        else:
            put(code, site, bytes.fromhex("ff2180f0d0ee031c012000901b060196022002900020039089885288109800001b0e"),
                _bl(LOAD + site + 34, CREATE))
    if gen5:
        put(code, 0x1700, S.GENDER5)
        at = FINISH - LOAD + 0x40
        put(code, at, bytes.fromhex("281c00210022"), _bl(LOAD + at + 6, LOAD + 0xE00),
            bytes.fromhex("0012192100f000e80906281c090e"), _bl(LOAD + at + 24, NATURE))
    put(code, 0x1F1C, struct.pack("<I", 0xDEC00621))
    return code


def rom_for(key):
    return make_rom(key, bytes(0x100), arm9(key in S.GEN5), unit=2 if key in S.GEN5 else 0)


def run_create(code, base, registers, stack):
    reg, ram, sp = list(registers) + [0] * (8 - len(registers)), dict(enumerate(stack)), 0
    pc, left, carry = base, 0, False
    mask = 0xFFFFFFFF
    for _ in range(4000):
        op = struct.unpack_from("<H", code, pc)[0]
        pc += 2
        kind, d, s, n, imm = op >> 11, op & 7, op >> 3 & 7, op >> 6 & 31, op & 0xFF
        big = op >> 8 & 7
        if op >> 8 == 0xB5 or op >> 8 == 0xBD:
            names = [r for r in range(8) if op >> r & 1] + ["pc"]
            if op >> 8 == 0xB5:
                sp -= len(names)
                ram.update({sp + i: "lr" if r == "pc" else reg[r] for i, r in enumerate(names)})
                continue
            for i, r in enumerate(names):
                if r == "pc":
                    return ram[sp + i], reg[:4], [ram[k] for k in range(len(stack))], sp + len(names)
                reg[r] = ram[sp + i]
            sp += len(names)
        elif kind == 0:
            reg[d] = left = reg[s] << n & mask
        elif kind == 1:
            reg[d] = left = reg[s] >> n
        elif op >> 9 == 0x0C:
            reg[d] = left = reg[s] + reg[op >> 6 & 7] & mask
        elif op >> 9 == 0x0E:
            reg[d] = left = reg[s] + (op >> 6 & 7) & mask
        elif op >> 9 == 0x0D:
            reg[d] = left = reg[s] - reg[op >> 6 & 7] & mask
        elif kind == 4:
            reg[big] = left = imm
        elif kind == 5:
            left, carry = reg[big] - imm & mask, reg[big] >= imm
        elif kind == 6:
            reg[big] = left = reg[big] + imm & mask
        elif kind == 7:
            reg[big] = left = reg[big] - imm & mask
        elif op >> 6 == 0x10A:
            left, carry = reg[d] - reg[s] & mask, reg[d] >= reg[s]
        elif op >> 6 == 0x10C:
            reg[d] = left = reg[d] | reg[s]
        elif kind == 9:
            reg[big] = struct.unpack_from("<I", code, (pc + 2 & ~3) + 4 * imm)[0]
        elif kind == 0x12:
            ram[sp + imm] = reg[big]
        elif kind == 0x13:
            reg[big] = ram[sp + imm]
        elif op >> 12 == 0xD:
            if {0: left == 0, 2: carry, 3: not carry}[op >> 8 & 15]:
                pc += 2 + 2 * (imm - 256 if imm & 128 else imm)
        elif kind == 0x1C:
            off = op & 0x7FF
            pc += 2 + 2 * (off - 0x800 if off & 0x400 else off)
        else:
            raise AssertionError(hex(op))
    raise AssertionError("boucle")


class NatureDsTests(unittest.TestCase):
    def apply(self, rom, key):
        log = []
        return S.patch(rom, key, log), log

    def test_gen4_index_lives_above_the_level(self):
        for key in S.GEN4:
            member = bytearray(range(20))
            struct.pack_into("<H", member, 8, 57)
            before = bytes(member)
            S.write(member, 6, key, 24, 1)
            self.assertEqual((member[8], member[9]), (57, 25 | 2 << 5))
            S.write(member, 6, key, None, 0)
            self.assertEqual(member[9], 1 << 5)
            S.write(member, 6, key, None, None)
            self.assertEqual(bytes(member), before)

    def test_gen5_keeps_gender_level_and_form(self):
        for key in S.GEN5:
            member = bytearray(struct.pack("<BBHHH", 255, 0x12, 57, 479, 3))
            S.write(member, 0, key, 0, 2)
            self.assertEqual(struct.unpack("<BBHHBB", member), (255, 0x32, 57, 479, 3, 1))
            S.write(member, 0, key, None, None)
            self.assertEqual(struct.unpack("<BBHHBB", member), (255, 0x32, 57, 479, 3, 0))

    def test_invalid_indices_are_refused(self):
        for key, nature, ability, offset in (
                ("POKEMON PL", 25, 0, 0), ("POKEMON PL", -1, 0, 0), ("POKEMON PL", True, 0, 0), ("POKEMON PL", 1, 2, 0),
                ("POKEMON B", 1, 3, 0), ("POKEMON B", 1, 0, 4), ("POKEMON B", 1, 0, -1), ("POKEMON E", 1, 0, 0)):
            member = bytearray(8)
            with self.assertRaises(ValueError):
                S.write(member, offset, key, nature, ability)
            self.assertEqual(member, bytes(8))

    def test_gen4_personality_gets_the_nature_and_keeps_the_gender(self):
        rom = rom_for("POKEMON PL")
        self.assertTrue(self.apply(rom, "POKEMON PL")[0])
        code = N.arm9_read(rom)[0]
        start = _bl_target(code[SITES[0] + 34:SITES[0] + 38], LOAD + SITES[0] + 34) - LOAD
        rng = random.Random(9)
        for low in (0x78, 0x88, 0x21, 0x1D):
            for nature in (None, *range(25)):
                for ability in (None, 0, 1):
                    member = bytearray(8)
                    struct.pack_into("<H", member, 2, 63)
                    S.write(member, 0, "POKEMON PL", nature, ability)
                    level = struct.unpack_from("<H", member, 2)[0]
                    pid = rng.choice((0xFFFFFF00, 0, rng.getrandbits(24) << 8)) | low
                    target, regs, stack, sp = run_create(code, start, [11, 22, level, 31], [1, pid, 2, 0])
                    self.assertEqual((target, regs, sp), (CREATE | 1, [11, 22, 63, 31], 0))
                    self.assertEqual((stack[0], stack[2:]), (1, [2, 0]))
                    self.assertEqual(stack[1] & 0xFE, low & 0xFE)
                    self.assertEqual(stack[1] & 1, low & 1 if ability is None else ability)
                    if nature is not None:
                        self.assertEqual(stack[1] % 25, nature)
                    elif ability is None:
                        self.assertEqual(stack[1], pid)

    def test_gen5_hook_calls_the_game_then_sets_the_nature(self):
        rom = rom_for("POKEMON B2")
        self.assertTrue(self.apply(rom, "POKEMON B2")[0])
        code = N.arm9_read(rom)[0]
        start = code.find(S.MAGIC) - len(S.CODE5)
        for site in SITES:
            self.assertEqual(_bl_target(code[site + 8:site + 12], LOAD + site + 8), LOAD + start)
        self.assertEqual(_bl_target(code[start + 6:start + 10], LOAD + start + 6), FINISH)
        self.assertEqual(_bl_target(code[start + 18:start + 22], LOAD + start + 18), NATURE)
        self.assertEqual((code.count(S.GENDER5), code.count(S.GENDER5_NEW)), (0, 1))

    def test_every_game_only_changes_the_expected_bytes_once(self):
        for key in S.GEN4 + S.GEN5:
            rom = rom_for(key)
            before = N.arm9_read(rom)[0]
            edits = S._edits(before, LOAD, key in S.GEN5)
            self.assertEqual(self.apply(rom, key), (True, [S.DONE]))
            after = N.arm9_read(rom)[0]
            allowed = {at + i for at, data in edits for i in range(len(data))}
            self.assertLessEqual({i for i in range(len(before)) if before[i] != after[i]}, allowed)
            once = bytes(rom)
            self.assertTrue(self.apply(rom, key)[0])
            self.assertEqual(bytes(rom), once)

    def test_system_routines_and_called_code_are_avoided(self):
        for gen5 in (False, True):
            code = arm9(gen5)
            at, body = S._edits(code, LOAD, gen5)[0]
            for mark in S.SERVICE.finditer(code[:S.SECURE]):
                self.assertTrue(mark.end() <= at or at + len(body) + S.MARGIN <= mark.start())
            put(code, 0x1E00, _bl(LOAD + 0x1E00, LOAD + at + 8 & ~1))
            self.assertNotEqual(S._edits(code, LOAD, gen5)[0][0], at)

    def test_unknown_code_changes_nothing(self):
        def refused(rom, key):
            before = bytes(rom)
            ok, log = self.apply(rom, key)
            self.assertFalse(ok)
            self.assertEqual(bytes(rom), before)
            self.assertEqual(len(log), 1)
            self.assertTrue(log[0].startswith("Natures et talents : NON appliqués ("))
        for key, offsets in (("POKEMON D", (SITES[2] + 9, SITES[0] + 35)),
                             ("POKEMON W2", (SITES[2] + 5, SITES[1] + 10, 0x1704, FINISH - LOAD + 0x41))):
            for at in offsets:
                rom = rom_for(key)
                rom[0x4000 + at] ^= 0xFF
                refused(rom, key)
        rom = rom_for("POKEMON D")
        rom[0x4000:0x4800] = bytes(0x800)
        refused(rom, "POKEMON D")
        refused(rom_for("POKEMON D"), "POKEMON P")
        refused(rom_for("POKEMON D"), "POKEMON E")
        refused(bytearray(), "POKEMON D")
        rom = rom_for("POKEMON D")
        self.apply(rom, "POKEMON D")
        rom[0x4000 + SITES[3] + 36] ^= 1
        refused(rom, "POKEMON D")

    def test_coop_recovers_the_original_only_when_the_hook_is_intact(self):
        rom = rom_for("POKEMON B2")
        before = N.arm9_read(rom)[0]
        at, body = S._edits(before, LOAD, True)[0]
        self.assertTrue(self.apply(rom, "POKEMON B2")[0])
        code = N.arm9_read(rom)[0]
        with patch.dict(S.COOP_FILLER, {b"IREF": before[at:at + len(body)]}):
            self.assertEqual(S.original_arm9(code, LOAD, b"IREF"), before)
            self.assertEqual(S.original_arm9(before, LOAD, b"IREF"), before)
            self.assertEqual(S.original_arm9(code, LOAD, b"IREO"), code)
            for offset in (at + 2, at + 7, SITES[1] + 10, 0x1700 + 27):
                forged = bytearray(code)
                forged[offset] ^= 1
                self.assertEqual(S.original_arm9(forged, LOAD, b"IREF"), bytes(forged))
            forged = bytearray(code)
            forged[0x1500] ^= 1
            self.assertNotEqual(S.original_arm9(forged, LOAD, b"IREF"), before)


if __name__ == "__main__":
    unittest.main()
