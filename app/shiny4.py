import ctypes
import ctypes.wintypes as W
import os
import random
import shutil
import subprocess
import threading
import time

N = 4
GAP = 0
MENU = 25
LAYOUTS = ("Natural", "Vertical", "Horizontal", "Hybrid")
DS = {1: (256, 384), 2: (512, 192), "gba": (240, 160), "gb": (160, 144), "ctr": (400, 480)}
GRIDS = ((2, 2),)
STAGGER = (0.5, 1.2)
DEFAULT_KEYS = {"A": 0x58, "B": 0x5A, "X": 0x53, "Y": 0x41, "L": 0x51, "R": 0x57, "Start": 0x0D, "Select": 0x08,
                "Left": 0x25, "Up": 0x26, "Right": 0x27, "Down": 0x28}
KEYS = dict(DEFAULT_KEYS)
QT_SPECIAL = {0x01000000: 0x1B, 0x01000001: 0x09, 0x01000003: 0x08, 0x01000004: 0x0D, 0x01000005: 0x0D,
              0x01000006: 0x2D, 0x01000007: 0x2E, 0x01000010: 0x24, 0x01000011: 0x23, 0x01000012: 0x25,
              0x01000013: 0x26, 0x01000014: 0x27, 0x01000015: 0x28, 0x01000016: 0x21, 0x01000017: 0x22,
              0x01000020: 0x10, 0x01000021: 0x11, 0x01000023: 0x12}
VK_F1, VK_SHIFT = 0x70, 0x10
PAD_MAP = ((0x2000, "A"), (0x1000, "B"), (0x8000, "X"), (0x4000, "Y"), (0x0100, "L"), (0x0200, "R"),
           (0x0010, "Start"), (0x0020, "Select"), (0x0001, "Up"), (0x0002, "Down"), (0x0004, "Left"), (0x0008, "Right"))
STICK = 16000
JITTER = 0.0
START_PATIENCE = 15

AFTER_LOAD = None
LOCK = threading.RLock()
S = {"active": False, "procs": [], "hwnds": [], "dirs": [], "rom": None, "stem": None, "own": None,
     "geom": None, "slots": [], "found": None, "gen": 0, "loading": False, "focus": None, "layout": 1,
     "kept": None}


def _u():
    u = ctypes.windll.user32
    u.GetForegroundWindow.restype = ctypes.c_void_p
    u.GetAncestor.restype = ctypes.c_void_p
    u.GetAncestor.argtypes = [ctypes.c_void_p, ctypes.c_uint]
    u.GetFocus.restype = ctypes.c_void_p
    return u


def active():
    return S["active"]


def kept():
    return S["kept"]


def _dpi(hwnd):
    try:
        return max(ctypes.windll.user32.GetDpiForWindow(hwnd), 96) / 96.0
    except Exception:
        return 1.0


def plan(w, h, f, layouts=(1, 2)):
    best = None
    mb = MENU * f
    for lay in layouts:
        w0, h0 = DS[lay][0] * f, DS[lay][1] * f
        for c, r in GRIDS:
            cw = (w - (c - 1) * GAP) / c
            ch = (h - (r - 1) * GAP) / r - mb
            sc = min(cw / w0, ch / h0)
            if best is None or sc > best[0] * (1.15 if lay == 2 else 1.0) + 1e-6:
                best = (sc, lay, c, r)
    return best


def _force(lines, section, key, value):
    sec = next((i for i, l in enumerate(lines) if l.strip() == section), None)
    if sec is None:
        if lines and not lines[-1].endswith("\n"):
            lines[-1] += "\n"
        lines += ["\n", section + "\n", f"{key} = {value}\n"]
        return
    end = next((i for i in range(sec + 1, len(lines)) if lines[i].strip().startswith("[")), len(lines))
    pos = next((i for i in range(sec + 1, end)
                if "=" in lines[i] and lines[i].split("=", 1)[0].strip() == key), None)
    if pos is None:
        lines.insert(sec + 1, f"{key} = {value}\n")
    else:
        lines[pos] = f"{key} = {value}\n"


