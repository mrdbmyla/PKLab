import hashlib
import os
import struct
import subprocess
import sys
import tempfile
import threading
import types
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import azahar_reader
import shiny4
import shiny4_azahar as az

ON_WINDOWS = sys.platform == "win32"
TID = 0x0004000000055D00
OTHER = "000400000011C400"
SD = "sdmc/Nintendo 3DS/" + "0" * 32 + "/" + "0" * 32 + "/"
SAVE = SD + "title/00040000/00055d00/data/00000001/main"
EXE = b"azahar d'origine"
SHA = hashlib.sha256(EXE).hexdigest()
INI = r'''[Controls]
profile=0
profiles\1\button_a="code:74,engine:keyboard"
profiles\1\button_b="axis:1,engine:sdl,guid:0,port:0"
profiles\1\button_up="direction:up,engine:sdl,hat:0"
profiles\1\circle_pad="code$016777234$1engine$0keyboard,down:code$016777237$1engine$0keyboard,engine:analog_from_button,left:code$081$1engine$0keyboard,right:engine$0sdl$1axis$01,up:code$090$1engine$0keyboard"

[Data%20Storage]
use_custom_storage=false
sdmc_directory=D:/joueur/sdmc/

[Layout]
layout_option=4

[UI]
saveStateWarning\default=true
saveStateWarning=true
'''


class Proc:
    def __init__(self, pid):
        self.pid = pid

    def poll(self):
        return None


