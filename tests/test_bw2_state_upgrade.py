import os
from pathlib import Path
import struct
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

APP = Path(__file__).resolve().parents[1] / "app"
sys.path.insert(0, str(APP))
import bw2_coop_actor as actor
import bw2_coop_patch as patcher
import melonds_states

BASE = 0x40


def ram_of(path, key):
    data = Path(path).read_bytes()
    return data[BASE:BASE + 0x400000]


class StateUpgradeTests(unittest.TestCase):
    def setUp(self):
        self.work = tempfile.TemporaryDirectory()
        work = Path(self.work.name)
        self.rom = work / "test.nds"
        self.rom.write_bytes(b"POKEMON B2\0\0IREF")
        folder = work / "states" / "romsha"
        folder.mkdir(parents=True)
        self.state = folder / "test.ml1"
        self.data = bytearray(b"MELN" + bytes(BASE - 4) + bytes(0x400000) + bytes(0x100))
        struct.pack_into("<HHI", self.data, 4, 13, 0, len(self.data))
        self.data[BASE + 0x3FFE00:BASE + 0x3FFE0B] = b"POKEMON B2\0"
        self.put(actor.FRAME_CALL, actor.ORIGINAL_FRAME_CALL)

    def tearDown(self):
        self.work.cleanup()

    def put(self, address, data):
        i = BASE + address - 0x2000000
        self.data[i:i + len(data)] = data

    def write_state(self):
        self.state.write_bytes(self.data)
        os.utime(self.state, ns=(1_000_000_000, 1_000_000_000))
        melonds_states.seal(self.state)
        return bytes(self.data)

    def launch(self, bw2_coop=True):
        folder = Mock()
        with patch.dict(os.environ, PKLAB_BW2_JIT="1"), patch.object(patcher, "prepare", return_value=folder) as prepare:
            return patcher.for_launch(self.rom, self.work.name, bw2_coop, str(self.state), ram_of), prepare, folder

    def assert_upgraded(self, before):
        result, _, folder = self.launch()
        self.assertIs(result, folder)
        self.assertTrue(patcher.patched_state(self.rom, str(self.state), ram_of))
        self.assertTrue(melonds_states.matches(self.state))
        self.assertEqual(self.state.stat().st_mtime_ns, 1_000_000_000)
        self.assertEqual(self.state.with_name("test.ml1.avant_jit").read_bytes(), before)
        after = self.state.read_bytes()
        self.assertEqual(len(after), len(before))
        changed = [i for i in range(len(before)) if before[i] != after[i]]
        self.assertTrue(all(BASE + 0x3000 <= i < BASE + 0x3000 + actor.SCRATCH_SIZE or BASE + 0x5342 <= i < BASE + 0x5346
                            for i in changed))

    def test_old_coop_state_gets_static_hook_so_jit_stays_on(self):
        self.assert_upgraded(self.write_state())

    def test_state_saved_with_live_hook_is_converted(self):
        self.put(actor.FRAME_CALL, actor.PARTNER_FRAME_CALL)
        self.put(actor.SCRATCH, actor._hook_code(0x21dbc80))
        self.put(actor.REQUEST, struct.pack("<I", 2))
        self.assert_upgraded(self.write_state())

    def test_untouched_when_not_coop_disabled_unknown_or_unsealed(self):
        before = self.write_state()
        result, prepare, _ = self.launch(bw2_coop=False)
        self.assertIsNone(result)
        with patch.dict(os.environ, PKLAB_BW2_JIT="0"):
            self.assertIsNone(patcher.for_launch(self.rom, self.work.name, True, str(self.state), ram_of))
        self.put(actor.SCRATCH + 0x10, b"\x01")
        self.write_state()
        result, prepare, _ = self.launch()
        self.assertIsNone(result)
        prepare.assert_not_called()
        self.data[BASE + 0x3010] = 0
        self.write_state()
        self.state.with_suffix(".ml1.pklab.json").unlink()
        result, prepare, _ = self.launch()
        self.assertIsNone(result)
        prepare.assert_not_called()
        self.assertEqual(self.state.read_bytes(), before)
        self.assertFalse(self.state.with_name("test.ml1.avant_jit").exists())

    def test_failed_reseal_restores_the_original_state(self):
        before = self.write_state()
        with patch.object(melonds_states, "seal", side_effect=OSError("disk full")):
            result, _, folder = self.launch()
        self.assertIsNone(result)
        folder.cleanup.assert_called_once()
        self.assertEqual(self.state.read_bytes(), before)
        self.assertTrue(melonds_states.matches(self.state))

    def test_interrupted_upgrade_is_rolled_back_on_next_resume(self):
        before = self.write_state()
        backup = self.state.with_name("test.ml1.avant_jit")
        backup.write_bytes(before)
        os.utime(backup, ns=(1_000_000_000, 1_000_000_000))
        self.state.write_bytes(b"X" * len(before))
        os.utime(self.state, ns=(1_000_000_000, 1_000_000_000))
        melonds_states._digest.cache_clear()
        self.assertFalse(melonds_states.matches(self.state))
        patcher.recover_state(str(self.state))
        self.assertEqual(self.state.read_bytes(), before)
        self.assertTrue(melonds_states.matches(self.state))
        patcher.recover_state(None)

    def test_newer_unsealed_state_is_never_replaced_by_the_backup(self):
        before = self.write_state()
        backup = self.state.with_name("test.ml1.avant_jit")
        backup.write_bytes(before)
        os.utime(backup, ns=(1_000_000_000, 1_000_000_000))
        self.state.write_bytes(b"Y" * len(before))
        patcher.recover_state(str(self.state))
        self.assertEqual(self.state.read_bytes(), b"Y" * len(before))

    def test_truncated_or_unknown_container_is_not_converted(self):
        struct.pack_into("<4sHHI", self.data, 0, b"MELN", 13, 0, len(self.data) + 16)
        before = self.write_state()
        result, prepare, _ = self.launch()
        self.assertIsNone(result)
        prepare.assert_not_called()
        self.assertEqual(self.state.read_bytes(), before)

    def test_failed_preparation_leaves_state_alone(self):
        before = self.write_state()
        with patch.dict(os.environ, PKLAB_BW2_JIT="1"), patch.object(patcher, "prepare", side_effect=OSError("disk full")):
            self.assertIsNone(patcher.for_launch(self.rom, self.work.name, True, str(self.state), ram_of))
        self.assertEqual(self.state.read_bytes(), before)


if __name__ == "__main__":
    unittest.main()
