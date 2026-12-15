from concurrent.futures import ThreadPoolExecutor
import ctypes
from pathlib import Path
import sys
import time
import tomllib
from textwrap import wrap

from bw2_coop_nameplate import PartnerNameplate, TRANSPARENT_KEY, upper_screen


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


from coop_trade_store import MAX_MONEY


QUICK_MESSAGES = ("Salut !", "On fait un échange ?", "Suis-moi !", "Attends-moi ici.", "Merci !", "À bientôt !")
CHARACTER_SETS = ("abcdef", "ghijkl", "mnopqr", "stuvwxyz", "àâçéèêëîïôùûü", "0123456789", "!?,.’-♥")
CHAT_MODES = {"chat", "phrases", "compose", "letters", "history", "message"}

ERRORS = {
    "slow_down": "Attends un instant avant de renvoyer un message.",
    "private_friend_required": "Cette discussion est réservée aux amis.",
    "coop_trade_busy": "Reviens sur la carte pour poursuivre.",
    "coop_trade_live_field": "Reviens sur la carte, hors combat et hors sauvegarde.",
    "coop_trade_live_save": "Sauvegarde dans le jeu, puis confirme à nouveau.",
    "coop_trade_changed": "L’offre a changé. Vérifie les deux propositions.",
    "coop_trade_empty": "Un joueur doit faire une offre.",
    "coop_trade_bad_money": "Vérifie le solde de départ ou la place dans le portefeuille.",
    "coop_trade_last_pokemon": "Garde au moins un Pokémon valide et en état de combattre.",
    "coop_trade_no_space": "Ton équipe et tes boîtes sont pleines.",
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
        self.messages = []
        self.draft = ""
        self.letters = ""
        self.message_pages = []
        self.message_page = 0
        self.item = None
        self.quantity = 1
        self.money_step = 1
        self.index = self.offset = 0
        self.error = ""
        self.evolution = None
        self.next_poll = 0.0
        self.invitations = {}
        self.probe_index = 0

    def open(self, partner, trade=None):
        if self.active or not partner or not self.lock():
            return False
        if self.job is not None and self.job[0] == "probe_state":
            self.job = None
        self.active, self.trade = partner, trade
        self.mode = "talk" if trade is None else "trade"
        self.messages = []
        self.draft = ""
        self.options = []
        self.index = self.offset = 0
        self.error = ""
        self.evolution = None
        self.next_poll = 0.0
        return True

    def close(self):
        if self.active:
            self.unlock()
        self.active = None
        self.job = self.queued = None

    def shutdown(self):
        self.close()
        self.worker.shutdown(wait=False, cancel_futures=True)

    def _submit(self, kind, partner=None, **data):
        if self.job is not None:
            if self.job[0] in ("state", "chat_state") and kind != self.job[0]:
                self.queued = kind, data
            return
        selected = partner or self.active
        self.job = kind, selected, self.worker.submit(self.request, kind.removeprefix("probe_"), selected[0], **data)

    def tick(self, now, nearby=()):
        if not self.active and self.invitations:
            present = {peer for peer, _ in nearby}
            self.invitations = {peer: trade for peer, trade in self.invitations.items() if peer in present}
        if self.job is not None and self.job[2].done():
            kind, selected, future = self.job
            self.job = None
            try:
                result = future.result()
            except Exception as error:
                if not kind.startswith("probe"):
                    failure = "Discussion indisponible." if kind.startswith("chat_") else "L’échange n’a pas pu être traité."
                    self.error = ERRORS.get(str(error), failure)
            else:
                if kind.startswith("probe"):
                    trade = result.get("trade")
                    if selected in nearby and trade and trade["phase"] == "open" and trade.get("inviter") == selected[0]:
                        self.invitations[selected[0]] = trade
                    else:
                        self.invitations.pop(selected[0], None)
                elif selected == self.active:
                    if kind not in ("state", "chat_state") or kind == "chat_state" and self.error == "Discussion indisponible.":
                        self.error = ""
                    if kind.startswith("chat_"):
                        self.messages = result.get("messages", [])
                        if kind == "chat_send":
                            self.draft = ""
                            self.mode = "chat"
                    elif kind == "inventory":
                        self.inventory = result
                        self.mode = "inventory"
                    else:
                        self.trade = result.get("trade")
                        if not self.trade or self.trade["phase"] != "open":
                            self.invitations.pop(selected[0], None)
                        if self.trade and self.trade.get("evolution"):
                            self.evolution = self.trade["evolution"]["name"]
                        if kind != "state":
                            self.mode = "trade"
                    if kind not in ("state", "chat_state"):
                        self.index = self.offset = 0
            self.next_poll = now + (1.7 if kind.startswith("chat_") else 0.65 if self.active else 2.0)
        if self.job is None and self.queued is not None:
            kind, data = self.queued
            self.queued = None
            self._submit(kind, **data)
        if self.job is not None or now < self.next_poll:
            return
        if self.active and self.mode == "trade":
            self._submit("state")
        elif self.active and self.mode == "chat":
            self._submit("chat_state")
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
            subtitle = "Salut ! Qu’est-ce qu’on fait ?"
            rows = [("Proposer un échange", "begin"), ("Discuter", "chat"), ("À plus tard", "close")]
        elif self.mode == "chat":
            subtitle = "Discussion privée"
            recent = self.messages[-2:]
            lines = tuple(f"{msg['nickname']} · {msg['body']}" for msg in recent)
            rows = [("Phrase rapide", "phrases"), ("Écrire un message", "compose"),
                    ("Lire les messages", "history"), ("Retour", "talk")]
        elif self.mode == "phrases":
            subtitle = "Choisis une phrase"
            rows = [(phrase, ("chat_send", phrase)) for phrase in QUICK_MESSAGES] + [("Retour", "chat")]
        elif self.mode == "compose":
            subtitle = "Écris ton message"
            lines = (self.draft[-38:] + "▏",)
            rows = [("Envoyer", ("chat_send", self.draft))] if self.draft.strip() else []
            rows += [(letters[0] + " – " + letters[-1], ("letters", letters)) for letters in CHARACTER_SETS]
            rows += [("Espace", ("character", " ")), ("Effacer", "erase"), ("Retour", "chat")]
        elif self.mode == "letters":
            subtitle = "Choisis un caractère"
            lines = (self.draft[-38:] + "▏",)
            rows = [(letter, ("character", letter)) for letter in self.letters] + [("Retour", "compose")]
        elif self.mode == "history":
            subtitle = "Messages reçus et envoyés"
            rows = [(f"{msg['nickname']} · {msg['body']}", ("message", msg)) for msg in reversed(self.messages)]
            rows.append(("Retour", "chat"))
        elif self.mode == "message":
            subtitle, pages = self.message_pages
            lines = tuple(pages[self.message_page])
            if self.message_page + 1 < len(pages):
                rows.append(("Suite", ("message_page", 1)))
            if self.message_page:
                rows.append(("Page précédente", ("message_page", -1)))
            rows.append(("Retour", "history"))
        elif self.mode == "inventory":
            subtitle = "Que veux-tu offrir ?"
            rows = [("Un Pokémon de l’équipe", "party"), ("Un Pokémon du PC", "box"), ("Des objets du sac", "items"),
                    ("Retour", "trade")]
            if self.inventory.get("money", 0) > 0:
                rows.insert(3, ("Des Pokédollars", "money"))
        elif self.mode == "money":
            subtitle = "Proposer des Pokédollars"
            lines = (f"Montant : {self.quantity:,} ₽".replace(",", " "),
                     f"Disponible : {self.inventory['money']:,} ₽".replace(",", " "))
            rows = [("Offrir", "offer_money"), (f"Pas de {self.money_step:,} ₽".replace(",", " "), "money_step"),
                    ("Diminuer", "minus_money"), ("Augmenter", "plus_money"),
                    ("Montant maximal", "max_money"), ("Retour", "inventory")]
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
                if (mine or theirs) and trade["me"] not in trade["ready"]:
                    label = "Confirmer l’échange" if mine and theirs else "Accepter le don" if theirs else "Confirmer le don"
                    rows.append((label, "prepare"))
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

    def adjust_money(self, step):
        maximum = min(MAX_MONEY, self.inventory["money"])
        self.quantity = min(maximum, max(1, self.quantity + step * self.money_step))

    def scroll(self, step):
        self.screen()
        if self.options:
            self.index = min(len(self.options) - 1, max(0, self.index + step))

    def back(self):
        previous = {"party": "inventory", "box": "inventory", "items": "inventory", "money": "inventory",
                    "quantity": "items", "inventory": "trade",
                    "chat": "talk", "phrases": "chat", "compose": "chat", "letters": "compose", "history": "chat", "message": "history"}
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
        elif action in ("party", "box", "items", "inventory", "trade", "talk") or isinstance(action, str) and action in CHAT_MODES:
            self.mode = action
            self.index = self.offset = 0
            if action == "chat":
                self.next_poll = 0.0
                self.error = ""
        elif action == "prepare":
            self._submit(action, revision=self.trade["revision"])
        elif action in ("begin", "cancel"):
            self._submit(action)
        elif action == "money":
            self.quantity = self.money_step = 1
            self.mode = "money"
            self.index = self.offset = 0
        elif action == "money_step":
            self.money_step = self.money_step * 10 if self.money_step < 1_000_000 else 1
        elif action == "max_money":
            self.quantity = min(MAX_MONEY, self.inventory["money"])
        elif action in ("minus_money", "plus_money"):
            self.adjust_money(1 if action == "plus_money" else -1)
        elif action == "offer_money":
            self._submit("offer", selection={"kind": "money", "count": self.quantity})
        elif action == "load":
            self._submit("inventory")
        elif action in ("plus", "minus"):
            self.quantity = min(99, self.item["count"], max(1, self.quantity + (1 if action == "plus" else -1)))
        elif action == "offer_item":
            self._submit("offer", selection={"kind": "item", "item": self.item["item"], "count": self.quantity})
        elif action == "erase":
            self.draft = self.draft[:-1]
        elif isinstance(action, tuple):
            kind, entry = action
            if kind == "chat_send":
                self._submit(kind, body=entry.strip())
            elif kind == "letters":
                self.letters = entry
                self.mode = "letters"
                self.index = self.offset = 0
            elif kind == "character":
                if len(self.draft) < 160:
                    self.draft += entry.upper() if not self.draft else entry
                if self.mode == "letters":
                    self.mode = "compose"
                    self.index = self.offset = 0
            elif kind == "message":
                lines = wrap(entry["body"], width=36) or [""]
                self.message_pages = entry["nickname"], [lines[i:i + 3] for i in range(0, len(lines), 3)]
                self.message_page = self.index = self.offset = 0
                self.mode = "message"
            elif kind == "message_page":
                self.message_page += entry
                self.index = self.offset = 0
            elif self.mode == "items":
                self.item, self.quantity = entry, 1
                self.mode = "quantity"
                self.index = self.offset = 0
            else:
                self._submit("offer", selection={"kind": "pokemon", "slot": entry["slot"]})


BUBBLE_FILL = (252, 251, 247)
BUBBLE_EDGE = (106, 113, 127)


def bubble_layout(screen, panel, head):
    left, top, width, height = screen
    panel_width, panel_height = panel
    if head is None:
        return (round(left + (width - panel_width) / 2), round(top + height - panel_height - 4),
                panel_width, panel_height), (0, 0)
    x, y = left + head[0] * width, top + head[1] * height
    above = y - top
    below = top + height - y
    tail_size = max(10, min(29, round(width * 0.036)))
    at_top = above < panel_height + tail_size + 5 and below > above
    total_height = min(panel_height + tail_size, round(height))
    x0 = max(left, min(x - panel_width * 0.62, left + width - panel_width))
    y0 = y + 4 if at_top else y - total_height - 4
    y0 = max(top, min(y0, top + height - total_height))
    return (round(x0), round(y0), panel_width, total_height), (round(x - x0), -tail_size if at_top else tail_size)


class TradeWindow(PartnerNameplate):
    def __init__(self, emulator, choose, scroll):
        self.choose, self.scroll = choose, scroll
        self.content = None
        self.rows = []
        self.footer = None
        self.tail = (0, 0)
        self.unit = 20
        super().__init__(emulator)

    def _hit_test(self, *args):
        return 1

    def _talk(self, hwnd, message, wparam, position):
        y = (position >> 16) & 0xFFFF
        for index, (top, bottom) in enumerate(self.rows):
            if top <= y < bottom:
                self.choose(index)
                return 0
        if self.footer and self.footer[0] <= y < self.footer[0] + self.unit:
            _, right, pages = self.footer
            x = position & 0xFFFF
            if pages[0] and right - 58 <= x < right - 30:
                self.scroll(-4)
            elif pages[1] and right - 30 <= x:
                self.scroll(4)
        return 0

    def _font(self):
        size = min(22, max(12, self.unit - 5))
        if self.font is None or self.font_height != size:
            if self.font is not None:
                self.win.DeleteObject(self.font)
            desc = self.win.LOGFONT()
            desc.lfFaceName = "Segoe UI"
            desc.lfHeight = -size
            desc.lfWeight = 600
            self.font = self.win.CreateFontIndirect(desc)
            self.font_height = size
        return self.font

    def _triangle(self, dc, points, color):
        region = self.win.CreatePolygonRgn(points, self.constants.ALTERNATE)
        brush = self.win.CreateSolidBrush(self.api.RGB(*color))
        try:
            self.win.FillRgn(dc, region, brush)
        finally:
            self.win.DeleteObject(brush)
            self.win.DeleteObject(region)

    def _paint(self, hwnd, *_):
        win, flags = self.win, self.constants
        dc, paint = win.BeginPaint(hwnd)
        previous = None
        try:
            if self.content is None:
                return 0
            _, _, width, height = win.GetClientRect(hwnd)
            title, subtitle, lines, choices, selected, pages = self.content
            tip, tail = self.tail
            unit = self.unit
            top, bottom = max(0, -tail), height - max(0, tail)
            self._fill(dc, (0, 0, width, height), TRANSPARENT_KEY)
            self._fill(dc, (0, top, width, bottom), BUBBLE_EDGE, 19)
            self._fill(dc, (2, top + 2, width - 2, bottom - 2), (220, 224, 229), 16)
            self._fill(dc, (4, top + 4, width - 4, bottom - 4), BUBBLE_FILL, 14)
            if tail:
                tip = min(width - 1, max(0, tip))
                base = min(width - 39, max(39, tip + (14 if tip < width * .75 else -14)))
                edge, point, toward = (bottom - 5, height - 1, 1) if tail > 0 else (top + 5, 0, -1)
                self._triangle(dc, ((base - 18, edge), (base + 18, edge), (tip, point)), BUBBLE_EDGE)
                self._triangle(dc, ((base - 15, edge - toward), (base + 14, edge - toward),
                                    (tip + 2 if tip < base else tip - 2, point - 4 * toward)), BUBBLE_FILL)
            previous = win.SelectObject(dc, self._font())
            win.SetBkMode(dc, flags.TRANSPARENT)

            def text(value, rect, color):
                win.SetTextColor(dc, self.api.RGB(*color))
                win.DrawText(dc, value, -1, rect, flags.DT_LEFT | flags.DT_SINGLELINE | flags.DT_VCENTER |
                             flags.DT_NOPREFIX | flags.DT_END_ELLIPSIS)

            cursor = top + 8
            text(title, (15, cursor, width - 12, cursor + unit), (71, 96, 114))
            cursor += unit
            text(subtitle, (15, cursor, width - 12, cursor + unit), (38, 42, 52))
            cursor += unit
            for line in lines:
                text(line, (15, cursor, width - 12, cursor + unit), (51, 56, 67))
                cursor += unit
            cursor += 2
            self.rows = []
            for index, name in enumerate(choices):
                next_row = cursor + unit
                self.rows.append((cursor, next_row))
                if index == selected:
                    self._fill(dc, (10, cursor, width - 10, next_row - 1), (228, 238, 241), 6)
                    middle = (cursor + next_row) // 2
                    self._triangle(dc, ((16, middle - 4), (16, middle + 4), (22, middle)), (68, 127, 146))
                text(name, (29, cursor, width - 12, next_row), (38, 42, 52))
                cursor = next_row
            self.footer = cursor, width - 8, pages
            text("A Valider  ·  B Retour", (15, cursor, width - (68 if any(pages) else 12), cursor + unit), (91, 101, 117))
            for enabled, offset, arrow in zip(pages, (66, 38), ("▲", "▼")):
                if enabled:
                    left = width - offset
                    self._fill(dc, (left, cursor + 2, left + 25, cursor + unit - 2), (228, 238, 241), 6)
                    text(arrow, (left + 6, cursor, left + 25, cursor + unit), (68, 93, 110))
        finally:
            if previous is not None:
                win.SelectObject(dc, previous)
            win.EndPaint(hwnd, paint)
        return 0

    def show_trade(self, owner, canvas, content, head=None):
        win, flags = self.win, self.constants
        if not (content and owner and canvas and win.IsWindowVisible(canvas)
                and win.IsWindowVisible(owner) and not win.IsIconic(owner)):
            self.hide()
            return
        viewport, menu = self._game_viewport(canvas)
        _, _, width, height = win.GetClientRect(viewport)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        left, top, screen_w, screen_h = upper_screen(width, height - menu, self._read_settings()) or (
            0, 0, width, height - menu)
        if screen_w < 120 or screen_h < 90:
            self.hide()
            return
        rows = 3 + len(content[2]) + len(content[3])
        room_for_tail = max(10, min(29, round(screen_w * 0.036))) if head else 0
        unit = max(10, min(28, round(screen_w / 27), int((screen_h - room_for_tail - 22) / rows)))
        panel_w = min(round(screen_w - 8), 640)
        panel_h = min(round(screen_h - room_for_tail - 4), rows * unit + 15)
        bounds, tail = bubble_layout((origin_x + left, origin_y + top + menu, screen_w, screen_h),
                                     (panel_w, panel_h), head)
        self._open()
        if not self.visible:
            style = win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
            win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style & ~flags.WS_EX_TRANSPARENT)
            win.SetLayeredWindowAttributes(self.hwnd, self.api.RGB(*TRANSPARENT_KEY), 255,
                                           flags.LWA_ALPHA | flags.LWA_COLORKEY)
        after, placed = self._stack(owner)
        changed = (content, bounds, tail, unit) != (self.content, self.bounds, self.tail, self.unit)
        self.content, self.tail, self.unit = content, tail, unit
        if changed or not self.visible or not placed:
            win.SetWindowPos(self.hwnd, after, *bounds, flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW)
            self.bounds = bounds
        if changed or not self.visible:
            win.InvalidateRect(self.hwnd, None, False)
        self.visible = True
        win.PumpWaitingMessages()