class AzaharCase(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        for target in (shiny4.S, shiny4.KEYS, az._KNOWN):
            saved = dict(target)
            self.addCleanup(lambda t=target, s=saved: (t.clear(), t.update(s)))
        self.home = self.root / "azahar"
        self.exe = self.home / "azahar.exe"
        self.put("azahar.exe", EXE, self.home)
        self.put("plugins/platforms/qwindows.dll", b"dll", self.home)
        self.put("azahar-room.exe", b"salon", self.home)
        for rel in (SAVE, SD + "title/00040000/0011c400/data/00000001/main", SD + "extdata/00000000/0000055D/icon",
                    SD + "title/0004000e/00055d00/content/00000000.app", "nand/data/0/sysdata/config",
                    "sysdata/aes_keys.txt", "log/azahar_log.txt", f"states/{OTHER}.00.cst", "states/0004000000055D00.00.cst",
                    "shaders/vulkan/transferable/0004000000055D00_vs.vkch", f"shaders/vulkan/transferable/{OTHER}_vs.vkch",
                    "cheats/0004000000055D00.txt", "load/mods/0004000000055D00/romfs/a.bin", f"load/mods/{OTHER}/romfs/a.bin"):
            self.put(rel, rel.encode())
        self.put("config/qt-config.ini", INI.encode())
        self.rom = self.root / "X.3ds"
        self.rom.write_bytes(b"rom")
        self.state = self.home / "user" / "states" / "0004000000055D00.00.cst"

    def put(self, rel, data, base=None):
        path = (base or self.home / "user") / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return path

    def set(self, name, value, on=app):
        patch = mock.patch.object(on, name, value)
        patch.start()
        self.addCleanup(patch.stop)
        return value

    def prepare(self, **kw):
        stem, dirs = az.prepare(str(self.root), str(self.exe), str(self.rom), str(self.state), TID, SHA, **kw)
        self.assertEqual("0004000000055D00.00", stem)
        return [Path(d) for d in dirs]

    def hunt(self):
        dirs = self.prepare()
        shiny4.S.update(active=True, engine="azahar", kept=None, dirs=[str(d) for d in dirs], ports=[50001, 50002, 50003, 50004],
                        procs=[Proc(11 + i) for i in range(4)], hwnds=[1, 2, 3, 4], stem="0004000000055D00.00", rom=str(self.rom))
        self.set("CURRENT_ENGINE_KEY", "azahar")
        self.set("AZAHAR_DIR", str(self.home))
        self.set("_ctr_title_id", lambda rom: TID)
        return dirs


class PrepareTests(AzaharCase):
    def tree(self):
        return {str(p.relative_to(self.home)): (p.read_bytes(), p.stat().st_mtime_ns) for p in self.home.rglob("*") if p.is_file()}

    def test_every_window_owns_its_data_and_nothing_of_the_player_changes(self):
        before = self.tree()
        dirs = self.prepare()
        self.assertEqual(4, len(set(dirs)))
        for i, d in enumerate(dirs):
            save = d / "user" / SAVE
            self.assertEqual(SAVE.encode(), save.read_bytes())
            save.write_bytes(b"partie %d" % i)
            (d / "user" / "config" / "qt-config.ini").write_text("ecrase", "utf-8")
            (d / "user" / "states" / "0004000000055D00.00.cst").write_bytes(b"etat %d" % i)
        self.assertEqual(before, self.tree())
        self.assertEqual([b"partie %d" % i for i in range(4)], [(d / "user" / SAVE).read_bytes() for d in dirs])

    def test_only_this_game_is_copied(self):
        user = self.prepare()[0] / "user"
        got = {p.relative_to(user).as_posix() for p in user.rglob("*") if p.is_file()}
        self.assertEqual({SAVE, SD + "extdata/00000000/0000055D/icon", SD + "title/0004000e/00055d00/content/00000000.app",
                          "nand/data/0/sysdata/config", "sysdata/aes_keys.txt", "states/0004000000055D00.00.cst",
                          "shaders/vulkan/transferable/0004000000055D00_vs.vkch", "cheats/0004000000055D00.txt",
                          "load/mods/0004000000055D00/romfs/a.bin", "config/qt-config.ini"}, got)

    def test_big_read_only_files_take_no_space(self):
        d = self.prepare()[1]
        for rel in ("azahar.exe", "user/" + SD + "title/0004000e/00055d00/content/00000000.app", "user/load/mods/0004000000055D00/romfs/a.bin"):
            self.assertTrue(os.path.samefile(self.home / rel, d / rel), rel)
        self.assertFalse(os.path.samefile(self.home / "user" / SAVE, d / "user" / SAVE))
        self.assertFalse((d / "azahar-room.exe").exists())

    def test_a_disk_without_links_gets_verified_copies(self):
        with mock.patch.object(az.os, "link", side_effect=OSError):
            d = self.prepare()[0]
        self.assertEqual(EXE, (d / "azahar.exe").read_bytes())
        self.assertFalse(list(self.root.rglob("*.part")))

    def test_a_damaged_copy_is_refused(self):
        with mock.patch.object(az.os, "link", side_effect=OSError), \
                mock.patch.object(az.shutil, "copyfile", lambda s, d: Path(d).write_bytes(b"autre")):
            with self.assertRaises(OSError):
                self.prepare()

    def test_an_unknown_version_is_refused_before_anything_is_written(self):
        self.exe.write_bytes(b"azahar modifie..")
        with self.assertRaises(OSError):
            self.prepare()
        self.assertFalse((self.root / "shiny4").exists())

    def test_an_interrupted_copy_never_becomes_a_profile(self):
        real = az._place

        def place(src, dst, link):
            if dst.endswith("main"):
                raise OSError("disque plein")
            real(src, dst, link)
        with mock.patch.object(az, "_place", place), self.assertRaises(OSError):
            self.prepare()
        self.assertFalse((self.root / "shiny4" / "azahar1" / "user").exists())
        self.assertEqual(4, len(self.prepare()))

    def test_config_is_isolated_and_only_the_first_window_has_sound(self):
        dirs = self.prepare()
        for i, d in enumerate(dirs):
            values = az._ini_values((d / "user" / "config" / "qt-config.ini").read_text("utf-8").splitlines())
            self.assertEqual("false", values["[Data%20Storage]", "use_custom_storage"])
            self.assertEqual(("false", "false"), (values["[UI]", "saveStateWarning"], values["[UI]", "saveStateWarning\\default"]))
            self.assertEqual("true", values["[Debugging]", "enable_rpc_server"])
            self.assertEqual("true", values["[Debugging]", "instant_debug_log"])
            self.assertEqual("0" if i else None, values.get(("[Audio]", "volume")))

    def layout(self, option, height=380, custom=None, **more):
        rows = "".join(f"{k}={v}\n" for k, v in more.items())
        self.put("config/qt-config.ini", INI.replace("layout_option=4\n", f"layout_option={option}\n{rows}").encode())
        if custom:
            self.put("config/custom/0004000000055D00.ini", custom.encode())
        d = self.prepare(height=height)[1] / "user" / "config"
        values = az._ini_values((d / "qt-config.ini").read_text("utf-8").splitlines())
        shown = tuple(values.get(("[Layout]", k)) for k in ("layout_option", "large_screen_proportion", "small_screen_position", "layouts_to_cycle"))
        path = d / "custom" / "0004000000055D00.ini"
        return shown, shiny4.DS["ctr"], shiny4.S["swap"], path.read_text("utf-8") if path.exists() else None

    def test_the_layout_fits_the_grid_and_remembers_the_player_choice(self):
        self.addCleanup(shiny4.DS.__setitem__, "ctr", shiny4.DS["ctr"])
        self.assertEqual((("2", "2", "7", "2, 0"), (400, 360), True, None), self.layout(0))
        self.assertEqual((("2", "3", "7", "2, 3"), (400, 320), True, None), self.layout(3, 340))
        self.assertEqual((("2", "4", "7", "2, 6"), (400, 300), True, None), self.layout(6, 200))
        self.assertEqual((("2", "2", "7", "2, 0"), (400, 360), True, None), self.layout(4))
        self.assertEqual((("1", None, None, None), (400, 240), False, None), self.layout(1))
        self.assertEqual((("2", "4", "2", None), (480, 240), False, None),
                         self.layout(2, large_screen_proportion=4, small_screen_position=2))

    def test_a_layout_chosen_for_this_game_only_is_respected(self):
        self.addCleanup(shiny4.DS.__setitem__, "ctr", shiny4.DS["ctr"])
        custom = "[Layout]\nlayout_option\\use_global=false\nlayout_option\\default=false\nlayout_option=5\nscreen_gap\\use_global=false\nscreen_gap=3\n"
        shown, _, swap, text = self.layout(0, custom=custom)
        self.assertEqual((("2", "2", "7", "2, 5"), True), (shown, swap))
        self.assertIn("layout_option\\use_global=true", text)
        self.assertIn("screen_gap\\use_global=false", text)

    def test_player_keys_and_pad_bindings(self):
        self.prepare()
        keys = shiny4.KEYS
        self.assertEqual((74, 0x28, 81, 90), (keys["A"], keys["Down"], keys["Left"], keys["Up"]))
        self.assertEqual((90, 77, 71), (keys["X"], keys["Start"], keys["DDown"]))
        for name in ("B", "Right", "DUp"):
            self.assertNotIn(name, keys)

    def test_the_pad_moves_the_cross_and_the_stick_apart(self):
        shiny4.S["engine"] = "azahar"
        shiny4.KEYS.clear()
        shiny4.KEYS.update({"DUp": 1, "Up": 2, "A": 3})
        pad = types.SimpleNamespace(b=0x2001, lx=20000, ly=0)
        self.assertEqual({1, 3}, shiny4.pad_keys(pad))
        pad.b, pad.ly = 0, 20000
        self.assertEqual({2}, shiny4.pad_keys(pad))
        shiny4.S["engine"] = "melonds"
        pad.b, pad.ly = 1, 0
        self.assertEqual({2}, shiny4.pad_keys(pad))


class RoomTests(AzaharCase):
    def short(self, disk, ram, running=0):
        with mock.patch.object(az.shutil, "disk_usage", return_value=types.SimpleNamespace(free=disk)), \
                mock.patch.object(az, "free_ram", return_value=ram):
            return az.shortage(str(self.root), str(self.home), TID, 1000, running)

    def test_clear_messages(self):
        self.assertIsNone(self.short(1 << 40, 1 << 40))
        self.assertIn("espace disque", self.short(1 << 20, 1 << 40))
        self.assertIn("mémoire", self.short(1 << 40, 1 << 30))
        self.assertIsNone(self.short(1 << 40, az.WINDOW_RAM * 3, az.WINDOW_RAM))

    def test_the_game_in_progress_is_left_alone(self):
        proc = Proc(5)
        for name, value in (("IS_WIN", True), ("CURRENT_ENGINE_KEY", "azahar"), ("CURRENT_ROM_PATH", str(self.rom)),
                            ("CURRENT_EMULATOR_PROC", proc), ("AZAHAR_DIR", str(self.home)), ("_ctr_title_id", lambda r: TID),
                            ("_shiny4_supported", lambda *a: True), ("_process_ram", lambda p: 0)):
            self.set(name, value)
        stop = self.set("_stop_emulator", mock.Mock())
        save = self.set("send_save_state_hotkey", mock.Mock())
        with mock.patch.object(az, "shortage", return_value="Pas assez de mémoire"):
            self.assertEqual({"ok": False, "error": "Pas assez de mémoire"}, app._shiny4_start())
        stop.assert_not_called()
        save.assert_not_called()


class AvailabilityTests(AzaharCase):
    def test_only_the_known_version_is_offered(self):
        self.set("AZAHAR_DIR", str(self.home))
        self.set("_AZAHAR_2126_2_SHA256", SHA)
        with mock.patch.object(app.rom_finder, "identify", lambda rom: ("azahar", "POKEMON X")):
            self.assertTrue(app._shiny4_supported("azahar", str(self.rom)))
            self.put("config/qt-config.ini", INI.replace("use_custom_storage=false", "use_custom_storage=true").encode())
            self.assertFalse(app._shiny4_supported("azahar", str(self.rom)))
            self.put("config/qt-config.ini", INI.encode())
            self.exe.write_bytes(EXE + b"!")
            self.assertFalse(app._shiny4_supported("azahar", str(self.rom)))
            self.exe.unlink()
            self.assertFalse(app._shiny4_supported("azahar", str(self.rom)))

    def test_every_3ds_game_has_its_luck_table(self):
        self.assertEqual({g["key"] for g in azahar_reader.GAMES.values()}, set(az.RNG))


class PortTests(unittest.TestCase):
    def process(self, code):
        memory = {"code": bytearray(code)}

        def read(at, size):
            self.assertEqual(0x140000000 + az.LISTEN_RVA, at)
            return bytes(memory["code"][:size])

        def write(at, data):
            memory["code"][:len(data)] = data
        return memory, mock.patch.object(az, "_process", return_value=(read, write, 0x140000000))

    def test_only_the_port_and_the_address_change(self):
        memory, patch = self.process(az.LISTEN_CODE)
        with patch:
            az.set_port(1, 0xC123)
        got = bytes(memory["code"])
        self.assertEqual([2, 3, 29, 32], [i for i, (a, b) in enumerate(zip(az.LISTEN_CODE, got)) if a != b])
        self.assertEqual((0xC123, b"\x7f\0\0\x01"), (struct.unpack_from("<H", got, 2)[0], got[29:33]))

    def test_unknown_code_is_never_written(self):
        memory, patch = self.process(b"\x90" * len(az.LISTEN_CODE))
        with patch, self.assertRaises(OSError):
            az.set_port(1, 50000)
        self.assertEqual(b"\x90" * len(az.LISTEN_CODE), bytes(memory["code"]))

    def test_ports_are_free_and_distinct(self):
        ports = az.free_ports()
        self.assertEqual(4, len(set(ports) - {azahar_reader.RPC_PORT}))

    @unittest.skipUnless(ON_WINDOWS, "Windows")
    def test_a_real_process_that_is_not_azahar_is_refused(self):
        p = subprocess.Popen([sys.executable, "-c", "import sys; sys.stdin.read()"], stdin=subprocess.PIPE)
        self.addCleanup(lambda: (p.stdin.close(), p.wait()))
        with self.assertRaises(OSError):
            az.set_port(p._handle, 50000)


class FakeRpc:
    def __init__(self, memory):
        self.memory = memory

    def read(self, at, size):
        return self.memory.get(at, bytes(size))[:size]

    def write(self, at, data):
        self.memory[at] = bytes(data)
        return True


class LoadTests(AzaharCase):
    def run_load(self, answers):
        dirs = self.prepare()
        presses = []

        def press(hwnd, vk, up):
            if not up:
                presses.append(hwnd)
                text = answers(hwnd, presses.count(hwnd))
                log = dirs[hwnd - 1] / "user" / "log" / "azahar_log.txt"
                log.parent.mkdir(exist_ok=True)
                with open(log, "ab") as f:
                    f.write(text)
        clock = [1000.0]
        logs = []
        with mock.patch.object(shiny4, "_fake_activate"), mock.patch.object(shiny4, "_post_top", press), \
                mock.patch.object(az, "reseed", return_value=True) as reseed, \
                mock.patch.object(az.time, "time", lambda: clock[0]), \
                mock.patch.object(az.time, "sleep", lambda s: clock.__setitem__(0, clock[0] + s)):
            ok = az.load([str(d) for d in dirs], [1, 2, 3, 4], [5, 6, 7, 8], [11, 12, 13, 14], lambda: True, logs.append)
        self.assertEqual(0.0, azahar_reader.PAUSE["until"])
        self.assertTrue(all(c.args[1] == c.args[0] + 6 for c in reseed.call_args_list))
        return ok, presses, [c.args[0] for c in reseed.call_args_list], logs

    def test_each_window_loads_once_then_gets_its_luck(self):
        ok, presses, seeded, logs = self.run_load(lambda h, n: b"Begin load\nLoad completed\n")
        self.assertEqual((True, [1, 2, 3, 4], [5, 6, 7, 8], []), (ok, presses, seeded, logs))

    def test_only_the_window_that_missed_the_key_is_asked_again(self):
        ok, presses, _, _ = self.run_load(lambda h, n: b"" if h == 3 and n == 1 else b"Begin load\nLoad completed\n")
        self.assertEqual((True, [1, 2, 3, 4, 3]), (ok, presses))

    def test_a_window_that_never_loads_is_logged_and_not_reseeded(self):
        ok, _, seeded, logs = self.run_load(lambda h, n: b"" if h == 2 else b"Begin load\nLoad completed\n")
        self.assertEqual((False, [5, 7, 8]), (ok, seeded))
        self.assertIn("[2]", logs[0])

    def reseeded(self, memory, key="POKEMON X", rpc=None, write=None):
        reader = types.SimpleNamespace(rpc=rpc or FakeRpc(memory), game={"key": key}, detect=lambda: key, close=lambda: None)
        with mock.patch.object(az.azahar_reader, "AzaharReader", lambda port, pid: reader), \
                mock.patch.object(az, "_host_write", lambda reader, at: write), mock.patch.object(az.time, "sleep"):
            return az.reseed(1, 9)

    def gen7(self, key, moving=True):
        table, index, _ = az.RNG[key]
        memory = {table: os.urandom(az.RNG_STATE), index: struct.pack("<I", 180)}
        rpc = FakeRpc(memory)
        rpc.write = lambda at, data: True
        count = [600]

        def read(at, size):
            if at == index and moving and memory[index] != struct.pack("<I", 624):
                count[0] = (count[0] + 12) % 624
                return struct.pack("<I", count[0])
            return memory.get(at, bytes(size))[:size]
        rpc.read = read
        return memory, rpc, table, index

    def test_the_gen7_generator_is_where_it_was_measured(self):
        self.assertEqual((0x330D35CC, 0x330D3F8C, None), az.RNG["POKEMON US"])
        self.assertEqual((0x33195B7C, 0x3319653C, None), az.RNG["POKEMON M"])
        for table, index, _ in az.RNG.values():
            self.assertEqual(az.RNG_STATE, index - table if index > table else az.RNG_STATE)

    def test_luck_reaches_the_gen7_memory_that_azahar_refuses_to_write(self):
        for key in ("POKEMON S", "POKEMON UM"):
            memory, rpc, table, index = self.gen7(key)
            old = memory[table]
            self.assertTrue(self.reseeded(memory, key, rpc, lambda at, data, m=memory: m.__setitem__(at, bytes(data)) or True))
            self.assertEqual(struct.pack("<I", 624), memory[index])
            self.assertNotEqual(old, memory[table])

    def test_gen7_luck_is_not_written_when_the_index_does_not_move(self):
        memory, rpc, _, _ = self.gen7("POKEMON US", moving=False)
        before = dict(memory)
        self.assertFalse(self.reseeded(memory, "POKEMON US", rpc, lambda at, data: memory.__setitem__(at, bytes(data)) or True))
        self.assertEqual(before, memory)

    def test_luck_that_did_not_change_is_reported(self):
        for write in (None, lambda at, data: False):
            memory, rpc, _, _ = self.gen7("POKEMON US")
            self.assertFalse(self.reseeded(memory, "POKEMON US", rpc, write))

    def test_the_host_memory_is_used_only_when_it_matches_the_game(self):
        table, seen = 0x330D35CC, os.urandom(64)
        for zones, expected in (([0x1000, 0x9000], 0x9040), ([0x1000], None)):
            written = []
            host = types.SimpleNamespace(read=lambda at, size: seen if at == 0x9040 + 0x30D35CC else bytes(size),
                                         write=lambda at, data: written.append(at) or True)
            reader = types.SimpleNamespace(pid=9, host=None, rpc=types.SimpleNamespace(read=lambda at, size: seen))
            with mock.patch.object(az.azahar_reader, "HostMem", lambda pid: host), \
                    mock.patch.object(az.azahar_reader, "ram_zones", lambda host, z=zones: z), mock.patch.object(az.time, "sleep"):
                write = az._host_write(reader, table)
            if expected:
                self.assertTrue(write(table + 4, b"x"))
                self.assertEqual([expected + 0x30D35D0], written)
            else:
                self.assertIsNone(write)

    def test_luck_is_written_only_where_a_generator_is(self):
        table, index, tiny = az.RNG["POKEMON X"]
        good = {table: os.urandom(az.RNG_STATE), index: struct.pack("<I", 17), tiny: bytes(16)}
        old = dict(good)
        self.assertTrue(self.reseeded(good))
        self.assertEqual((struct.pack("<I", 624), az.RNG_STATE), (good[index], len(good[table])))
        self.assertTrue(all(good[k] != old[k] for k in old))
        for bad in ({table: bytes(az.RNG_STATE), index: struct.pack("<I", 17)}, {table: os.urandom(az.RNG_STATE), index: struct.pack("<I", 5000)}, {}):
            before = dict(bad)
            self.assertFalse(self.reseeded(bad))
            self.assertEqual(before, bad)


class HuntTests(AzaharCase):
    def test_each_window_is_read_through_its_port(self):
        self.hunt()
        asked = []

        def read(pid, port):
            asked.append((pid, port))
            mon = {"species": 25, "level": 5, "pid": pid, "shiny": pid == 13}
            return [dict(mon, shiny=False)], [mon], True
        with mock.patch.object(az, "read", read):
            got = [app._shiny4_read_azahar(11 + i) for i in range(4)]
        self.assertEqual([(11, 50001), (12, 50002), (13, 50003), (14, 50004)], asked)
        self.assertEqual([False, False, True, False], [g["foes"][0]["shiny"] for g in got])
        with mock.patch.object(az, "read", return_value=None):
            self.assertIsNone(app._shiny4_read_azahar(11))

    def test_the_kept_window_keeps_its_port_and_its_folder(self):
        dirs = self.hunt()
        self.assertEqual(50001, app._azahar_port())
        with mock.patch.object(shiny4, "_kill"):
            kept = shiny4.promote(2)
        self.assertEqual((50003, 50003), (kept["port"], app._azahar_port()))
        self.assertEqual(str(dirs[2] / "user"), app._azahar_user())
        shiny4.forget_kept()
        self.assertEqual((45987, str(self.home / "user")), (app._azahar_port(), app._azahar_user()))

    def keep(self, i):
        self.set("_SPEED_TARGET", {"pid": None, "addr": None, "fmt": None, "base": None, "pm": None})
        for name in ("_write_emulator_pid_file", "_shiny4_unmute", "resize_embedded_canvas", "_set_emulator_priority",
                     "_shiny4_restore_layout", "_shiny4_flash", "_shiny4_sync_loop"):
            self.set(name, mock.Mock())
        for name, value in (("OWN_HWND", None), ("STATE", None), ("CURRENT_EMULATOR_PROC", None), ("CURRENT_CANVAS_HWND", None),
                            ("CURRENT_SPEED", 1), ("CURRENT_ROM_PATH", str(self.rom))):
            self.set(name, value)
        with mock.patch.object(shiny4, "_kill"), mock.patch.object(shiny4, "unclip"):
            self.assertTrue(app._shiny4_promote_locked(i))
        app._shiny4_restore_layout.assert_not_called()
        return shiny4.kept()

    def test_saves_of_the_kept_window_reach_the_player_with_a_backup(self):
        dirs = self.hunt()
        main, mine = dirs[1] / "user" / SAVE, self.home / "user" / SAVE
        kept = self.keep(1)
        app._shiny4_sync_once(kept)
        self.assertEqual(SAVE.encode(), mine.read_bytes())
        main.write_bytes(b"nouvelle partie")
        os.utime(main, (2_000_000_000, 2_000_000_000))
        app._shiny4_sync_once(kept)
        self.assertEqual(b"nouvelle partie", mine.read_bytes())
        self.assertEqual(SAVE.encode(), Path(str(mine) + ".avant_shiny4_garde").read_bytes())
        self.assertEqual(str(self.state), kept["pairs"][1][1])

    def test_the_game_window_follows_a_restarted_first_window(self):
        self.hunt()
        self.set("CURRENT_EMULATOR_PROC", Proc(5))
        app._shiny4_first_window()
        self.assertIs(shiny4.S["procs"][0], app.CURRENT_EMULATOR_PROC)
        shiny4.S.update(active=False, procs=[Proc(6)])
        app._shiny4_first_window()
        self.assertEqual(11, app.CURRENT_EMULATOR_PROC.pid)

    def test_the_layout_key_is_not_shared_with_another_shortcut(self):
        busy = INI + "Shortcuts\\Main%20Window\\Decrease%20Speed%20Limit\\KeySeq=F10\n"
        self.put("config/qt-config.ini", busy.encode())
        values = az._ini_values((self.prepare()[1] / "user/config/qt-config.ini").read_text("utf-8").splitlines())
        keys = [v for (_, k), v in values.items() if k.endswith("KeySeq")]
        self.assertEqual(len(keys), len(set(keys)))

    def test_the_kept_window_gets_the_player_layout_back(self):
        for swap, keys in ((True, [(3, False), (3, True)]), (False, [])):
            self.hunt()
            shiny4.S["swap"] = swap
            posted = []
            with mock.patch.object(shiny4, "_fake_activate"), mock.patch.object(app.time, "sleep"), \
                    mock.patch.object(shiny4, "_post_top", lambda h, vk, up: posted.append((h, up))):
                self.keep(2)
            self.assertEqual(keys, posted)

    def test_a_save_made_during_the_hunt_is_not_lost(self):
        dirs = self.hunt()
        (dirs[1] / "user" / SAVE).write_bytes(b"sauve pendant la chasse")
        app._shiny4_sync_once(self.keep(1))
        self.assertEqual(b"sauve pendant la chasse", (self.home / "user" / SAVE).read_bytes())

    def test_a_save_being_written_is_not_copied(self):
        dirs = self.hunt()
        main = dirs[1] / "user" / SAVE
        kept = self.keep(1)
        main.write_bytes(b"moitie")
        os.utime(main, (2_000_000_000, 2_000_000_000))
        real = app.shutil.copyfile

        def copy(src, dst, **kw):
            real(src, dst, **kw)
            if dst.endswith(".part"):
                os.utime(src, (2_000_000_009, 2_000_000_009))
        with mock.patch.object(app.shutil, "copyfile", copy):
            app._shiny4_sync_once(kept)
        self.assertEqual(SAVE.encode(), (self.home / "user" / SAVE).read_bytes())
        app._shiny4_sync_once(kept)
        self.assertEqual(b"moitie", (self.home / "user" / SAVE).read_bytes())

    def test_first_save_of_a_new_game_reaches_the_player(self):
        (self.home / "user" / SAVE).unlink()
        dirs = self.hunt()
        kept = self.keep(3)
        path = dirs[3] / "user" / SAVE
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"premiere")
        app._shiny4_sync_once(kept)
        self.assertEqual(b"premiere", (self.home / "user" / SAVE).read_bytes())

    def test_chat_typing_blocks_the_four_windows(self):
        self.hunt()
        self.set("CURRENT_EMULATOR_PROC", shiny4.S["procs"][0])
        self.set("_SOCIAL_GAME_LAYOUT", None)
        self.set("IS_WIN", True)
        self.set("resize_embedded_canvas", mock.Mock())
        self.set("_restore_melonds_inputs", mock.Mock())
        self.set("_restore_azahar_inputs", mock.Mock())
        block = self.set("_block_azahar_inputs", mock.Mock(return_value=True))
        app.set_social_game_layout((0.3, False))
        self.assertEqual([11, 12, 13, 14], [c.args[0].pid for c in block.call_args_list])
        app.set_social_game_layout(None)
        app._restore_azahar_inputs.assert_called_once()

    def test_speed_reaches_the_four_windows(self):
        self.hunt()
        self.set("X4_SPEED", {})
        asked, written = [], []
        self.set("_find_azahar_speed_target", lambda pm: asked.append(pm.pid) or (pm.pid, "<d", 100.0))
        self.set("_find_speed_target", mock.Mock())
        self.set("_write_speed", lambda t, s: written.append((t["pid"], t["base"], s)))

        class Pm:
            def open_process_from_id(self, pid):
                self.pid = pid
        with mock.patch.dict(sys.modules, pymem=types.SimpleNamespace(Pymem=Pm)):
            self.assertTrue(app._x4_speed_write(5))
        self.assertEqual([11, 12, 13, 14], asked)
        self.assertEqual([(11 + i, 100.0, 5) for i in range(4)], written)
        app._find_speed_target.assert_not_called()


