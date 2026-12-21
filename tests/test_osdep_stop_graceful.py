import ctypes
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import osdep

CHILD = r'''
import ctypes, sys
from ctypes import wintypes as w
u = ctypes.windll.user32
k = ctypes.windll.kernel32
WNDPROC = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
u.DefWindowProcW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u.DefWindowProcW.restype = ctypes.c_ssize_t
out, parent = sys.argv[1], int(sys.argv[2])
def proc(h, m, wp, lp):
    if m == 0x10:
        open(out, "w").write("closed")
        u.PostQuitMessage(7)
        return 0
    return u.DefWindowProcW(h, m, wp, lp)
cb = WNDPROC(proc)
class WC(ctypes.Structure):
    _fields_ = [("style", w.UINT), ("lpfnWndProc", WNDPROC), ("cbClsExtra", ctypes.c_int), ("cbWndExtra", ctypes.c_int),
                ("hInstance", w.HINSTANCE), ("hIcon", w.HICON), ("hCursor", w.HANDLE), ("hbrBackground", w.HBRUSH),
                ("lpszMenuName", w.LPCWSTR), ("lpszClassName", w.LPCWSTR)]
wc = WC()
wc.lpfnWndProc = cb
wc.lpszClassName = "PkStopTest"
k.GetModuleHandleW.restype = w.HINSTANCE
wc.hInstance = k.GetModuleHandleW(None)
u.RegisterClassW(ctypes.byref(wc))
u.CreateWindowExW.restype = w.HWND
u.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                              w.HWND, w.HMENU, w.HINSTANCE, w.LPVOID]
h = u.CreateWindowExW(4, "PkStopTest", "t", 0x40000000 if parent else 0, 0, 0, 10, 10, parent or None, None, wc.hInstance, None)
open(out + ".ready", "w").write(str(h))
msg = w.MSG()
while u.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
    u.TranslateMessage(ctypes.byref(msg))
    u.DispatchMessageW(ctypes.byref(msg))
sys.exit(msg.wParam)
'''


@unittest.skipUnless(sys.platform == "win32", "Windows")
class StopTreeGracefulTests(unittest.TestCase):
    def run_child(self, parent):
        tmp = Path(tempfile.mkdtemp())
        script, out = tmp / "child.py", tmp / "closed.txt"
        script.write_text(CHILD, encoding="utf-8")
        python = getattr(sys, "_base_executable", None) or sys.executable
        proc = subprocess.Popen([python, "-I", str(script), str(out), str(parent)])
        t0 = time.time()
        while not (tmp / "closed.txt.ready").exists() and time.time() - t0 < 10:
            time.sleep(0.05)
        try:
            osdep.stop_tree(proc, timeout=5)
        finally:
            if proc.poll() is None:
                proc.kill()
        return proc.returncode, out.exists()

    def test_top_level_window_gets_wm_close(self):
        self.assertEqual(self.run_child(0), (7, True))

    def test_embedded_child_window_gets_wm_close(self):
        u = ctypes.windll.user32
        u.CreateWindowExW.restype = ctypes.c_void_p
        u.CreateWindowExW.argtypes = [ctypes.c_uint32, ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_uint32, ctypes.c_int,
                                      ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p,
                                      ctypes.c_void_p, ctypes.c_void_p]
        u.DestroyWindow.argtypes = [ctypes.c_void_p]
        parent = u.CreateWindowExW(0, "STATIC", "p", 0, 0, 0, 10, 10, None, None, None, None)
        self.assertTrue(parent)
        try:
            self.assertEqual(self.run_child(parent), (7, True))
        finally:
            u.DestroyWindow(parent)


if __name__ == "__main__":
    unittest.main()
