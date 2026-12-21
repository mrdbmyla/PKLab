import ast
import json
import os
from pathlib import Path
import re
import struct
import sys
import tempfile
import tomllib
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

APP = Path(__file__).resolve().parents[1] / "app"
sys.path.insert(0, str(APP))
import bw2_coop_actor as actor
import bw2_coop_live as live


class StaticFrameTests(unittest.TestCase):
    def setUp(self):
        self.memory = bytearray(0x400000)
        self.writes = []
        self.scene = (0x2200000, 489)
        self.reader = SimpleNamespace(
            key="POKEMON B2", coop_system_address=0x21dbc80, coop_static=True,
            in_ram=lambda address: 0x2000000 <= address < 0x2400000,
            host=lambda address: address - 0x2000000,
            pm=SimpleNamespace(read_bytes=lambda i, n: self.memory[i:i+n], write_bytes=self.write))
        self.put(self.reader.coop_system_address, struct.pack("<I", 0x2100000))
        self.put(0x2100014, struct.pack("<I", self.scene[0]))
        self.revision = actor.BW2_REVISIONS[self.reader.key]
        with patch.object(actor, "verified_bw2_rom", return_value=SimpleNamespace(game=self.reader.key,
                          spawn=self.revision.spawn, move=self.revision.move, remove=self.revision.remove)):
            self.partner = live._StoryFrame(self.reader, "test.nds")
        self.partner.actor = 0x2200200
        self.put(actor.FRAME_CALL, actor.ORIGINAL_FRAME_CALL)
        self.put(self.revision.move & ~1, actor.MOVE_CODE)
        self.put(self.revision.spawn & ~1, actor.SPAWN_CODE)

    def put(self, address, data):
        i = self.reader.host(address)
        self.memory[i:i+len(data)] = data

    def write(self, i, data, size):
        self.writes.append((i + 0x2000000, data))
        self.memory[i:i+size] = data
        if i == 0x3100 and data == struct.pack("<I", 1):
            struct.pack_into("<I", self.memory, i + 20, 1)
            struct.pack_into("<I", self.memory, i, 2)

    def install(self):
        self.put(actor.FRAME_CALL, actor.PARTNER_FRAME_CALL)
        self.put(actor.SCRATCH, actor.STATIC_CODE)

    def test_jit_never_falls_back_to_patching_live_code(self):
        with self.assertRaises(RuntimeError):
            self.partner._call(self.scene, self.revision.spawn, 0x2200100)
        self.assertEqual(self.writes, [])

    def test_only_data_writes_for_spawn_move_story_and_cleanup(self):
        self.install()
        self.assertEqual(self.partner._call(self.scene, self.revision.spawn, 0x2200100, bytes(36)), 1)
        self.assertTrue(self.partner._queue_move(self.scene, (1, 2, 3, 0)))
        self.assertTrue(self.partner.compare_and_store(self.scene, [(0x2201000, 7, 9)]))
        self.partner._clear_frame()
        self.assertTrue(all(actor.SYSTEM_SLOT <= addr < addr + len(data) <= actor.SCRATCH + 0x800
                            for addr, data in self.writes))
        self.assertEqual(self.partner._word(actor.SYSTEM_SLOT), self.reader.coop_system_address)
        commands = [data for addr, data in self.writes if addr == actor.REQUEST and len(data) >= 36]
        self.assertEqual([struct.unpack_from("<I", data, 16)[0] for data in commands],
                         [self.revision.spawn, self.revision.move, actor.COMPARE_ADDRESS | 1])
        self.assertEqual(commands[-1][36:], struct.pack("<III", 0x2201000, 7, 9))
        self.assertEqual(self.memory[0x3000:0x3000+len(actor.STATIC_CODE)], actor.STATIC_CODE)

    def test_busy_or_damaged_hook_is_never_overwritten(self):
        self.install()
        for status in (1, 4):
            self.put(actor.REQUEST, struct.pack("<I", status))
            self.assertFalse(self.partner._queue_move(self.scene, (1, 2, 3, 0)))
        self.put(actor.REQUEST, bytes(4))
        self.put(actor.COMPARE_ADDRESS, bytes(2))
        with self.assertRaises(RuntimeError):
            self.partner.compare_and_store(self.scene, [(0x2201000, 7, 9)])
        self.assertEqual(self.writes, [])

    def test_interpreter_fallback_restores_original_call(self):
        self.partner.static = False
        self.assertTrue(self.partner.compare_and_store(self.scene, [(0x2201000, 7, 9)]))
        self.assertEqual(self.memory[0x5342:0x5346], actor.ORIGINAL_FRAME_CALL)
        self.assertEqual(self.memory[0x3000:0x3800], bytes(0x800))

    def test_timed_out_pending_story_command_does_not_run_on_resume(self):
        self.install()
        self.reader.pm.write_bytes = lambda i, data, size: self.put(i + 0x2000000, data)
        with patch.object(actor.time, "monotonic", side_effect=[0, 2]):
            with self.assertRaisesRegex(RuntimeError, "did not finish"):
                self.partner.compare_and_store(self.scene, [(0x2201000, 7, 9)])
        self.assertEqual(self.partner._word(actor.REQUEST), 0)

    def test_compressed_copy_round_trip_and_foreign_padding(self):
        import bw2_coop_patch as patcher
        import nds_rebuild as nds
        code = bytearray(0x7000)
        table = 0x2004000 + len(code) - 64
        struct.pack_into("<4I", code, 0xfb0, table, table + 64, table - 0x1480, table - 0x1480)
        struct.pack_into("<I", code, 0xfcc, 0xdec00621)
        code[-64:] = patcher.AUTOLOAD
        code[0x1342:0x1346] = actor.ORIGINAL_FRAME_CALL
        image = bytearray(0x4000) + code
        image.extend(b"\xff" * (0x77800 - len(image)))
        struct.pack_into("<4I", image, 0x20, 0x4000, 0x2004800, 0x2004000, len(code))
        struct.pack_into("<I", image, 0x50, len(image))
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "copy.nds"
            path.write_bytes(image)
            patcher._patch_copy(path)
            result = path.read_bytes()
            self.assertEqual(nds.crc16(result[:0x15e]), struct.unpack_from("<H", result, 0x15e)[0])
            loaded, module = nds.arm9_read(result)
            self.assertEqual(module, 0xfb0)
            self.assertEqual(loaded[0x1342:0x1346], actor.PARTNER_FRAME_CALL)
            self.assertEqual(loaded[-336:-80], actor.STATIC_CODE.ljust(256, b"\0"))
            image[-1] = 0
            path.write_bytes(image)
            with self.assertRaises(ValueError):
                patcher._patch_copy(path)
            self.assertEqual(path.read_bytes(), image)

    def test_autoload_keeps_existing_sections_and_zeros_mailbox(self):
        import bw2_coop_patch as patcher
        code = bytearray(0x7000)
        table = 0x2004000 + len(code) - 64
        struct.pack_into("<4I", code, 0xfb0, table, table + 64, table - 0x1480, table - 0x1480)
        code[-64:] = patcher.AUTOLOAD
        code[0x1342:0x1346] = actor.ORIGINAL_FRAME_CALL
        result = patcher.static_arm9(code, 0xfb0)
        self.assertEqual(result[0x1342:0x1346], bytes.fromhex("fdf75dfe"))
        start, end, source = struct.unpack_from("<3I", result, 0xfb0)
        self.assertEqual((end - start, source), (80, table - 0x1480))
        self.assertEqual(result[-80:-16], code[-64:])
        dest, length, init, zero = struct.unpack_from("<4I", result, len(result)-16)
        self.assertEqual((dest, length, init, zero), (actor.SCRATCH, 0x100, 0, 0x700))
        self.assertEqual(result[-336:-80], actor.STATIC_CODE.ljust(256, b"\0"))
        self.assertEqual(result[-336+128:-336+164], actor.COMPARE_STORE)
        code[-1] = 1
        with self.assertRaises(ValueError):
            patcher.static_arm9(code, 0xfb0)