def _force_top(lines, key, value):
    first = next((i for i, l in enumerate(lines) if l.strip().startswith("[")), len(lines))
    pos = next((i for i in range(first) if "=" in lines[i] and lines[i].split("=", 1)[0].strip() == key), None)
    if pos is None:
        lines.insert(first, f"{key} = {value}\n")
    else:
        lines[pos] = f"{key} = {value}\n"


def _place_exe(src, dst):
    if os.path.isfile(dst) and os.path.getsize(dst) == os.path.getsize(src):
        return
    try:
        if os.path.exists(dst):
            os.remove(dst)
        os.link(src, dst)
    except OSError:
        shutil.copyfile(src, dst)


def _qt_to_vk(code):
    if 0x30 <= code <= 0x39 or 0x41 <= code <= 0x5A or code == 0x20:
        return code
    if 0x01000030 <= code <= 0x0100003B:
        return 0x70 + code - 0x01000030
    return QT_SPECIAL.get(code)


def keyboard_map(lines, section="[Instance0.Keyboard]", prefix=""):
    keys, inside = dict(DEFAULT_KEYS), False
    for line in lines:
        t = line.strip()
        if t.startswith("["):
            inside = t == section
        elif inside and "=" in t:
            name, _, val = (x.strip() for x in t.partition("="))
            name = name[len(prefix):] if name.startswith(prefix) else ""
            if name in keys:
                try:
                    vk = _qt_to_vk(int(val))
                except ValueError:
                    vk = None
                if vk:
                    keys[name] = vk
    return keys


def prepare(root, exe, rom, state, layout=1, mute_others=True):
    stem = os.path.splitext(os.path.basename(rom))[0]
    sav = os.path.splitext(rom)[0] + ".sav"
    try:
        with open(os.path.join(os.path.dirname(exe), "melonDS.toml"), "r", encoding="utf-8") as f:
            base = f.readlines()
    except OSError:
        base = []
    KEYS.clear()
    KEYS.update(keyboard_map(base))
    _log("touches recopiées : " + " ".join(f"{k}={v:#x}" for k, v in KEYS.items()))
    dirs = []
    for i in range(N):
        d = os.path.join(root, "shiny4", str(i + 1))
        os.makedirs(d, exist_ok=True)
        _place_exe(exe, os.path.join(d, "melonDS.exe"))
        lines = list(base)
        p = d.replace("\\", "/")
        _force(lines, "[Instance0]", "SaveFilePath", f'"{p}"')
        _force(lines, "[Instance0]", "SavestatePath", f'"{p}"')
        _force(lines, "[Instance0.Audio]", "Volume", "0" if i and mute_others else "256")
        _force(lines, "[Instance0.Window0]", "ShowOSD", "false")
        _force(lines, "[Instance0.Window0]", "ScreenLayout", str(layout))
        _force(lines, "[Instance0.Window0]", "ScreenGap", "0")
        _force(lines, "[Instance0.Window0]", "ScreenSizing", "0")
        _force(lines, "[Instance0.Window0]", "ScreenRotation", "0")
        _force(lines, "[Instance0.Window0]", "IntegerScaling", "false")
        _force_top(lines, "PauseLostFocus", "false")
        _force(lines, "[Savestate]", "RelocSRAM", "false")
        with open(os.path.join(d, "melonDS.toml"), "w", encoding="utf-8") as f:
            f.writelines(lines)
        for ext in (".sav", ".ml1"):
            dst = os.path.join(d, stem + ext)
            if os.path.isfile(dst):
                os.remove(dst)
        if os.path.isfile(sav):
            shutil.copyfile(sav, os.path.join(d, stem + ".sav"))
        if state and os.path.isfile(state):
            shutil.copyfile(state, os.path.join(d, stem + ".ml1"))
        dirs.append(d)
    return stem, dirs


