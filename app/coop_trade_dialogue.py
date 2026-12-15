from concurrent.futures import ThreadPoolExecutor
import ctypes

from bw2_coop_nameplate import PartnerNameplate, upper_screen


def nearby_partners(local, peers, friends, *, facing=True):
    if local is None:
        return []
    directions = ((0, -1), (0, 1), (-1, 0), (1, 0))
    direction = directions[local["facing"]]
    eligible = []
    for peer, pose in peers.items():
        name = friends.get(peer)
        if not name or pose is None or local["zone"] != pose["zone"]:
            continue
        x, z = (pose[key] - local[key] for key in ("x", "z"))
        distance = abs(x) + abs(z)
        if distance > 131072 or abs(local["height"] - pose["height"]) > 32768:
            continue
        if facing and distance > 8192 and x * direction[0] + z * direction[1] <= 0:
            continue
        eligible.append((distance, peer, name))
    return [(peer, name) for _, peer, name in sorted(eligible)]


def nearby_partner(local, peers, friends, *, facing=True):
    return next(iter(nearby_partners(local, peers, friends, facing=facing)), None)


ERRORS = {
    "coop_trade_busy": "Reviens sur la carte pour poursuivre.",
    "coop_trade_live_field": "Reviens sur la carte, hors combat et hors sauvegarde.",
    "coop_trade_live_save": "Sauvegarde dans le jeu, puis confirme à nouveau.",
    "coop_trade_changed": "L’offre a changé. Vérifie les deux propositions.",
    "coop_trade_same_kind": "Choisissez tous les deux Pokémon ou tous les deux objets.",
    "coop_trade_bad_item": "Vérifie la quantité et la place dans le sac.",
    "coop_trade_bad_save": "Sauvegarde dans le jeu avant de confirmer l’échange.",
    "coop_trade_save_changed": "La sauvegarde a changé. L’échange préparé est conservé.",
    "coop_trade_unavailable": "Cet échange est indisponible.",
    "unavailable": "Connexion coupée. Réessaie.",
}


