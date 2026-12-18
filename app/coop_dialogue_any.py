import os
import time

import azahar_screens
from coop_overlay_any import SCREENS, fit_screen, mgba_config, mgba_layout
from coop_trade_dialogue import TradeRuntime, TradeWindow


LOCK_FILE = "mgba_coop_lock.txt"


class GenericTradeWindow(TradeWindow):
    engine = gen = None

    def __init__(self, emulator, choose, scroll, type_character):
        super().__init__(emulator, choose, scroll, type_character)
        self.mgba_path = mgba_config(emulator)
        self.mgba_time = 0.0
        self.mgba = True, False
        self.azahar = azahar_screens.Layout(emulator)

    def _game_viewport(self, canvas):
        if self.engine == "azahar":
            return azahar_screens.find_viewport(self.win, canvas), 0
        return super()._game_viewport(canvas)

    def _dialogue_screens(self, width, height):
        if self.engine == "azahar":
            return self.azahar.top(width, height), None
        if self.engine == "mgba" and self.gen in SCREENS:
            now = time.monotonic()
            if now >= self.mgba_time:
                self.mgba_time = now + 1.0
                self.mgba = mgba_layout(self.mgba_path)
            native_w, native_h = SCREENS[self.gen][:2]
            return fit_screen(width, height, native_w, native_h, *self.mgba), None
        return super()._dialogue_screens(width, height)


class GenericTradeRuntime(TradeRuntime):
    def __init__(self, emulator, engine, gen, request, lock, unlock, scan):
        self.window_class = type("Window", (GenericTradeWindow,), {"engine": engine, "gen": gen})
        self.engine = engine
        super().__init__(emulator, request, lock, unlock, scan)

    def _click_partner(self, clicked, local, peers, friends):
        name = friends.get(clicked)
        return (clicked, name) if name else None

    def _wants_focus(self):
        return self.engine == "azahar" or super()._wants_focus()


class MgbaInputLock:
    def __init__(self, base_dir):
        self.path = os.path.join(base_dir, LOCK_FILE)
        self.held = False
        self.written = 0.0
        self.clear()

    def hold(self):
        self.held = True
        self.refresh(force=True)
        return True

    def refresh(self, force=False):
        now = time.monotonic()
        if not self.held or not force and now - self.written < 1.0:
            return
        self.written = now
        temporary = self.path + ".tmp"
        try:
            with open(temporary, "w", encoding="utf-8") as file:
                file.write(str(int(time.time())))
            os.replace(temporary, self.path)
        except OSError:
            pass

    def clear(self):
        self.held = False
        try:
            os.remove(self.path)
        except OSError:
            pass