def _read_lines(path):
    try:
        with open(path, "r", encoding="utf-8") as f:
            return f.readlines()
    except OSError:
        return []


def prepare_mgba(root, exe, rom, state, script, mute_others=True):
    stem = os.path.splitext(os.path.basename(rom))[0]
    home = os.path.dirname(exe)
    if not os.path.isfile(os.path.join(home, "portable.ini")):
        home = os.path.join(os.environ.get("APPDATA") or "", "mGBA")
    base = _read_lines(os.path.join(home, "config.ini"))
    KEYS.clear()
    KEYS.update({k: v for k, v in keyboard_map(["[gba.input.QT_K]", "keyL=65", "keyR=83"] + base, "[gba.input.QT_K]", "key").items() if k not in ("X", "Y")})
    with open(script, encoding="utf-8") as f:
        bridge = f.read()
    dirs = []
    for i in range(N):
        d = os.path.join(root, "shiny4", f"mgba{i + 1}")
        os.makedirs(d, exist_ok=True)
        p = d.replace("\\", "/")
        _place_exe(exe, os.path.join(d, "mGBA.exe"))
        lines = list(base)
        for key, value in (("savegamePath", p), ("savestatePath", p), ("screenshotPath", p), ("cheatsPath", p),
                           ("autosave", "0"), ("autoload", "0"), ("cheatAutosave", "0"), ("pauseOnFocusLost", "0"),
                           ("pauseOnMinimize", "0"), ("muteOnFocusLost", "0"), ("muteOnMinimize", "0"), ("fullscreen", "0"),
                           ("showLibrary", "0"), ("updateAutoCheck", "0"), ("dynamicTitle", "1"),
                           ("audioSync", "1"), ("videoSync", "0"), ("fpsTarget", "60"), ("rewindEnable", "0")):
            _force(lines, "[ports.qt]", key, value)
        if i and mute_others:
            _force(lines, "[ports.qt]", "mute", "1")
        with open(os.path.join(d, "config.ini"), "w", encoding="utf-8") as f:
            f.writelines(lines)
        open(os.path.join(d, "portable.ini"), "w").close()
        with open(os.path.join(d, "pont.lua"), "w", encoding="utf-8", newline="") as f:
            f.write(bridge.replace("C:/pkmn/", p + "/"))
        for name in os.listdir(d):
            if name.lower().endswith((".sav", ".ss1", ".cheats", ".txt", ".json", ".lock")):
                os.remove(os.path.join(d, name))
        for src, ext in ((os.path.splitext(rom)[0] + ".sav", ".sav"), (state, ".ss1"), (os.path.splitext(rom)[0] + ".cheats", ".cheats")):
            if src and os.path.isfile(src):
                shutil.copyfile(src, os.path.join(d, stem + ext))
        dirs.append(d)
    return stem, dirs


def _tops(pid):
    u = _u()
    out = []
    cb_t = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(h, _):
        q = W.DWORD()
        u.GetWindowThreadProcessId(h, ctypes.byref(q))
        if q.value == pid and u.IsWindowVisible(h):
            n = u.GetWindowTextLengthW(h)
            b = ctypes.create_unicode_buffer(n + 1)
            u.GetWindowTextW(h, b, n + 1)
            if S.get("title", "melonDS") in b.value:
                out.append(h)
        return True
    u.EnumWindows(cb_t(cb), 0)
    return out


def _all_windows(hwnd):
    u = _u()
    out = [hwnd]
    cb_t = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(h, _):
        out.append(h)
        return True
    u.EnumChildWindows(hwnd, cb_t(cb), 0)
    return out


def _make_child(hwnd, parent):
    u = _u()
    style = u.GetWindowLongW(hwnd, -16) & 0xFFFFFFFF
    style &= ~(0x80000000 | 0x00C00000 | 0x00040000 | 0x00080000 | 0x00020000 | 0x00010000)
    style |= 0x40000000
    u.SetWindowLongW(hwnd, -16, ctypes.c_int32(style).value)
    u.SetParent(hwnd, parent)