class TradeDialogue:
    def __init__(self, request, lock, unlock):
        self.request, self.lock, self.unlock = request, lock, unlock
        self.worker = ThreadPoolExecutor(max_workers=1, thread_name_prefix="pklab-trade-dialogue")
        self.job = self.queued = None
        self.active = None
        self.trade = None
        self.mode = "talk"
        self.options = []
        self.inventory = None
        self.item = None
        self.quantity = 1
        self.index = self.offset = 0
        self.error = ""
        self.evolution = None
        self.next_poll = 0.0
        self.dismissed = set()
        self.probe_index = 0

    def open(self, partner, trade=None):
        if self.active or not partner or not self.lock():
            return False
        if self.job is not None and self.job[0] == "probe_state":
            self.job = None
        self.active, self.trade = partner, trade
        self.mode = "talk" if trade is None else "trade"
        self.options = []
        self.index = self.offset = 0
        self.error = ""
        self.evolution = None
        self.next_poll = 0.0
        return True

    def close(self):
        if self.active:
            if self.trade:
                self.dismissed.add(self.trade["id"])
            self.unlock()
        self.active = None
        self.job = self.queued = None

    def shutdown(self):
        self.close()
        self.worker.shutdown(wait=False, cancel_futures=True)

    def _submit(self, kind, partner=None, **data):
        if self.job is not None:
            if self.job[0] == "state" and kind != "state":
                self.queued = kind, data
            return
        selected = partner or self.active
        self.job = kind, selected, self.worker.submit(self.request, kind.removeprefix("probe_"), selected[0], **data)

    def tick(self, now, nearby=()):
        if self.job is not None and self.job[2].done():
            kind, selected, future = self.job
            self.job = None
            try:
                result = future.result()
            except Exception as error:
                if not kind.startswith("probe"):
                    self.error = ERRORS.get(str(error), "L’échange n’a pas pu être traité.")
            else:
                if kind.startswith("probe"):
                    trade = result.get("trade")
                    if (selected in nearby and not self.active and trade and trade["phase"] == "open"
                            and trade["id"] not in self.dismissed):
                        self.open(selected, trade)
                elif selected == self.active:
                    if kind != "state":
                        self.error = ""
                    if kind == "inventory":
                        self.inventory = result
                        self.mode = "inventory"
                    else:
                        self.trade = result.get("trade")
                        if self.trade and self.trade.get("evolution"):
                            self.evolution = self.trade["evolution"]["name"]
                        if kind != "state":
                            self.mode = "trade"
                    if kind != "state":
                        self.index = self.offset = 0
            self.next_poll = now + (0.65 if self.active else 2.0)
        if self.job is None and self.queued is not None:
            kind, data = self.queued
            self.queued = None
            self._submit(kind, **data)
        if self.job is not None or now < self.next_poll:
            return
        if self.active and self.mode == "trade":
            self._submit("state")
        elif not self.active and nearby:
            self._submit("probe_state", nearby[self.probe_index % len(nearby)])
            self.probe_index += 1

    @staticmethod
    def _label(offer):
        if not offer:
            return "—"
        tail = f" ×{offer['count']}" if offer["kind"] == "item" else " ✦" if offer.get("shiny") else ""
        return offer["name"] + tail

    def screen(self):
        if not self.active:
            return None
        title = self.active[1]
        subtitle = "Que veux-tu faire ?"
        lines, rows = (), []
        pending = self.queued is not None or self.job is not None and not self.job[0].endswith("state")
        trade = self.trade
        if self.mode == "talk":
            rows = [("Proposer un échange", "begin"), ("Fermer", "close")]
        elif self.mode == "inventory":
            subtitle = "Que veux-tu offrir ?"
            rows = [("Un Pokémon de l’équipe", "party"), ("Un Pokémon du PC", "box"), ("Des objets du sac", "items"),
                    ("Retour", "trade")]
        elif self.mode in ("party", "box", "items"):
            subtitle = {"party": "Ton équipe", "box": "Ton PC", "items": "Ton sac"}[self.mode]
            entries = self.inventory["items"] if self.mode == "items" else [
                mon for mon in self.inventory["pokemon"] if mon["slot"].startswith("p:" if self.mode == "party" else "b:")]
            rows = [(self._label({**entry, "kind": "item" if self.mode == "items" else "pokemon"}), ("select", entry))
                    for entry in entries]
            rows.append(("Retour", "inventory"))
        elif self.mode == "quantity":
            subtitle = self.item["name"]
            lines = (f"Quantité : {self.quantity}",)
            rows = [("Diminuer", "minus"), ("Augmenter", "plus"), ("Proposer", "offer_item"), ("Retour", "items")]
        elif trade:
            mine = trade["offers"].get(trade["me"])
            theirs = trade["offers"].get(self.active[0])
            subtitle = "Échange"
            lines = (f"Toi : {self._label(mine)}", f"{title} : {self._label(theirs)}")
            if self.evolution:
                lines += (f"Évolution : {self.evolution}",)
            if trade.get("liveApplied"):
                lines += ("Échange reçu. Sauvegarde dans le jeu.",)
            elif trade["phase"] == "done":
                lines += ("Échange terminé !",)
            elif trade["phase"] == "cancelled":
                lines += ("Échange annulé.",)
            elif trade["me"] in trade["ready"]:
                lines += ("En attente de ton ami…",)
            if trade["phase"] == "open":
                if not trade["ready"]:
                    rows.append(("Choisir mon offre", "load"))
                if mine and theirs and mine["kind"] == theirs["kind"] and trade["me"] not in trade["ready"]:
                    rows.append(("Confirmer l’échange", "prepare"))
                rows.append(("Annuler l’échange", "cancel"))
            elif trade["phase"] in ("done", "cancelled"):
                rows.append(("Nouvel échange", "begin"))
            rows.append(("Fermer", "close"))
        else:
            rows = [("Proposer un échange", "begin"), ("Fermer", "close")]
        if self.error:
            lines += (self.error,)
        elif pending:
            lines += ("Un instant…",)
        self.options = rows
        self.index = min(self.index, max(0, len(rows) - 1))
        self.offset = min(self.index, max(self.offset, self.index - 3))
        pages = self.offset > 0, self.offset + 4 < len(rows)
        return title, subtitle, lines, tuple(label for label, _ in rows[self.offset:self.offset + 4]), self.index - self.offset, pages

    def scroll(self, step):
        self.screen()
        if self.options:
            self.index = min(len(self.options) - 1, max(0, self.index + step))

    def back(self):
        previous = {"party": "inventory", "box": "inventory", "items": "inventory", "quantity": "items", "inventory": "trade"}
        if self.mode in previous:
            self.mode = previous[self.mode]
            self.index = self.offset = 0
        else:
            self.close()

    def choose(self, index=None):
        self.screen()
        if index is not None:
            self.index = index + self.offset
        if not 0 <= self.index < len(self.options):
            return
        action = self.options[self.index][1]
        if action == "close":
            self.close()
        elif action in ("party", "box", "items", "inventory", "trade"):
            self.mode = action
            self.index = self.offset = 0
        elif action in ("begin", "prepare", "cancel"):
            self._submit(action)
        elif action == "load":
            self._submit("inventory")
        elif action in ("plus", "minus"):
            self.quantity = min(99, self.item["count"], max(1, self.quantity + (1 if action == "plus" else -1)))
        elif action == "offer_item":
            self._submit("offer", selection={"kind": "item", "item": self.item["item"], "count": self.quantity})
        elif isinstance(action, tuple):
            entry = action[1]
            if self.mode == "items":
                self.item, self.quantity = entry, 1
                self.mode = "quantity"
                self.index = self.offset = 0
            else:
                self._submit("offer", selection={"kind": "pokemon", "slot": entry["slot"]})