class LaunchTests(unittest.TestCase):
    def test_launch_uses_copy_but_keeps_logical_rom_and_save(self):
        node = next(n for n in ast.parse((APP / "app.py").read_bytes()).body
                    if isinstance(n, ast.FunctionDef) and n.name == "_launch_emulator")
        state = dict(host="me", automatic_transport=True, live_wins=[], links=[], members={"me": {"joined": True}})
        with tempfile.TemporaryDirectory() as work:
            rom = Path(work) / "game.nds"
            rom.touch()
            ns = dict(os=os, re=re, Path=Path, IS_WIN=True, BASE_DIR=work, STATE=None,
                      EMULATOR_BUNDLES={"melonds": dict(needs_script=False, label="DS")},
                      _path_in_test_library=lambda _: True, _battery_save_path=lambda *_: None,
                      shiny4=Mock(active=lambda: False), SOCIAL=SimpleNamespace(me="me"),
                      _coop_identity=lambda _: ("POKEMON B2", "melonds"), BW2_REVISIONS=actor.BW2_REVISIONS,
                      BW2Story=lambda *_: SimpleNamespace(_state=lambda: state),
                      _ensure_bundled_extracted=lambda _: str(rom.parent / "test.exe"),
                      gen4_maps=SimpleNamespace(REPO_BY_GAME=[]), gen5_maps=SimpleNamespace(GAMES=[]),
                      melonds_states=Mock(slot=lambda *a, **k: rom), _EMBED_OVERLAY=False)
            for name in ("CoopPartyMovement", "bw2_coop_patch", "_ml1_main_ram", "_kill_stale_emulator",
                         "_stop_emulator", "load_rom_side_data", "_ensure_melonds_keyboard_defaults",
                         "osdep", "_write_emulator_pid_file", "threading", "embed_emulator_window",
                         "_run_white2_coop", "_speed_log"):
                ns[name] = Mock()
            jit = next(n for n in ast.parse((APP / "app.py").read_bytes()).body
                       if isinstance(n, ast.FunctionDef) and n.name == "_melonds_jit")
            exec(compile(ast.Module(body=[node, jit], type_ignores=[]), "app.py", "exec"), ns)
            for folder in (SimpleNamespace(name=str(rom.parent / "patch")), None):
                proc = SimpleNamespace(pid=123)
                ns["osdep"].popen_emulator.return_value = proc
                ns["bw2_coop_patch"].for_launch.return_value = folder
                result = ns[node.name]("melonds", str(rom), False, coop_session="a"*32)
                self.assertEqual(result, (True, None))
                args = ns["osdep"].popen_emulator.call_args.args[0]
                self.assertEqual(Path(args[1]), Path(folder.name) / rom.name if folder else rom)
                self.assertEqual(ns["CURRENT_ROM_PATH"], str(rom))
                self.assertIs(getattr(proc, "bw2_folder", None), folder)
                cfg = ns["_ensure_melonds_keyboard_defaults"].call_args.kwargs
                self.assertEqual(cfg["jit"], folder is not None)
                self.assertEqual(cfg["save_dir"], rom.parent if folder else None)

    @patch.dict(os.environ, PKLAB_BW2_JIT="1")
    def test_patch_only_for_cold_bw2_coop_or_matching_state(self):
        import bw2_coop_patch as patcher
        with tempfile.TemporaryDirectory() as work:
            rom = Path(work) / "test.nds"
            rom.write_bytes(b"POKEMON B2\0\0IREF")
            with patch.object(patcher, "prepare", return_value="prepared") as prepare:
                with patch.dict(os.environ, PKLAB_BW2_JIT="0"):
                    self.assertIsNone(patcher.for_launch(rom, work, True, None, None))
                self.assertIsNone(patcher.for_launch(rom, work, False, None, None))
                self.assertIsNone(patcher.for_launch(rom, work, True, "old", lambda *_: bytes(0x6000)))
                prepare.assert_not_called()
                self.assertEqual(patcher.for_launch(rom, work, True, None, None), "prepared")
                ram = bytearray(0x6000)
                ram[0x5342:0x5346] = actor.PARTNER_FRAME_CALL
                ram[0x3000:0x3000+len(actor.STATIC_CODE)] = actor.STATIC_CODE
                self.assertEqual(patcher.for_launch(rom, work, False, "state", lambda *_: ram), "prepared")
                prepare.side_effect = OSError("disk full")
                self.assertIsNone(patcher.for_launch(rom, work, True, None, None))
                with self.assertRaises(OSError):
                    patcher.for_launch(rom, work, True, "state", lambda *_: ram)

    def test_jit_and_save_directory(self):
        names = {"_ensure_melonds_keyboard_defaults", "_toml_line_key", "_toml_force",
                 "_atomic_write_text", "_melonds_jit"}
        nodes = [node for node in ast.parse((APP / "app.py").read_bytes()).body
                 if isinstance(node, ast.FunctionDef) and node.name in names]
        ns = dict(os=os, json=json, tempfile=tempfile, tomllib=tomllib, MELONDS_FPS=(60, 120, 30),
                  MELONDS_KEYBOARD_DEFAULTS={"A": 1}, cap_color=__import__("cap_color"), _log_ignored=lambda: None)
        exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
        with tempfile.TemporaryDirectory() as work:
            for direct, generic, hunt, patched, expected in (
                    (1, None, None, True, True), (1, None, None, False, False),
                    (1, "POKEMON W", None, False, True), (None, None, 1, False, False),
                    (None, None, None, False, True)):
                jit = ns["_melonds_jit"](direct, generic, hunt, patched)
                save = Path(work) / "é" if patched else None
                self.assertTrue(ns["_ensure_melonds_keyboard_defaults"](work, jit, Path(work), save))
                config = tomllib.loads((Path(work) / "melonDS.toml").read_text(encoding="utf-8"))
                self.assertIs(config["JIT"]["Enable"], expected)
                self.assertEqual(config["Instance0"].get("SaveFilePath", ""), save.as_posix() if save else "")