def _window_of(p, limit=25):
    end = time.time() + limit
    while time.time() < end and p.poll() is None:
        t = _tops(p.pid)
        if t:
            return t[0]
        time.sleep(0.2)
    return None


def _restart(i, g):
    procs, start, own = list(S["procs"]), S["start"], S["own"]
    if S["gen"] != g or i >= len(procs):
        return
    _log(f"la fenêtre {i + 1} ne démarre pas : elle est relancée")
    _kill(procs[i])
    p = None
    try:
        p = start(i)
        h = _window_of(p)
    except OSError as e:
        _log_once("relance", e)
        h = None
    if not h:
        if p:
            _kill(p)
        return
    pad = frame_pad(h)
    _make_child(h, own)
    _u().ShowWindow(h, 4)
    with LOCK:
        if S["gen"] == g:
            S["pads"][h] = pad
            S["procs"] = [p if j == i else x for j, x in enumerate(S["procs"])]
            S["hwnds"] = [h if j == i else x for j, x in enumerate(S["hwnds"])]
            p = None
    if p:
        _kill(p)
    else:
        tile()


def _wait_windows(g, end):
    ok, first, tried = [False] * N, None, set()
    while time.time() < end and S["gen"] == g and not all(ok):
        for i, proc in enumerate(list(S["procs"])):
            ok[i] = ok[i] or S["window_ready"](i)
            if ok[i]:
                first = first or time.time()
            elif i not in tried and (proc.poll() is not None or first and time.time() - first > START_PATIENCE):
                tried.add(i)
                _restart(i, g)
        time.sleep(0.2)


def launch(rom, own_hwnd, geom, root, exe, state, mute_others=True, input_blocked=None, engine="melonds", script=None,
           loader=None, ready=None, spawned=None, prepared=None, ports=None, window_ready=None):
    stop()
    x, y, w, h = geom()
    layout = 2 if engine == "melonds" else "ctr" if engine == "azahar" else "gb" if rom.lower().endswith((".gb", ".gbc")) else "gba"
    S.update(engine=engine, title={"melonds": "melonDS", "mgba": "mGBA -", "azahar": "Azahar "}[engine], ports=ports)
    procs = []
    try:
        if prepared:
            stem, dirs = prepared()
        elif engine == "mgba":
            stem, dirs = prepare_mgba(root, exe, rom, state, script, mute_others)
        else:
            stem, dirs = prepare(root, exe, rom, state, layout, mute_others)

        def start(i, known=lambda p: None):
            d = dirs[i]
            si = subprocess.STARTUPINFO()
            si.dwFlags = 1
            si.wShowWindow = 7
            args = [os.path.join(d, os.path.basename(exe)), rom]
            if engine == "mgba":
                args += ["--script", os.path.join(d, "pont.lua")]
                if state:
                    args += ["-t", os.path.join(d, stem + ".ss1")]
            p = subprocess.Popen(args, cwd=d, startupinfo=si)
            known(p)
            if spawned:
                spawned(p, i)
            return p

        for i in range(len(dirs)):
            start(i, procs.append)
    except OSError as error:
        for p in procs:
            _kill(p)
        return False, str(error)
    hwnds = [_window_of(p) for p in procs]
    if not all(hwnds):
        for p in procs:
            _kill(p)
        return False, "Une des 4 fenêtres du jeu ne s'est pas ouverte"
    pads = {h: frame_pad(h) for h in hwnds}
    for h in hwnds:
        _make_child(h, own_hwnd)
        _u().ShowWindow(h, 4)
    with LOCK:
        S.update(active=True, procs=procs, hwnds=hwnds, dirs=dirs, rom=rom, stem=stem, own=own_hwnd, geom=geom,
                 input_blocked=input_blocked, loader=loader, ready=ready, window_ready=window_ready, start=start,
                 slots=[{} for _ in range(N)], found=None, gen=S["gen"] + 1, loading=False, focus=None,
                 layout=layout, kept=None, booting=bool(state), pads=pads)
    g = S["gen"]
    if state:
        threading.Thread(target=_boot_then_load, args=(g,), daemon=True).start()
    tile()
    threading.Thread(target=_input_loop, args=(g,), daemon=True).start()
    return True, None