class BootTests(unittest.TestCase):
    def test_a_confirmed_load_is_not_repeated(self):
        saved = dict(shiny4.S)
        self.addCleanup(lambda: (shiny4.S.clear(), shiny4.S.update(saved)))
        for result, times in ((True, 1), (None, 2), (False, 2)):
            calls = []
            shiny4.S.update(active=True, gen=7, hwnds=[1], dirs=["d"], slots=[{}], loading=False, engine="azahar", loaded=None,
                            ready=lambda dirs: True, loader=lambda dirs, alive, r=result: calls.append(1) or r)
            with mock.patch.object(shiny4.time, "sleep"):
                shiny4._boot_then_load(7)
            self.assertEqual(times, len(calls), result)

    def boot(self, state, exit_code=None):
        saved = dict(shiny4.S)
        self.addCleanup(lambda: (shiny4.S.clear(), shiny4.S.update(saved)))
        clock, again, kills = [0.0], [], []

        def sleep(seconds):
            clock[0] += seconds

        def start(i):
            again.append((i, round(clock[0])))
            return Proc(200 + i)
        procs = [Proc(100 + i) for i in range(4)]
        procs[2].poll = lambda: exit_code
        shiny4.S.update(active=True, gen=7, procs=procs, hwnds=[1, 2, 3, 4], dirs=["d"] * 4, slots=[{}] * 4, loading=False, own=9,
                        engine="azahar", loaded=None, ready=None, start=start, pads={}, loader=lambda dirs, alive: True,
                        window_ready=lambda i: state(i, shiny4.S["procs"][i].pid, clock[0]))
        with mock.patch.multiple(shiny4, _tops=lambda pid: [pid * 10], _make_child=mock.Mock(), _u=mock.Mock(), tile=mock.Mock(),
                                 frame_pad=lambda h: (0, 0), _kill=lambda p: kills.append(p.pid), _log=mock.Mock()), \
                mock.patch.object(shiny4.time, "sleep", sleep), mock.patch.object(shiny4.time, "time", lambda: clock[0]):
            shiny4._boot_then_load(7)
        self.assertFalse(shiny4.S["booting"])
        return again, kills, [p.pid for p in shiny4.S["procs"]], shiny4.S["hwnds"], clock[0]

    def test_a_window_frozen_at_startup_is_started_again_alone(self):
        again, kills, pids, hwnds, _ = self.boot(lambda i, pid, now: now > 2 and (i != 2 or pid == 202))
        self.assertEqual([2], [i for i, _ in again])
        self.assertTrue(15 <= again[0][1] <= 20, again)
        self.assertEqual(([102], [100, 101, 202, 103], [1, 2, 2020, 4]), (kills, pids, hwnds))

    def test_a_window_that_stopped_at_startup_is_started_again_at_once(self):
        again, _, pids, _, _ = self.boot(lambda i, pid, now: i != 2 or pid == 202, exit_code=3)
        self.assertEqual(([(2, 0)], [100, 101, 202, 103]), (again, pids))

    def test_a_window_that_blocks_the_layout_is_closed_without_the_lock(self):
        saved = dict(shiny4.S)
        self.addCleanup(lambda: (shiny4.S.clear(), shiny4.S.update(saved)))
        shiny4.S.update(active=True, gen=7, procs=[Proc(1)], hwnds=[1], own=9, pads={}, start=mock.Mock(side_effect=OSError("non")))
        held, closed = threading.Event(), threading.Event()

        def layout():
            with shiny4.LOCK:
                held.set()
                closed.wait(3)
        blocked = threading.Thread(target=layout)
        blocked.start()
        held.wait(3)
        with mock.patch.object(shiny4, "_kill", lambda p: closed.set()), mock.patch.object(shiny4, "_log"), \
                mock.patch.object(shiny4, "_log_once"):
            began = shiny4.time.time()
            shiny4._restart(0, 7)
        blocked.join()
        self.assertLess(shiny4.time.time() - began, 2)

    def test_a_slow_start_is_left_alone(self):
        self.assertEqual([], self.boot(lambda i, pid, now: now > 40)[0])

    def test_a_window_that_never_starts_is_retried_once_only(self):
        again, _, _, _, now = self.boot(lambda i, pid, now: i != 2)
        self.assertEqual(1, len(again))
        self.assertLess(now, 70)


