from concurrent.futures import ThreadPoolExecutor
import ctypes
from pathlib import Path
import sys
import time
import tomllib
from textwrap import wrap

from bw2_coop_nameplate import BATTLE_GROUP, BATTLE_GROUP_LABEL, PartnerNameplate, TRANSPARENT_KEY, lower_screen, upper_screen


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
    "battle_group_unavailable": "Le tchat du combat est indisponible.",
}


class TradeDialogue:
    def __init__(self, request, lock, unlock, lock_chat=None):
        self.request, self.lock, self.unlock = request, lock, unlock
        self.lock_chat = lock_chat or lock
        self.direct_chat = False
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
        self.invitation_deadlines = {}
        self.probe_index = 0
        self.next_probe = 0.0

    def open(self, partner, trade=None, *, chat=False):
        if not partner:
            return False
        if self.active:
            if chat and self.direct_chat:
                self.job = self.queued = None
            elif trade is None or (self.mode != "talk" and self.mode not in CHAT_MODES):
                return False
            elif self.direct_chat:
                self.close()
                if not self.lock():
                    return False
            else:
                self.queued = None
        elif not (self.lock_chat() if chat else self.lock()):
            return False
        self.active, self.trade = partner, trade
        self.direct_chat = chat
        self.mode = "chat" if chat else "talk" if trade is None else "trade"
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
            if self.job[0] in ("state", "chat_state", "probe_state") and kind != self.job[0]:
                self.queued = kind, data
            return
        selected = partner or self.active
        self.job = kind, selected, self.worker.submit(self.request, kind.removeprefix("probe_"), selected[0], **data)

    def tick(self, now, participants=()):
        present = {peer for peer, _ in participants}
        for peer, deadline in tuple(self.invitation_deadlines.items()):
            if peer not in present or now >= deadline:
                self.invitations.pop(peer, None)
                self.invitation_deadlines.pop(peer, None)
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
                    peer = selected[0]
                    notifying = False
                    if trade and trade["phase"] == "open":
                        inviter = trade.get("inviter")
                        notifying = inviter == peer or (inviter is None and peer in trade["offers"]
                                                       and trade["me"] not in trade["offers"])
                    if peer in present and notifying:
                        self.invitations[peer] = trade
                        self.invitation_deadlines[peer] = now + 15.0
                    else:
                        self.invitations.pop(peer, None)
                        self.invitation_deadlines.pop(peer, None)
                elif selected == self.active:
                    if kind not in ("state", "chat_state") or kind == "chat_state" and self.error == "Discussion indisponible.":
                        self.error = ""
                    if kind.startswith("chat_"):
                        self.messages = result.get("messages", [])
                        if kind == "chat_send" and self.mode in CHAT_MODES:
                            self.draft = ""
                            self.mode = "chat"
                    elif kind == "inventory":
                        self.inventory = result
                        self.mode = "inventory"
                    else:
                        self.trade = result.get("trade")
                        if not self.trade or self.trade["phase"] != "open":
                            self.invitations.pop(selected[0], None)
                            self.invitation_deadlines.pop(selected[0], None)
                        if self.trade and self.trade.get("evolution"):
                            self.evolution = self.trade["evolution"]["name"]
                        if kind != "state":
                            self.mode = "trade"
                    if kind not in ("state", "chat_state"):
                        self.index = self.offset = 0
            if kind == "probe_state":
                self.next_probe = now + 0.9
            else:
                self.next_poll = now + (1.7 if kind.startswith("chat_") else 0.65)
        if self.job is None and self.queued is not None:
            kind, data = self.queued
            self.queued = None
            self._submit(kind, **data)
        if self.job is not None:
            return
        if self.active and self.mode == "trade" and now >= self.next_poll:
            self._submit("state")
        elif participants and now >= self.next_probe:
            self._submit("probe_state", participants[self.probe_index % len(participants)])
            self.probe_index += 1
        elif self.active and self.mode == "chat" and now >= self.next_poll:
            self._submit("chat_state")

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
            subtitle = f"Tu t’approches de {title}."
            lines = ("Qu’est-ce qu’on fait ?",)
            rows = [("Proposer un échange", "begin"), ("Discuter", "chat"), ("À plus tard", "close")]
        elif self.mode == "chat":
            subtitle = "Tous les spectateurs" if self.active[0] == BATTLE_GROUP else f"Discussion avec {title}"
            recent = self.messages[-2:]
            lines = tuple(f"{msg['nickname']} · {msg['body']}" for msg in recent)
            rows = [("Phrase rapide", "phrases"), ("Écrire un message", "compose"),
                    ("Lire les messages", "history"), ("Fermer", "close") if self.direct_chat else ("Retour", "talk")]
        elif self.mode == "phrases":
            subtitle = "Choisis une phrase"
            rows = [(phrase, ("chat_send", phrase)) for phrase in QUICK_MESSAGES] + [("Retour", "chat")]
        elif self.mode == "compose":
            subtitle = "Écris ton message · Entrée pour envoyer"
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
            if trade["phase"] == "open" and not mine and trade.get("inviter") == self.active[0]:
                if theirs:
                    offered = theirs["name"].replace(" ₽", " Pokédollars") if theirs["kind"] == "money" else self._label(theirs)
                    subtitle, lines = f"{title} t’offre {offered}.", ("Tu veux accepter son don ?",)
                else:
                    subtitle, lines = f"{title} veut faire un échange.", ("Tu veux regarder son offre ?",)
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
        if self.mode in {"talk", "chat"} and self.active[0] in self.invitations:
            rows.insert(0, ("Voir la demande d’échange", "invitation"))
        if self.error:
            lines += (self.error,)
        elif pending:
            lines += ("Un instant…",)
        self.options = rows
        self.index = min(self.index, max(0, len(rows) - 1))
        self.offset = min(self.index, max(self.offset, self.index - 3))
        pages = self.offset > 0, self.offset + 4 < len(rows)
        return title, subtitle, lines, tuple(label for label, _ in rows[self.offset:self.offset + 4]), self.index - self.offset, pages

    def type_character(self, char):
        if self.mode != "compose" or not self.active:
            return
        if char == "\r":
            if self.draft.strip():
                self._submit("chat_send", body=self.draft.strip())
        elif char == "\x1b":
            self.back()
        elif char == "\b":
            self.draft = self.draft[:-1]
        elif char.isprintable() and len(self.draft) < 160:
            self.draft += char

    def adjust_money(self, step):
        maximum = min(MAX_MONEY, self.inventory["money"])
        self.quantity = min(maximum, max(1, self.quantity + step * self.money_step))

    def scroll(self, step):
        self.screen()
        if self.options:
            self.index = min(len(self.options) - 1, max(0, self.index + step))

    def back(self):
        if self.direct_chat and self.mode == "chat":
            self.close()
            return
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
        elif action == "invitation":
            if trade := self.invitations.get(self.active[0]):
                self.open(self.active, trade)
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