_U2 = None


def _shown_child(hwnd):
    return S.get("engine") != "azahar" or bool(_u3().GetWindowLongW(hwnd, -16) & 0x10000000)


def _menu_height(hwnd, f):
    global _U2
    if _U2 is None:
        _U2 = ctypes.WinDLL("user32")
    u = _U2
    top = W.RECT()
    u.GetWindowRect(hwnd, ctypes.byref(top))
    ys = []
    cb_t = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(h, _):
        r = W.RECT()
        u.GetWindowRect(h, ctypes.byref(r))
        if r.right - r.left > 50 and r.bottom - r.top > 50 and _shown_child(h):
            ys.append(r.top - top.top)
        return True
    u.EnumChildWindows(hwnd, cb_t(cb), 0)
    return min(ys) if ys and 0 < min(ys) < 80 * f else round(MENU * f)


def layout_rects(x, y, w, h, f, layout, mb):
    sc, lay, c, r = plan(w, h, f, (layout,))
    sc = max(sc, 1.0)
    ww = int(DS[lay][0] * f * sc)
    wh = int(DS[lay][1] * f * sc + mb)
    tw, th = c * ww + (c - 1) * GAP, r * wh + (r - 1) * GAP
    ox, oy = x + max((w - tw) // 2, 0), y + max((h - th) // 2, 0)
    return [(ox + (i % c) * (ww + GAP), oy + (i // c) * (wh + GAP), ww, wh) for i in range(N)]


_U3 = None


def _u3():
    global _U3
    if _U3 is None:
        _U3 = ctypes.WinDLL("user32")
        _U3.SetWindowRgn.argtypes = [W.HWND, ctypes.c_void_p, W.BOOL]
    return _U3


def frame_pad(hwnd):
    try:
        u = _u3()
        r = W.RECT()
        style = u.GetWindowLongW(hwnd, -16) & 0xDEFFFFFF
        if not u.AdjustWindowRectExForDpi(ctypes.byref(r), style, False, u.GetWindowLongW(hwnd, -20), u.GetDpiForWindow(hwnd)):
            return 0, 0
        return r.right - r.left, r.bottom - r.top
    except Exception:
        return 0, 0


def measured_pad(hwnd):
    u = _u3()
    o = W.RECT()
    u.GetWindowRect(hwnd, ctypes.byref(o))
    kids = []
    cb_t = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(h, _):
        r = W.RECT()
        u.GetWindowRect(h, ctypes.byref(r))
        if r.right - r.left > 50 and r.bottom - r.top > 50 and _shown_child(h):
            kids.append((r.right - r.left, r.bottom))
        return True
    u.EnumChildWindows(hwnd, cb_t(cb), 0)
    if kids:
        kw, kb = max(kids)
        dw, dh = (o.right - o.left) - kw, o.bottom - kb
        if 0 <= dw < 80 and 0 <= dh < 120:
            return dw, dh
    return None


def _pad(hwnd, pads):
    found = measured_pad(hwnd)
    if found:
        old = pads.get(hwnd, (0, 0))
        pads[hwnd] = (max(old[0], found[0]), max(old[1], found[1]))
    return pads.get(hwnd, (0, 0))


def _clip(hwnd, cw, ch, on):
    g = ctypes.WinDLL("gdi32")
    g.CreateRectRgn.restype = ctypes.c_void_p
    _u3().SetWindowRgn(hwnd, g.CreateRectRgn(0, 0, cw, ch) if on else None, True)


def unclip(hwnd):
    try:
        _u3().SetWindowRgn(hwnd, None, True)
    except Exception:
        pass


def tile():
    with LOCK:
        _tile()


def _tile():
    if not S["active"] or not S["geom"] or not S["hwnds"]:
        return
    x, y, w, h = S["geom"]()
    f = _dpi(S["own"])
    mb = _menu_height(S["hwnds"][0], f)
    u = _u()
    pads = S.setdefault("pads", {})
    again = False
    for hwnd, (cx, cy, cw, ch) in zip(S["hwnds"], layout_rects(x, y, w, h, f, S["layout"], mb)):
        dw, dh = _pad(hwnd, pads)
        u.SetWindowPos(hwnd, 0, cx, cy, cw + dw, ch + dh, 0x0004 | 0x0020 | 0x0010)
        _clip(hwnd, cw, ch, dw or dh)
        if _pad(hwnd, pads) != (dw, dh):
            again = True
    if again and not S.get("retile"):
        S["retile"] = True

        def later():
            time.sleep(0.4)
            S["retile"] = False
            tile()
        threading.Thread(target=later, daemon=True).start()
    try:
        u.RedrawWindow(ctypes.c_void_p(S["own"]), None, None, 0x0001 | 0x0004 | 0x0080 | 0x0100)
    except Exception:
        pass


def promote(i):
    with LOCK:
        if not S["active"] or not 0 <= i < len(S["procs"]):
            return None
        procs, hwnds = list(S["procs"]), list(S["hwnds"])
        k = {"index": i, "proc": procs[i], "hwnd": hwnds[i], "dir": S["dirs"][i], "stem": S["stem"], "rom": S["rom"],
             "port": S["ports"][i] if S.get("ports") else None}
        S.update(active=False, kept=k, gen=S["gen"] + 1, loading=False, found=None)
    for j, p in enumerate(procs):
        if j != i:
            _kill(p)
    with LOCK:
        S.update(procs=[], hwnds=[])
    return k


def forget_kept():
    with LOCK:
        k = S["kept"]
        S["kept"] = None
    return k


def _post_key(hwnds, vk, up):
    u = _u()
    sc = u.MapVirtualKeyW(vk, 0)
    ext = 1 << 24 if vk in (0x25, 0x26, 0x27, 0x28) else 0
    lp = 1 | (sc << 16) | ext | ((0xC0 << 24) if up else 0)
    for top in hwnds:
        for h in _all_windows(top):
            u.PostMessageW(h, 0x101 if up else 0x100, vk, lp)


def _post_top(hwnd, vk, up):
    u = _u()
    u.PostMessageW(hwnd, 0x101 if up else 0x100, vk, 1 | (u.MapVirtualKeyW(vk, 0) << 16) | ((0xC0 << 24) if up else 0))


def _fake_activate(hwnd):
    u = _u()
    u.PostMessageW(hwnd, 0x0086, 1, 0)
    u.PostMessageW(hwnd, 0x0006, 1, 0)


def load_all(g=None):
    g = S["gen"] if g is None else g
    with LOCK:
        if S["loading"] or not S["active"]:
            return False
        S["loading"] = True
    try:
        hs = list(S["hwnds"])
        if S["gen"] != g:
            return False
        if S.get("loader"):
            S["loaded"] = S["loader"](list(S["dirs"]), lambda: S["gen"] == g)
            hs = []
        for h in hs:
            if S["gen"] != g:
                return False
            _fake_activate(h)
            time.sleep(0.05)
            _post_key([h], VK_F1, False)
            time.sleep(0.08)
            _post_key([h], VK_F1, True)
        if AFTER_LOAD and not S.get("loader") and S["gen"] == g:
            time.sleep(0.3)
            try:
                AFTER_LOAD()
            except Exception:
                pass
        with LOCK:
            S["found"] = None
            for s in S["slots"]:
                s.update(shinyAt=None, base=None, show=[], shiny=False, shinyKey=None, shinySeen=None)
        return True
    finally:
        S["loading"] = False


def _running(hwnd):
    u = _u()
    b = ctypes.create_unicode_buffer(128)
    u.GetWindowTextW(hwnd, b, 128)
    t = b.value
    return t.startswith("[") and not t.startswith("[0/")


def _boot_then_load(g):
    end = time.time() + (60 if S.get("engine") == "azahar" else 20)
    ready = S.get("ready")
    if S.get("window_ready"):
        _wait_windows(g, end)
        ready = lambda dirs: True
    while time.time() < end and S["gen"] == g and not (ready(S["dirs"]) if ready else all(_running(h) for h in S["hwnds"])):
        time.sleep(0.2)
    time.sleep(1.5)
    if S["gen"] == g:
        load_all(g)
    if S.get("loaded") is not True:
        time.sleep(2.0)
        if S["gen"] == g:
            load_all(g)
    if S["gen"] == g:
        S["booting"] = False


class _GP(ctypes.Structure):
    _fields_ = [("b", ctypes.c_ushort), ("lt", ctypes.c_ubyte), ("rt", ctypes.c_ubyte),
                ("lx", ctypes.c_short), ("ly", ctypes.c_short), ("rx", ctypes.c_short), ("ry", ctypes.c_short)]


class _XS(ctypes.Structure):
    _fields_ = [("pkt", ctypes.c_uint), ("g", _GP)]


def _xinput():
    for name in ("xinput1_4", "xinput1_3", "xinput9_1_0"):
        try:
            return ctypes.WinDLL(name)
        except OSError:
            continue
    return None


_LOGGED = set()


def _log(msg):
    try:
        path = os.path.join(os.environ.get("PKLAB_BASE_DIR", "."), "detection.log")
        with open(path, "a", encoding="utf-8") as f:
            f.write(f"[{time.strftime('%H:%M:%S')}] [Shiny x4] {msg}\n")
    except Exception:
        pass


def _log_once(where, e):
    key = (where, type(e).__name__)
    if key not in _LOGGED:
        _LOGGED.add(key)
        _log(f"erreur dans la {where} : {type(e).__name__}: {str(e)[:160]}")


def _ours(u):
    fg = u.GetForegroundWindow()
    if not fg or S["own"] is None:
        return False
    return fg == S["own"] or fg in S["hwnds"] or u.GetAncestor(fg, 2) == S["own"]


def _input_loop(g):
    u = _u()
    xi = _xinput()
    held = set()
    hs = list(S["hwnds"])
    f1 = False
    pads_ok = [True] * 4
    next_pad_scan = 0.0
    queue = []
    delays = {}
    while S["gen"] == g and S["active"]:
        try:
            want = set()
            blocked = S.get("input_blocked")
            blocked = blocked is not None and blocked()
            if blocked:
                queue = [event for event in queue if event[3]]
            if not blocked and _ours(u):
                for vk in set(KEYS.values()):
                    if u.GetAsyncKeyState(vk) & 0x8000:
                        want.add(vk)
                down = bool(u.GetAsyncKeyState(VK_F1) & 0x8000)
                if down and not f1 and not (u.GetAsyncKeyState(VK_SHIFT) & 0x8000):
                    threading.Thread(target=load_all, args=(g,), daemon=True).start()
                f1 = down
            if xi is not None and not blocked:
                now = time.time()
                for i in range(4):
                    if not pads_ok[i] and now < next_pad_scan:
                        continue
                    st = _XS()
                    if xi.XInputGetState(i, ctypes.byref(st)) != 0:
                        pads_ok[i] = False
                        continue
                    pads_ok[i] = True
                    want |= pad_keys(st.g)
                if now >= next_pad_scan:
                    next_pad_scan = now + 2.0
            hs = list(S["hwnds"])
            now = time.time()
            for vk in want - held:
                for h in hs:
                    d = random.uniform(0, JITTER)
                    delays[(h, vk)] = d
                    queue.append((now + d, h, vk, False))
            for vk in held - want:
                for h in hs:
                    queue.append((now + delays.pop((h, vk), 0.0), h, vk, True))
            held = want
            if queue:
                queue.sort(key=lambda e: e[0])
                while queue and queue[0][0] <= now:
                    _, h, vk, up = queue.pop(0)
                    _post_key([h], vk, up)
        except Exception as e:
            _log_once("boucle des touches", e)
        time.sleep(0.004)
    for _, h, vk, up in queue:
        if up:
            try:
                _post_key([h], vk, True)
            except Exception:
                pass
    if held:
        try:
            for vk in held:
                _post_key(hs, vk, True)
        except Exception:
            pass


def pad_keys(g):
    cross = "D" if S.get("engine") == "azahar" else ""
    names = {cross + name if name in ("Up", "Down", "Left", "Right") else name for mask, name in PAD_MAP if g.b & mask}
    names |= {name for name, on in (("Left", g.lx < -STICK), ("Right", g.lx > STICK), ("Up", g.ly > STICK),
                                    ("Down", g.ly < -STICK)) if on}
    return {KEYS[name] for name in names if name in KEYS}


CONFIRM = 0.8


def update_slots(read_slot):
    if not S["active"] or S["loading"] or S.get("booting"):
        return
    for i, p in enumerate(list(S["procs"])):
        if S["loading"]:
            return
        try:
            info = read_slot(p.pid) if p.poll() is None else {"dead": True, "party": [], "foes": [], "ready": False}
        except Exception:
            info = None
        if info is None:
            continue
        with LOCK:
            if i >= len(S["slots"]):
                return
            slot = S["slots"][i]
            party, foes = info.get("party", []), info.get("foes", [])
            if slot.get("base") is None and info.get("ready") and party:
                slot["base"] = [m.get("pid") for m in party]
            base = slot.get("base") or []
            new = [m for m in party if m.get("pid") not in base]
            show = foes or new
            key = tuple(sorted((m.get("pid"), m.get("species")) for m in show if m.get("shiny")))
            now = time.time()
            if key and key == slot.get("shinyKey"):
                sure = now - (slot.get("shinySeen") or now) >= CONFIRM
            else:
                slot["shinyKey"] = key or None
                slot["shinySeen"] = now if key else None
                sure = False
            slot.update(ready=bool(info.get("ready")), dead=bool(info.get("dead")), show=show, shiny=sure)
            if sure and not slot.get("shinyAt"):
                slot["shinyAt"] = now
                if S["found"] is None:
                    S["found"] = i
            if not sure:
                slot["shinyAt"] = None
                if S["found"] == i:
                    S["found"] = next((k for k, x in enumerate(S["slots"]) if x.get("shinyAt")), None)


def status():
    with LOCK:
        return {"active": S["active"], "found": S["found"], "loading": S["loading"],
                "kept": S["kept"]["index"] if S["kept"] else None,
                "slots": [{k: v for k, v in s.items() if k not in ("base", "shinyKey", "shinySeen")} for s in S["slots"]]}


def state_file(i):
    return os.path.join(S["dirs"][i], S["stem"] + (".ss1" if S.get("engine") == "mgba" else ".ml1"))


def _kill(p):
    try:
        if p.poll() is None:
            p.kill()
            p.wait(2)
            return
    except (OSError, subprocess.TimeoutExpired):
        pass
    try:
        if p.poll() is None:
            subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True,
                           creationflags=0x08000000)
    except Exception:
        pass


def stop():
    with LOCK:
        procs = list(S["procs"])
        S.update(active=False, procs=[], hwnds=[], slots=[], found=None, gen=S["gen"] + 1, loading=False)
    for p in procs:
        _kill(p)