class LaunchTests(AzaharCase):
    def launch(self, spawned):
        started, killed = [], []
        order = self.order = []

        def popen(args, **kw):
            started.append((args, kw["cwd"]))
            return Proc(100 + len(started))
        with mock.patch.object(shiny4.subprocess, "Popen", popen), \
                mock.patch.object(shiny4.subprocess, "STARTUPINFO", mock.Mock, create=True), \
                mock.patch.object(shiny4, "stop"), mock.patch.object(shiny4, "_tops", lambda pid: [pid]), \
                mock.patch.object(shiny4, "_make_child"), mock.patch.object(shiny4, "_u", lambda: mock.Mock()), \
                mock.patch.object(shiny4, "frame_pad", lambda h: (0, 0)), \
                mock.patch.object(shiny4, "tile", lambda: order.append("tile")), \
                mock.patch.object(shiny4, "_kill", lambda p: killed.append(p.pid)), \
                mock.patch.object(threading, "Thread", lambda target, **k: order.append(target) or mock.Mock()):
            got = shiny4.launch(str(self.rom), 9, lambda: (0, 0, 800, 600), str(self.root), str(self.exe), str(self.state),
                                engine="azahar", ports=[1, 2, 3, 4], spawned=spawned,
                                prepared=lambda: az.prepare(str(self.root), str(self.exe), str(self.rom), str(self.state), TID, SHA))
        return got, started, killed

    def test_four_windows_from_four_folders(self):
        got, started, _ = self.launch(lambda p, i: None)
        self.assertEqual((True, None), got)
        self.assertLess(self.order.index(shiny4._boot_then_load), self.order.index("tile"))
        for i, (args, cwd) in enumerate(started):
            d = str(self.root / "shiny4" / f"azahar{i + 1}")
            self.assertEqual(([os.path.join(d, "azahar.exe"), str(self.rom)], d), (args, cwd))
        self.assertEqual(("ctr", [1, 2, 3, 4], "Azahar "), (shiny4.S["layout"], shiny4.S["ports"], shiny4.S["title"]))

    def test_a_refused_port_closes_what_was_started(self):
        def spawned(p, i):
            self.assertEqual(p.pid - 101, i)
            if p.pid == 102:
                raise OSError("Port d'Azahar introuvable")
        got, started, killed = self.launch(spawned)
        self.assertEqual(((False, "Port d'Azahar introuvable"), 2, [101, 102]), (got, len(started), killed))


if __name__ == "__main__":
    unittest.main()