class TradeWindow(PartnerNameplate):
    def __init__(self, emulator, choose, scroll):
        self.choose, self.scroll = choose, scroll
        self.content = None
        self.rows = []
        self.footer = None
        super().__init__(emulator)

    def _hit_test(self, *args):
        return 1

    def _talk(self, hwnd, message, wparam, position):
        y = (position >> 16) & 0xFFFF
        for index, (top, bottom) in enumerate(self.rows):
            if top <= y < bottom:
                self.choose(index)
                return 0
        if self.footer and y >= self.footer[0]:
            _, right, pages = self.footer
            x = position & 0xFFFF
            if pages[0] and right - 58 <= x < right - 30:
                self.scroll(-4)
            elif pages[1] and right - 30 <= x:
                self.scroll(4)
        return 0

    def _paint(self, hwnd, *_):
        win, flags = self.win, self.constants
        dc, paint = win.BeginPaint(hwnd)
        previous = None
        try:
            if self.content is None:
                return 0
            _, _, width, height = win.GetClientRect(hwnd)
            title, subtitle, lines, choices, selected, pages = self.content
            self._fill(dc, (0, 0, width, height), (16, 22, 36))
            self._fill(dc, (1, 1, width - 1, height - 1), (75, 96, 123), 12)
            self._fill(dc, (3, 3, width - 3, height - 3), (24, 34, 52), 11)
            previous = win.SelectObject(dc, self._font())
            win.SetBkMode(dc, flags.TRANSPARENT)

            def text(value, rect, color):
                win.SetTextColor(dc, self.api.RGB(*color))
                win.DrawText(dc, value, -1, rect, flags.DT_LEFT | flags.DT_SINGLELINE | flags.DT_VCENTER |
                             flags.DT_NOPREFIX | flags.DT_END_ELLIPSIS)

            text(title, (13, 6, width - 10, 28), (255, 207, 123))
            text(subtitle, (13, 28, width - 10, 52), (243, 246, 255))
            top = 52
            for line in lines:
                text(line, (13, top, width - 10, top + 20), (214, 225, 238))
                top += 20
            self.rows = []
            for index, name in enumerate(choices):
                bottom = top + 23
                self.rows.append((top, bottom))
                if index == selected:
                    self._fill(dc, (8, top, width - 8, bottom - 2), (53, 80, 110), 6)
                text(("›  " if index == selected else "    ") + name, (13, top, width - 10, bottom), (252, 253, 255))
                top = bottom
            self.footer = top, width - 8, pages
            text("A / Entrée · B / Échap", (13, top, width - (68 if any(pages) else 10), top + 18), (162, 181, 207))
            for enabled, offset, arrow in zip(pages, (66, 38), ("▲", "▼")):
                if enabled:
                    left = width - offset
                    self._fill(dc, (left, top, left + 25, top + 18), (53, 80, 110), 6)
                    text(arrow, (left + 6, top, left + 25, top + 18), (243, 246, 255))
        finally:
            if previous is not None:
                win.SelectObject(dc, previous)
            win.EndPaint(hwnd, paint)
        return 0

    def show_trade(self, owner, canvas, content):
        win, flags = self.win, self.constants
        if not (content and owner and canvas and win.IsWindowVisible(canvas)
                and win.IsWindowVisible(owner) and not win.IsIconic(owner)):
            self.hide()
            return
        viewport, menu = self._game_viewport(canvas)
        _, _, width, height = win.GetClientRect(viewport)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        box = upper_screen(width, height - menu, self._read_settings()) or (0, 0, width, height - menu)
        left, top, screen_w, screen_h = box
        panel_w = max(1, min(round(screen_w - 16), 450))
        panel_h = 76 + 20 * len(content[2]) + 23 * len(content[3])
        bounds = (round(origin_x + left + (screen_w - panel_w) / 2),
                  round(origin_y + max(0, min(top + menu + max(0, screen_h - panel_h - 8), height - panel_h))),
                  panel_w, min(panel_h, height))
        self._open()
        if not self.visible:
            style = win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
            win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style & ~flags.WS_EX_TRANSPARENT)
        after, placed = self._stack(owner)
        changed = content != self.content or bounds != self.bounds
        self.content = content
        if changed or not self.visible or not placed:
            win.SetWindowPos(self.hwnd, after, *bounds, flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW)
            self.bounds = bounds
        if changed or not self.visible:
            win.InvalidateRect(self.hwnd, None, False)
        self.visible = True
        win.PumpWaitingMessages()