class TradeWindow(PartnerNameplate):
    def __init__(self, emulator, choose, scroll, type_character):
        self.choose, self.scroll, self.type_character = choose, scroll, type_character
        self.content = self.dib = None
        self.hits = ()
        self.text_box = self.block = None
        self.size = (1, 1)
        self.writing = False
        self.return_focus = None
        self.surrogate = ""
        super().__init__(emulator, {0x0102: self._character})

    def _action_at(self, x, y):
        return next((action for x0, y0, x1, y1, action in self.hits if x0 <= x < x1 and y0 <= y < y1), None)

    def _hit_test(self, hwnd, message, wparam, position):
        if not self.bounds:
            return -1
        x, y = ctypes.c_int16(position & 0xFFFF).value, ctypes.c_int16((position >> 16) & 0xFFFF).value
        left, top, _, _ = self.bounds
        box = self.text_box
        in_text = self.writing and box is not None and box[0] <= x - left < box[2] and box[1] <= y - top < box[3]
        block = self.block
        if block is not None and block[0] <= x - left < block[2] and block[1] <= y - top < block[3]:
            return 1
        return 1 if in_text or self._action_at(x - left, y - top) is not None else -1

    def _talk(self, hwnd, message, wparam, position):
        action = self._action_at(position & 0xFFFF, (position >> 16) & 0xFFFF)
        if isinstance(action, int):
            self.choose(action)
        elif action is not None:
            self.scroll(-4 if action == "previous" else 4)
        return 0

    def _character(self, hwnd, message, value, lparam):
        if not self.writing or self.win.GetFocus() != hwnd:
            return 0
        if 0xD800 <= value <= 0xDBFF:
            self.surrogate = chr(value)
            return 0
        if 0xDC00 <= value <= 0xDFFF:
            if self.surrogate:
                char = (self.surrogate + chr(value)).encode("utf-16-le", "surrogatepass").decode("utf-16-le")
                self.type_character(char)
        elif 0 <= value <= 0xFFFF:
            self.type_character(chr(value))
        self.surrogate = ""
        return 0

    def set_writing(self, writing, fallback=None):
        if writing == self.writing or not self.hwnd:
            return
        win, flags = self.win, self.constants
        self.writing = writing
        self.surrogate = ""
        if writing:
            self.return_focus = win.GetForegroundWindow() or fallback
        elif win.GetForegroundWindow() == self.hwnd and self.return_focus and win.IsWindow(self.return_focus):
            try:
                win.SetForegroundWindow(self.return_focus)
            except win.error:
                pass
        style = win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
        win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style & ~0x08000000 if writing else style | 0x08000000)
        if writing:
            try:
                win.SetForegroundWindow(self.hwnd)
                win.SetFocus(self.hwnd)
            except win.error:
                pass
        else:
            self.return_focus = None

    def hide(self):
        self.set_writing(False)
        super().hide()

    def _paint(self, hwnd, *_):
        dc, paint = self.win.BeginPaint(hwnd)
        try:
            if self.dib is not None:
                self.dib.draw(dc, (0, 0, *self.size))
        finally:
            self.win.EndPaint(hwnd, paint)
        return 0

    def _dialogue_screens(self, width, height):
        settings = self._read_settings()
        upper = upper_screen(width, height, settings)
        return upper, lower_screen(width, height, settings) if upper else None

    def show_trade(self, owner, canvas, content, head=None):
        win, flags = self.win, self.constants
        if not (content and owner and canvas and win.IsWindowVisible(canvas)
                and win.IsWindowVisible(owner) and not win.IsIconic(owner)):
            self.hide()
            return
        from PIL import Image, ImageWin
        from coop_dialogue_ds import DS_SIZE, draw_dialogue, draw_lower, draw_upper, project_head

        viewport, menu = self._game_viewport(canvas)
        _, _, width, height = win.GetClientRect(viewport)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        upper, lower = self._dialogue_screens(width, height - menu)
        if upper is None:
            upper = (0, 0, width, height - menu)
        if upper[2] < 120 or upper[3] < 90:
            self.hide()
            return
        factor = min(upper[2] / DS_SIZE[0], upper[3] / DS_SIZE[1])
        size = tuple(round(axis * factor) for axis in DS_SIZE)
        spots = [(round(x + (w - size[0]) / 2), round(y + (h - size[1]) / 2)) for x, y, w, h in
                 ((upper,) if lower is None else (upper, lower))]
        left, top = min(x for x, _ in spots), min(y for _, y in spots)
        spots = [(x - left, y - top) for x, y in spots]
        full = (max(x for x, _ in spots) + size[0], max(y for _, y in spots) + size[1])
        bounds = (origin_x + left, origin_y + menu + top, *full)
        frame = content, project_head(head), size, tuple(spots)
        changed = frame != self.content
        if changed:
            scale_x, scale_y = size[0] / DS_SIZE[0], size[1] / DS_SIZE[1]

            def place(box, spot):
                return (round(spot[0] + box[0] * scale_x), round(spot[1] + box[1] * scale_y),
                        round(spot[0] + box[2] * scale_x), round(spot[1] + box[3] * scale_y))

            canvas_image = Image.new("RGB", full, TRANSPARENT_KEY)
            if len(spots) == 2:
                top_image, text_box = draw_upper(content, frame[1])
                bottom_image, hits = draw_lower(content)
                canvas_image.paste(top_image.resize(size, Image.Resampling.NEAREST), spots[0])
                canvas_image.paste(bottom_image.resize(size, Image.Resampling.NEAREST), spots[1])
                self.text_box = place(text_box, spots[0])
                self.hits = tuple((*place(box[:4], spots[1]), box[4]) for box in hits)
                self.block = (*spots[1], spots[1][0] + size[0], spots[1][1] + size[1])
            else:
                self.block = None
                image, hits = draw_dialogue(content, frame[1])
                canvas_image.paste(image.resize(size, Image.Resampling.NEAREST), spots[0])
                self.text_box = place((0, 0, 256, 54), spots[0])
                self.hits = tuple((*place(box[:4], spots[0]), box[4]) for box in hits)
            self.dib = ImageWin.Dib(canvas_image)
            self.content, self.size = frame, full
        self._open()
        if not self.visible:
            style = win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
            win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style & ~flags.WS_EX_TRANSPARENT)
            win.SetLayeredWindowAttributes(self.hwnd, self.api.RGB(*TRANSPARENT_KEY), 255,
                                           flags.LWA_ALPHA | flags.LWA_COLORKEY)
        after, placed = self._stack(owner)
        if bounds != self.bounds or not self.visible or not placed:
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
    window_class = TradeWindow

    def __init__(self, emulator, request, lock, unlock, scan):
        self.input_reader = None
        self.mapping = None
        self.request = request
        self.menu = TradeDialogue(request, lambda: lock(self.mapping), unlock,
                                  lock_chat=lambda: lock(self.mapping, needs_field=False))
        self.window = self.window_class(emulator, self.menu.choose, self.menu.scroll, self.menu.type_character)
        self.emulator = emulator
        self.chat_notice = None
        self.chat_peer = None
        self.battle_peer = None
        self.battle_reply = False
        self.battle_drafts = {}
        self.inbox_call = None
        self.next_inbox = 0.0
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

    def _click_partner(self, clicked, local, peers, friends):
        return nearby_partner(local, {clicked: peers.get(clicked)}, friends, facing=False)

    def _wants_focus(self):
        return self.menu.mode == "compose"

    def _poll_inbox(self, now, fresh_at, participants):
        if self.inbox_call is not None and self.inbox_call.done():
            self.inbox_call = None
        if participants and self.inbox_call is None and now - fresh_at >= 6.0 and now >= self.next_inbox:
            self.next_inbox = now + 5.0
            self.inbox_call = self.menu.worker.submit(self.request, "chat_inbox", None)

    def _show_chat_notice(self, owner, canvas, friends, unread):
        pending = next((peer for peer in friends if unread.get(peer, 0) > 0), None)
        if self.menu.active or not pending:
            if self.chat_notice is not None:
                self.chat_notice.hide()
            return
        if self.chat_notice is None:
            self.chat_notice = PartnerNameplate(self.emulator)
        name = f"Message · {friends[pending]}"
        try:
            self.chat_notice.show(owner, canvas, (0.5, 0.14), name, on_talk=lambda: self._click_chat(pending),
                                  clamp_to_screen=True)
        except self.chat_notice.win.error:
            self.chat_notice.close()
            self.chat_notice = None

    def reply_in_battle(self, peer):
        self.battle_peer = peer

    def _click_chat(self, peer):
        self.chat_peer = peer

    def _commands(self, active):
        result = self.melon_pad.commands()
        if result is None:
            result = self.gamepad.commands()
        typing = self.menu.mode == "compose"
        for mask, key in ((0x41, "a"), (0x58, "a"), (0x0D, "a"), (0x42, "b"), (0x5A, "b"), (0x1B, "b"),
                          (0x26, "up"), (0x28, "down"), (0x25, "left"), (0x27, "right"),
                          (0x21, "pageup"), (0x22, "pagedown")):
            if active and (not typing or key not in ("a", "b")) and self.keys.GetAsyncKeyState(mask) & 0x8000:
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

    def step(self, now, owner, canvas, embedded, local, peers, friends, heads=None, *, inbox=(0.0, None), spectate=None, in_battle=False):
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
            if self.chat_notice is not None:
                self.chat_notice.hide()
            self.last.clear()
            self.focused = False
            self.repeats.clear()
            return
        if in_battle:
            peer, self.battle_peer = self.battle_peer, None
            self.click_peer = self.chat_peer = None
            if self.chat_notice is not None:
                self.chat_notice.hide()
            if self.menu.active and not self.battle_reply:
                self.menu.close()
            if peer in friends or peer == BATTLE_GROUP:
                if self.menu.active:
                    self.battle_drafts[self.menu.active[0]] = self.menu.draft
                if not self.menu.active or self.menu.active[0] != peer:
                    name = BATTLE_GROUP_LABEL if peer == BATTLE_GROUP else friends[peer]
                    self.battle_reply = self.menu.open((peer, name), chat=True)
                    if self.battle_reply:
                        self.menu.draft = self.battle_drafts.get(peer, "")
                if self.battle_reply and peer != BATTLE_GROUP:
                    self.menu.mode = "compose"
                    self.menu.index = self.menu.offset = 0
            if not self.menu.active:
                self.battle_reply = False
                self.window.hide()
                self.focused = False
                return
            unread = {}
        else:
            self.battle_peer = None
            if self.battle_reply:
                self.menu.close()
                self.battle_reply = False
            self.battle_drafts.clear()
            fresh_at, unread = inbox
            unread = unread or {}
            self._poll_inbox(now, fresh_at, friends)
        foreground = win.GetForegroundWindow()
        ours = bool(foreground and (foreground == self.window.hwnd or win.GetAncestor(foreground, 2) in
                    (win.GetAncestor(owner, 2), win.GetAncestor(canvas, 2))))
        active = self.menu.active is not None
        current = self._commands(active) if ours else set()
        pressed = self._pressed(now, current, active, ours)
        clicked, self.click_peer = self.click_peer, None
        chat_peer, self.chat_peer = self.chat_peer, None
        invited = self.menu.invitations.get(clicked)
        if clicked in friends and invited:
            self.menu.open((clicked, friends[clicked]), invited)
        elif not active and (ours or chat_peer in friends):
            if chat_peer in friends:
                self.menu.open((chat_peer, friends[chat_peer]), chat=True)
            elif clicked:
                partner = self._click_partner(clicked, local, peers, friends)
                if partner:
                    self.menu.open(partner)
            elif "a" in pressed:
                partner = nearby_partner(local, peers, friends)
                if partner:
                    if spectate and peers[partner[0]].get("battle"):
                        spectate(partner[0])
                    else:
                        invitation = self.menu.invitations.get(partner[0])
                        self.menu.open(partner, invitation)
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
        self.menu.tick(now, () if in_battle else tuple(friends.items()))
        head = heads.get(self.menu.active[0]) if heads and self.menu.active else None
        self.window.show_trade(owner, canvas, self.menu.screen(), head)
        self.window.set_writing(self.window.visible and self.menu.active is not None and self._wants_focus(), owner)
        if not in_battle:
            self._show_chat_notice(owner, canvas, friends, unread)

    def close(self):
        self.menu.shutdown()
        self.scan_worker.shutdown(wait=False, cancel_futures=True)
        self.melon_pad.close()
        self.window.close()
        if self.chat_notice is not None:
            self.chat_notice.close()
