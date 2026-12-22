import ctypes
import ctypes.wintypes as W
import time

import comtypes
import comtypes.client

comtypes.client.GetModule("UIAutomationCore.dll")
from comtypes.gen import UIAutomationClient as UIA

u = ctypes.WinDLL("user32")


def _popups(pid):
    out = []
    cb_t = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(h, _):
        p = W.DWORD()
        u.GetWindowThreadProcessId(h, ctypes.byref(p))
        c = ctypes.create_unicode_buffer(99)
        u.GetClassNameW(h, c, 99)
        if p.value == pid and u.IsWindowVisible(h) and "Popup" in c.value:
            out.append(h)
        return True
    u.EnumWindows(cb_t(cb), 0)
    return out


def _close_popups(pid):
    for _ in range(20):
        left = _popups(pid)
        if not left:
            return True
        for h in left:
            u.PostMessageW(h, 0x0010, 0, 0)
        time.sleep(0.05)
    return not _popups(pid)


def _pick(hwnd, pid, path):
    ua = comtypes.client.CreateObject(UIA.CUIAutomation, interface=UIA.IUIAutomation)

    def find(el, n):
        return el.FindFirst(UIA.TreeScope_Descendants, ua.CreatePropertyCondition(UIA.UIA_NamePropertyId, n))

    def in_popups(n):
        for _ in range(20):
            for h in _popups(pid):
                try:
                    el = find(ua.ElementFromHandle(h), n)
                except comtypes.COMError:
                    continue
                if el:
                    return el
            time.sleep(0.1)
        return None

    for i, name in enumerate(path):
        el = in_popups(name) if i else find(ua.ElementFromHandle(hwnd), name)
        if not el:
            return f"menu « {name} » introuvable"
        if i < len(path) - 1:
            el.GetCurrentPattern(UIA.UIA_ExpandCollapsePatternId).QueryInterface(UIA.IUIAutomationExpandCollapsePattern).Expand()
        else:
            el.GetCurrentPattern(UIA.UIA_InvokePatternId).QueryInterface(UIA.IUIAutomationInvokePattern).Invoke()
    time.sleep(0.2)
    return None


def pick(hwnd, path, tries=3):
    comtypes.CoInitialize()
    pid = W.DWORD()
    u.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    error = None
    for n in range(tries):
        if n:
            time.sleep(0.5)
        try:
            error = _pick(hwnd, pid.value, path)
        except Exception as e:
            error = repr(e)
        finally:
            closed = _close_popups(pid.value)
        if not error:
            return None if closed else "menu resté ouvert"
    return error


def set_layout(hwnd, name):
    return pick(hwnd, ("View", "Screen layout", name))