class TradeRuntime:
    def __init__(self, emulator, request, lock, unlock, scan):
        self.input_reader = None
        self.mapping = None
        self.menu = TradeDialogue(request, lambda: lock(self.mapping), unlock)
        self.window = TradeWindow(emulator, self.menu.choose, self.menu.scroll)
        self.keys = ctypes.windll.user32
        self.scan_worker = ThreadPoolExecutor(max_workers=1, thread_name_prefix="pklab-trade-input")
        self.scanner = self.scan_worker.submit(scan)
        self.last = set()
        self.click_peer = None
        self.was_active = False
        from shiny4 import _xinput, _XS

        self.xinput, self.pad_state = _xinput(), _XS

    def click(self, peer):
        self.click_peer = peer

    def _commands(self, active):
        result = set()
        for mask, key in ((0x41, "a"), (0x58, "a"), (0x0D, "a"), (0x42, "b"), (0x5A, "b"), (0x1B, "b"),
                          (0x26, "up"), (0x28, "down"), (0x25, "left"), (0x27, "right"),
                          (0x21, "pageup"), (0x22, "pagedown")):
            if active and self.keys.GetAsyncKeyState(mask) & 0x8000:
                result.add(key)
        if active and self.xinput is not None:
            for index in range(4):
                state = self.pad_state()
                if self.xinput.XInputGetState(index, ctypes.byref(state)):
                    continue
                for flag, command in ((0x1000, "a"), (0x2000, "b"), (1, "up"), (2, "down"),
                                      (4, "left"), (8, "right"), (0x100, "pageup"), (0x200, "pagedown")):
                    if state.g.b & flag:
                        result.add(command)
        if not active and self.input_reader is not None:
            try:
                value = self.input_reader()
                if 0 <= value <= 0xFFF and value & 1 == 0:
                    result.add("a")
            except Exception:
                self.input_reader = None
        return result

    def step(self, now, owner, canvas, embedded, local, peers, friends):
        if self.scanner is not None and self.scanner.done():
            try:
                addresses = self.scanner.result()
                if addresses:
                    self.mapping, self.input_reader = addresses
            except Exception:
                self.input_reader = None
            self.scanner = None
        win = self.window.win
        if not embedded or not owner or not canvas:
            if self.menu.active:
                self.menu.close()
            self.window.hide()
            self.last.clear()
            return
        foreground = win.GetForegroundWindow()
        ours = bool(foreground and win.GetAncestor(foreground, 2) == win.GetAncestor(owner, 2))
        near = nearby_partners(local, peers, friends, facing=False)
        active = self.menu.active is not None
        current = self._commands(active) if ours else set()
        pressed = current - self.last if active == self.was_active else set()
        self.last, self.was_active = current, active
        clicked, self.click_peer = self.click_peer, None
        if ours and not active:
            if clicked:
                partner = nearby_partner(local, {clicked: peers.get(clicked)}, friends, facing=False)
                if partner:
                    self.menu.open(partner)
            elif "a" in pressed:
                self.menu.open(nearby_partner(local, peers, friends))
        elif active and ours:
            if "b" in pressed:
                self.menu.back()
            elif "a" in pressed:
                self.menu.choose()
            elif self.menu.mode == "quantity" and pressed & {"left", "right"}:
                step = 1 if "right" in pressed else -1
                self.menu.quantity = min(99, self.menu.item["count"], max(1, self.menu.quantity + step))
            else:
                for key, step in (("up", -1), ("down", 1), ("pageup", -4), ("pagedown", 4)):
                    if key in pressed:
                        self.menu.scroll(step)
                        break
        self.menu.tick(now, near if ours else ())
        self.window.show_trade(owner, canvas, self.menu.screen())

    def close(self):
        self.menu.shutdown()
        self.scan_worker.shutdown(wait=False, cancel_futures=True)
        self.window.close()