SDL_COMMANDS = (("A", "a", 0), ("B", "b", 1), ("Up", "up", 11), ("Down", "down", 12),
                ("Left", "left", 13), ("Right", "right", 14), ("L", "pageup", 9), ("R", "pagedown", 10))


class MelonGamepad:
    def __init__(self, emulator):
        root = Path(getattr(sys, "_MEIPASS", Path(__file__).parent))
        self.settings = Path(emulator).with_name("melonDS.toml")
        self.bindings = {}
        self.device = self.next_check = 0
        self.joystick = self.controller = None
        self.sdl = None
        try:
            sdl = ctypes.CDLL(str(root / "controller_bundle" / "SDL2.dll"))
        except OSError:
            return

        pointer, integer = ctypes.c_void_p, ctypes.c_int
        for name, result, args in (
            ("InitSubSystem", integer, (ctypes.c_uint32,)), ("QuitSubSystem", None, (ctypes.c_uint32,)),
            ("SetHint", integer, (ctypes.c_char_p, ctypes.c_char_p)), ("NumJoysticks", integer, ()),
            ("JoystickOpen", pointer, (integer,)), ("JoystickClose", None, (pointer,)),
            ("JoystickGetAttached", integer, (pointer,)), ("JoystickUpdate", None, ()),
            ("JoystickGetButton", ctypes.c_uint8, (pointer, integer)),
            ("JoystickGetHat", ctypes.c_uint8, (pointer, integer)),
            ("JoystickGetAxis", ctypes.c_int16, (pointer, integer)),
            ("GameControllerOpen", pointer, (integer,)), ("GameControllerClose", None, (pointer,)),
            ("GameControllerGetButton", ctypes.c_uint8, (pointer, integer)),
            ("GameControllerGetAxis", ctypes.c_int16, (pointer, integer)),
        ):
            function = getattr(sdl, "SDL_" + name)
            function.restype = result
            function.argtypes = args
        sdl.SDL_SetHint(b"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", b"1")
        if sdl.SDL_InitSubSystem(0x2000) == 0:
            self.sdl = sdl

    def _disconnect(self):
        if self.controller:
            self.sdl.SDL_GameControllerClose(self.controller)
            self.controller = None
        if self.joystick:
            self.sdl.SDL_JoystickClose(self.joystick)
            self.joystick = None

    def close(self):
        if self.sdl is not None:
            self._disconnect()
            self.sdl.SDL_QuitSubSystem(0x2000)
            self.sdl = None

    def _refresh(self):
        now = time.monotonic()
        if now < self.next_check:
            return
        self.next_check = now + 0.5
        try:
            with self.settings.open("rb") as file:
                config = tomllib.load(file).get("Instance0", {})
        except (OSError, ValueError):
            config = {}
        self.bindings = config.get("Joystick", {})
        count = self.sdl.SDL_NumJoysticks()
        selected = config.get("JoystickID", 0)
        device = selected if type(selected) is int and 0 <= selected < count else 0
        if device != self.device or self.joystick and not self.sdl.SDL_JoystickGetAttached(self.joystick):
            self._disconnect()
        if not self.joystick and count > 0:
            self.device = device
            self.joystick = self.sdl.SDL_JoystickOpen(device)
            if self.joystick:
                self.controller = self.sdl.SDL_GameControllerOpen(device)

    def _mapped(self, binding):
        sdl, joy = self.sdl, self.joystick
        button = binding & 0xFFFF
        if button != 0xFFFF:
            if button & 0x100:
                direction = button & 15
                if sdl.SDL_JoystickGetHat(joy, (button >> 4) & 15) & direction:
                    return True
            elif sdl.SDL_JoystickGetButton(joy, button):
                return True
        if not binding & 0x10000:
            return False
        axis = sdl.SDL_JoystickGetAxis(joy, (binding >> 24) & 15)
        axis_mode = (binding >> 20) & 15
        return axis_mode < 3 and (axis > 16384, axis < -16384, axis > 0)[axis_mode]

    def commands(self):
        if self.sdl is None:
            return None
        sdl = self.sdl
        sdl.SDL_JoystickUpdate()
        self._refresh()
        if not self.joystick:
            return None
        result = set()
        for key, command, standard in SDL_COMMANDS:
            binding = self.bindings.get(key, -1)
            if type(binding) is int and binding >= 0:
                if self._mapped(binding):
                    result.add(command)
            elif self.controller and sdl.SDL_GameControllerGetButton(self.controller, standard):
                result.add(command)
        if self.controller:
            x, y = (sdl.SDL_GameControllerGetAxis(self.controller, axis) for axis in (0, 1))
            result.update(stick_directions(x, -y))
        elif not any(type(self.bindings.get(key)) is int and self.bindings[key] >= 0 for key, _, _ in SDL_COMMANDS):
            return None
        return result


