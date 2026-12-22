import ctypes
import os
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import azahar_reader
import osdep


@unittest.skipUnless(osdep.IS_WIN, "Windows")
class RamZoneTests(unittest.TestCase):
    def test_gen7_memory_is_located_without_searching_the_whole_process(self):
        kernel = ctypes.WinDLL("kernel32")
        kernel.VirtualAlloc.restype = ctypes.c_void_p
        kernel.VirtualAlloc.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_ulong, ctypes.c_ulong]
        kernel.VirtualFree.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_ulong]
        zone = kernel.VirtualAlloc(None, 0x10001000, 0x3000, 4)
        self.addCleanup(kernel.VirtualFree, zone, 0, 0x8000)
        reader = azahar_reader.AzaharReader(pid=os.getpid())
        self.addCleanup(reader.close)
        reader.game = {"party": 0x33F7FA44}
        delta = zone + 0x40 - 0x30000000
        ctypes.memmove(reader.game["party"] + delta, bytes(range(256)), 256)
        ctypes.memmove(0x33015210 + delta, b"money", 5)
        reader.host = azahar_reader.HostMem(os.getpid())
        reader.host.find = self.fail
        reader.rpc.close()
        reader.rpc = SimpleNamespace(read=lambda at, size: ctypes.string_at(at + delta, size), close=lambda: None)
        self.assertEqual(reader._delta(0x33015210), delta)
        self.assertEqual(reader.host_delta, {0x30000000: delta})


if __name__ == "__main__":
    unittest.main()
