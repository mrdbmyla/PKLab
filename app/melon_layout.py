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


def set_layout(hwnd, name):
    comtypes.CoInitialize()
    ua = comtypes.client.CreateObject(UIA.CUIAutomation, interface=UIA.IUIAutomation)
    pid = W.DWORD()
    u.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    pid = pid.value

    def find(el, n):
        return el.FindFirst(UIA.TreeScope_Descendants, ua.CreatePropertyCondition(UIA.UIA_NamePropertyId, n))

    def in_popups(n):
        for _ in range(20):
            for h in _popups(pid):
                el = find(ua.ElementFromHandle(h), n)
                if el:
                    return el
            time.sleep(0.1)
        return None

    def expand(el):
        el.GetCurrentPattern(UIA.UIA_ExpandCollapsePatternId).QueryInterface(UIA.IUIAutomationExpandCollapsePattern).Expand()

    view = find(ua.ElementFromHandle(hwnd), "View")
    if not view:
        return False
    expand(view)
    lay = in_popups("Screen layout")
    if not lay:
        return False
    expand(lay)
    item = in_popups(name)
    if not item:
        return False
    item.GetCurrentPattern(UIA.UIA_InvokePatternId).QueryInterface(UIA.IUIAutomationInvokePattern).Invoke()
    time.sleep(0.2)
    for h in _popups(pid):
        u.PostMessageW(h, 0x0010, 0, 0)
    return True
