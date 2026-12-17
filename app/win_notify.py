import sys
import threading

ICON_ID = 0x504B
_LOCK = threading.Lock()
_STATE = {"timer": None, "icon": None, "hwnd": None}


def _icon(win32gui, win32con):
    try:
        large, small = win32gui.ExtractIconEx(sys.executable, 0, 1)
        for handle in large[1:] + small:
            win32gui.DestroyIcon(handle)
        if large:
            return large[0]
    except Exception:
        pass
    return win32gui.LoadIcon(0, win32con.IDI_APPLICATION)


def _remove():
    import win32gui
    with _LOCK:
        hwnd, icon = _STATE["hwnd"], _STATE["icon"]
        _STATE.update(timer=None, icon=None, hwnd=None)
        if hwnd:
            try:
                win32gui.Shell_NotifyIcon(win32gui.NIM_DELETE, (hwnd, ICON_ID))
            except Exception:
                pass
        if icon:
            try:
                win32gui.DestroyIcon(icon)
            except Exception:
                pass


def show(hwnd, title, body):
    if sys.platform != "win32" or not hwnd or not isinstance(title, str) or not isinstance(body, str):
        return False
    title, body = " ".join(title.split())[:63], " ".join(body.split())[:255]
    if not title or not body:
        return False
    try:
        import win32con
        import win32gui
    except ImportError:
        return False
    with _LOCK:
        timer = _STATE["timer"]
        if timer is not None:
            timer.cancel()
        try:
            if _STATE["hwnd"] != hwnd:
                icon = _icon(win32gui, win32con)
                win32gui.Shell_NotifyIcon(win32gui.NIM_ADD, (hwnd, ICON_ID, win32gui.NIF_ICON | win32gui.NIF_TIP, 0, icon, "PKLab"))
                _STATE.update(hwnd=hwnd, icon=icon)
            win32gui.Shell_NotifyIcon(win32gui.NIM_MODIFY, (hwnd, ICON_ID, win32gui.NIF_INFO, 0, _STATE["icon"], "PKLab",
                                                            body, 10000, title, win32gui.NIIF_INFO))
        except Exception:
            _STATE["timer"] = None
            return False
        timer = threading.Timer(15, _remove)
        timer.daemon = True
        _STATE["timer"] = timer
        timer.start()
    return True