class JoystickState(ctypes.Structure):
    _fields_ = [(name, ctypes.c_uint32) for name in
                ("size", "flags", "x", "y", "z", "r", "u", "v", "buttons", "button", "pov", "reserved1", "reserved2")]


def stick_directions(x, y):
    return {name for name, value in (("up", y), ("down", -y), ("left", -x), ("right", x)) if value >= 18000}


class Gamepad:
    def __init__(self):
        from shiny4 import _xinput, _XS

        self.xinput, self.pad_state = _xinput(), _XS
        self.winmm = ctypes.WinDLL("winmm")
        self.devices = min(self.winmm.joyGetNumDevs(), 16)

    def commands(self):
        commands = set()
        connected = False
        if self.xinput is not None:
            for index in range(4):
                state = self.pad_state()
                if self.xinput.XInputGetState(index, ctypes.byref(state)):
                    continue
                connected = True
                commands.update(stick_directions(state.g.lx, state.g.ly))
                commands.update(command for flag, command in ((0x1000, "a"), (0x2000, "b"),
                                (1, "up"), (2, "down"), (4, "left"), (8, "right"),
                                (0x100, "pageup"), (0x200, "pagedown")) if state.g.b & flag)
        if not connected:
            for index in range(self.devices):
                state = JoystickState(size=ctypes.sizeof(JoystickState), flags=0xCF)
                if self.winmm.joyGetPosEx(index, ctypes.byref(state)):
                    continue
                commands.update(stick_directions(state.x - 32767, 32767 - state.y))
                commands.update(command for button, command in ((1, "a"), (2, "b"),
                                (16, "pageup"), (32, "pagedown")) if state.buttons & button)
                if state.pov < 36000:
                    angle = state.pov
                    commands.update(command for command, center in (("up", 0), ("right", 9000),
                                    ("down", 18000), ("left", 27000))
                                    if abs((angle - center + 18000) % 36000 - 18000) <= 4500)
        return commands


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
        self.focused = False
        self.repeats = {}
        self.gamepad = Gamepad()
        self.melon_pad = MelonGamepad(emulator)

    def click(self, peer):
        self.click_peer = peer

    def _commands(self, active):
        result = self.melon_pad.commands()
        if result is None:
            result = self.gamepad.commands()
        for mask, key in ((0x41, "a"), (0x58, "a"), (0x0D, "a"), (0x42, "b"), (0x5A, "b"), (0x1B, "b"),
                          (0x26, "up"), (0x28, "down"), (0x25, "left"), (0x27, "right"),
                          (0x21, "pageup"), (0x22, "pagedown")):
            if active and self.keys.GetAsyncKeyState(mask) & 0x8000:
                result.add(key)
        if not active and self.input_reader is not None:
            try:
                value = self.input_reader()
                if 0 <= value <= 0xFFF and value & 1 == 0:
                    result.add("a")
            except Exception:
                self.input_reader = None
        return result

    def _pressed(self, now, current, active, ours):
        stable = active == self.was_active and self.focused and ours
        pressed = current - self.last if stable else set()
        if active:
            for key in ("up", "down", "left", "right", "pageup", "pagedown"):
                if key not in current:
                    self.repeats.pop(key, None)
                elif not stable or key in pressed:
                    self.repeats[key] = now + 0.32
                elif now >= self.repeats.get(key, now + 1):
                    pressed.add(key)
                    self.repeats[key] = now + 0.095
        else:
            self.repeats.clear()
        self.last, self.was_active, self.focused = current, active, ours
        return pressed

    def step(self, now, owner, canvas, embedded, local, peers, friends, heads=None):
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
            self.focused = False
            self.repeats.clear()
            return
        foreground = win.GetForegroundWindow()
        ours = bool(foreground and win.GetAncestor(foreground, 2) in
                    (win.GetAncestor(owner, 2), win.GetAncestor(canvas, 2)))
        near = nearby_partners(local, peers, friends, facing=False)
        active = self.menu.active is not None
        current = self._commands(active) if ours else set()
        pressed = self._pressed(now, current, active, ours)
        clicked, self.click_peer = self.click_peer, None
        if ours and not active:
            if clicked:
                partner = nearby_partner(local, {clicked: peers.get(clicked)}, friends, facing=False)
                if partner:
                    self.menu.open(partner, self.menu.invitations.get(partner[0]))
            elif "a" in pressed:
                partner = nearby_partner(local, peers, friends)
                if partner:
                    self.menu.open(partner, self.menu.invitations.get(partner[0]))
        elif active and ours:
            if "b" in pressed:
                self.menu.back()
            elif "a" in pressed:
                self.menu.choose()
            elif self.menu.mode == "money" and pressed & {"left", "right"}:
                self.menu.adjust_money(1 if "right" in pressed else -1)
            elif self.menu.mode == "quantity" and pressed & {"left", "right"}:
                step = 1 if "right" in pressed else -1
                self.menu.quantity = min(99, self.menu.item["count"], max(1, self.menu.quantity + step))
            else:
                for key, step in (("up", -1), ("down", 1), ("pageup", -4), ("pagedown", 4)):
                    if key in pressed:
                        self.menu.scroll(step)
                        break
        self.menu.tick(now, near if ours else ())
        head = heads.get(self.menu.active[0]) if heads and self.menu.active else None
        self.window.show_trade(owner, canvas, self.menu.screen(), head)

    def close(self):
        self.menu.shutdown()
        self.scan_worker.shutdown(wait=False, cancel_futures=True)
        self.melon_pad.close()
        self.window.close()
