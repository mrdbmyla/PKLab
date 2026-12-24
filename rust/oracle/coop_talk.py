import contextlib
import hashlib
import json
import os
import random
import sys
import types
import unicodedata

ROOT = r"C:\pkmn"
sys.path.insert(0, os.path.join(ROOT, "rust", "oracle", "relay_site"))
import garde  # noqa: E402

sys.path.insert(0, os.path.join(ROOT, "app"))
import bw2_coop_nameplate as plate  # noqa: E402
import coop_dialogue_any  # noqa: E402
import coop_dialogue_ds as ds  # noqa: E402
import coop_talk  # noqa: E402
import coop_trade_dialogue as dialogue  # noqa: E402

assert garde.watch

FRIENDS = [("ami1", "Mourad"), ("ami2", "gaby"), ("ami3", "Élise-Anne"), (plate.BATTLE_GROUP, plate.BATTLE_GROUP_LABEL)]
WORDS = ["Salut", "ça va ?", "un-deux", "a--b", "Pokémon", "  ", "x" * 50, "l’échange", "très-très-long", "-", "--", "東京",
         "\t", "\n", "1-2", "ab-cd-ef", "o-o-o", "\u00a0", "fin."]
ERRORS = [*dialogue.ERRORS, "inconnu", "", "timeout"]
CLOSED = "ferme"


def compact(value):
    return json.dumps(value, separators=(",", ":"))


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()[:12]


class Future:
    def __init__(self):
        self.state = None

    def done(self):
        return self.state is not None

    def result(self):
        good, value = self.state
        if good:
            return value
        raise RuntimeError(value)


class Worker:
    def __init__(self):
        self.calls, self.pending, self.count = [], [], 0

    def submit(self, call, kind, peer, **data):
        self.count += 1
        future = Future()
        self.pending.append((self.count, kind, peer, future))
        self.calls.append([self.count, kind, peer, data])
        return future

    def take(self):
        calls, self.calls = self.calls, []
        return calls

    def shutdown(self, **_):
        pass


def words(rng, most=9):
    return " ".join(rng.choice(WORDS) for _ in range(rng.randrange(most)))


def an_offer(rng):
    kind = rng.choice(("pokemon", "item", "money"))
    name = {"pokemon": rng.choice(("Pikachu", "Évoli", "M. Mime")), "item": "Potion", "money": "12 000 ₽"}[kind]
    return {"kind": kind, "name": name, "count": rng.choice((1, 3, 99)), "shiny": rng.choice((True, False))}


def a_trade(rng, peer):
    offers = {}
    if rng.random() < .5:
        offers["moi"] = an_offer(rng)
    if rng.random() < .6:
        offers[peer] = an_offer(rng)
    trade = {"phase": rng.choice(("open", "open", "open", "applying", "done", "cancelled")), "me": "moi", "offers": offers,
             "ready": rng.choice(([], [], ["moi"], [peer], ["moi", peer])), "revision": rng.randrange(50),
             "inviter": rng.choice((None, peer, peer, "moi"))}
    if rng.random() < .2:
        trade["evolution"] = {"name": "Mackogneur"}
    if rng.random() < .15:
        trade["liveApplied"] = True
    return trade


def an_answer(rng, kind, peer):
    if kind.startswith("chat_"):
        return {"messages": [{"nickname": rng.choice(("Mourad", "Moi")), "body": words(rng)} for _ in range(rng.randrange(7))]}
    if kind == "inventory":
        slots = [f"{rng.choice('pb')}:{i}" for i in range(rng.randrange(12))]
        return {"money": rng.choice((0, 1, 7, 1234, 9_999_999, 123_456_789, 10 ** 25)),
                "items": [{"item": i, "name": f"Objet {i}", "count": rng.choice((1, 5, 99, 300))} for i in range(rng.randrange(7))],
                "pokemon": [{"slot": slot, "name": f"Mon {slot}", "shiny": rng.random() < .3} for slot in slots]}
    return {"trade": a_trade(rng, peer) if rng.random() < .9 else None}


def damage(rng, value):
    holders = []

    def visit(found):
        if isinstance(found, (dict, list)) and found:
            holders.append(found)
            for item in (found.values() if isinstance(found, dict) else found):
                visit(item)

    visit(value)
    if not holders:
        return value
    holder = rng.choice(holders)
    key = rng.choice(list(holder)) if isinstance(holder, dict) else rng.randrange(len(holder))
    if rng.random() < .4:
        del holder[key]
    else:
        choices = (None, "", "texte", 12, {}, []) if key not in ("money", "count", "nickname", "body", "name") else (None, "", "abc")
        if key in ("money", "count"):
            choices = (0, -5, 10 ** 30)
        holder[key] = rng.choice(choices)
    return value


def reply(rng, kind, peer):
    if rng.random() < .15:
        return False, rng.choice(ERRORS)
    value = an_answer(rng, kind, peer)
    if rng.random() < .25:
        value = damage(rng, value)
    return True, value


def answer_op(rng, worker):
    if not worker.pending:
        return None
    number, kind, peer, future = worker.pending.pop(0 if rng.random() < .8 else -1)
    good, value = reply(rng, kind, peer)
    future.state = good, value
    return [number, good, json.loads(json.dumps(value))]


FIELDS = {"queued": "demande gardée", "job": "sondage annulé", "mode": "page changée", "draft": "brouillon changé"}
LEFT_OUT = dict.fromkeys(("choix", "exclus", "erreur", *FIELDS.values()), 0)


def choose(menu, row):
    if menu.active is not None:
        return menu.choose(row)
    kept, touched = dict(vars(menu)), []
    try:
        menu.choose(row)
    except TypeError:
        touched.append("erreur")
    touched += [name for field, name in FIELDS.items() if getattr(menu, field) != kept[field]]
    vars(menu).update(kept)
    for name in ("choix", *(["exclus"] if touched else []), *touched):
        LEFT_OUT[name] += 1


def plain(found):
    if found is None:
        return None
    if not isinstance(found[1], str):
        raise TypeError("sous-titre que le dessin Python refuse")
    return [found[0], found[1], list(found[2]), list(found[3]), found[4], list(found[5])]


def screen_of(menu):
    return plain(menu.screen())


def menu_run(seed, steps):
    rng = random.Random(f"menu {seed}")
    allowed = {"lock": True, "chat": True}
    menu = dialogue.TradeDialogue(None, lambda: allowed["lock"], lambda: None, lambda: allowed["chat"])
    menu.worker = worker = Worker()
    now, out = 0.0, []
    for _ in range(steps):
        kind = rng.choices(("open", "choose", "scroll", "back", "type", "money", "answer", "tick", "close"),
                           (6 if menu.active is None else 1, 26, 8, 3, 6, 2, 18, 22, .3))[0]
        op = [kind]
        if kind == "open":
            peer = rng.choice(FRIENDS)
            trade = a_trade(rng, peer[0]) if rng.random() < .4 else None
            op += [*peer, trade, rng.random() < .4, rng.random() < .9, rng.random() < .9]
        elif kind == "choose":
            op.append(rng.choice((None, 0, 0, 1, 1, 2, 2, 3, 3, 4, 9)))
        elif kind == "scroll":
            op.append(rng.choice((-4, -1, 1, 1, 1, 4, 4)))
        elif kind == "type":
            op.append(rng.choice(["\r", "\b", "\x1b", " ", "\t", "\u200b", "\u00a0", "é", "東", "😀", "'", '"', "\\", *"abcXYZ"]))
        elif kind == "money":
            if menu.mode != "money":
                continue
            op.append(rng.choice((-1, 1, 1)))
        elif kind == "answer":
            found = answer_op(rng, worker)
            if found is None:
                continue
            op += found
        elif kind == "tick":
            now += rng.choice((0.0, .1, .3, .7, 1.8, 16.0))
            op += [now, FRIENDS[:rng.randrange(4)]]
        crashed = False
        try:
            if kind == "open":
                allowed["lock"], allowed["chat"] = op[5:]
                menu.open((op[1], op[2]), op[3], chat=op[4])
            elif kind == "choose":
                choose(menu, op[1])
            elif kind == "scroll":
                menu.scroll(op[1])
            elif kind == "back":
                menu.back()
            elif kind == "type":
                for _ in range(rng.choice((1, 1, 30))):
                    menu.type_character(op[1])
                    op.append(op[1])
                op.pop()
            elif kind == "money":
                menu.adjust_money(op[1])
            elif kind == "tick":
                menu.tick(op[1], op[2])
            elif kind == "close":
                menu.close()
            state = compact([screen_of(menu), worker.take(), menu.active is not None, menu.draft])
        except Exception:
            crashed, state = True, CLOSED
        out.append([op, state])
        if crashed:
            break
    return out


class Notice:
    shown = None

    def __init__(self, _):
        self.win = types.SimpleNamespace(error=OSError)
        Notice.shown = None

    def show(self, owner, canvas, spot, name, on_talk, clamp_to_screen):
        Notice.shown = name, on_talk

    def hide(self):
        Notice.shown = None


class Window:
    hwnd = 7

    def __init__(self):
        self.visible = self.writing = False
        self.content = None
        self.front = 7
        self.win = types.SimpleNamespace(GetForegroundWindow=lambda: self.front, GetAncestor=lambda hwnd, _: hwnd)

    def show_trade(self, owner, canvas, content, head):
        self.visible, self.content = content is not None, content

    def set_writing(self, writing, owner=None):
        self.writing = writing

    def hide(self):
        self.visible = self.writing = False
        self.content = None


KEYS = ["a", "b", "up", "down", "left", "right", "pageup", "pagedown"]
CODES = [0x0D, 0x42, 0x26, 0x28, 0x25, 0x27, 0x21, 0x22]


def bits(keys):
    return sum(1 << KEYS.index(key) for key in keys)


def a_pose(rng):
    return {"zone": rng.choice((1, 1, 1, 2)), "x": rng.randrange(-3, 4) * 32768 + rng.choice((0, 0, 8192, 1)),
            "z": rng.randrange(-3, 4) * 32768, "height": rng.choice((0, 0, 0, 32768, 40000)),
            "facing": rng.randrange(4), "battle": rng.random() < .1}


def runtime_run(seed, steps, anywhere):
    rng = random.Random(f"runtime {seed}")
    allowed = {"lock": True, "chat": True}
    base = coop_dialogue_any.GenericTradeRuntime if anywhere else dialogue.TradeRuntime
    run = object.__new__(base)
    run.engine = "mgba"
    run.request = None
    run.menu = dialogue.TradeDialogue(None, lambda: allowed["lock"], lambda: None, lambda: allowed["chat"])
    run.menu.worker = worker = Worker()
    run.window = window = Window()
    run.emulator = run.scanner = run.chat_notice = run.chat_peer = run.battle_peer = run.click_peer = run.inbox_call = None
    run.battle_reply = run.was_active = run.focused = False
    run.battle_drafts, run.repeats, run.last, run.next_inbox = {}, {}, set(), 0.0
    held, pad, game = set(), set(), False
    run.keys = types.SimpleNamespace(GetAsyncKeyState=lambda code: 0x8000 if code in {CODES[KEYS.index(k)] for k in held} else 0)
    run.melon_pad = types.SimpleNamespace(commands=lambda: set(pad))
    Notice.shown = None
    now, out, in_battle = 10.0, [], False
    local = a_pose(rng)
    friends = dict(FRIENDS[:3])
    for _ in range(steps):
        now += rng.choice((.016, .05, .1, .33, 2.0))
        if rng.random() < .04:
            in_battle = not in_battle
        if rng.random() < .1:
            friends = dict(rng.sample(FRIENDS[:3], rng.randrange(1, 4)))
        local = a_pose(rng) if rng.random() < .3 else local
        peers = {peer: a_pose(rng) if rng.random() < .9 else None for peer in ("ami1", "ami2", "ami3", "inconnu") if rng.random() < .8}
        held = {key for key in KEYS if rng.random() < (.12 if key not in held else .6)}
        if "b" in held and rng.random() < .7:
            held.discard("b")
        pad = {key for key in KEYS if rng.random() < .03}
        game = rng.random() < .2
        allowed["lock"], allowed["chat"] = rng.random() < .95, rng.random() < .95
        presses, typed = [], []
        if window.visible and rng.random() < .25:
            presses.append(rng.choice((["choose", rng.randrange(4)], ["choose", rng.randrange(4)], ["previous"], ["next"])))
            if rng.random() < .3:
                presses.append(rng.choice((presses[0], ["choose", rng.randrange(4)])))
        if Notice.shown and rng.random() < .3:
            presses.append(["message", Notice.shown[2]])
        if rng.random() < .1:
            presses.append(["partner", rng.choice(("ami1", "ami2", "ami3", "inconnu"))])
        if rng.random() < (.3 if in_battle else .03):
            presses.append(["reply", rng.choice(("ami1", "ami2", "inconnu", plate.BATTLE_GROUP))])
        if rng.random() < .3:
            typed = [rng.choice(["a", "é", " ", "\r", "\b", "\x1b", "Z"]) for _ in range(rng.randrange(4))]
        answers = [found for found in (answer_op(rng, worker) for _ in range(2) if rng.random() < .5) if found]
        visible, ours = rng.random() < .985, rng.random() < .97
        window.front = 7 if ours else 0
        inbox = now - rng.choice((1.0, 7.0)), {peer: rng.randrange(3) for peer in friends if rng.random() < .5}
        run.input_reader = lambda: 0 if game else 1
        watched = []
        op = {"now": now, "visible": visible, "focused": ours, "battle": in_battle, "lock": allowed["lock"], "chat": allowed["chat"],
              "keyboard": bits(held), "pad": bits(pad), "game": game, "presses": presses, "typed": typed, "answers": answers,
              "local": local, "peers": [[peer, pose] for peer, pose in peers.items()],
              "friends": [list(friend) for friend in friends.items()], "at": inbox[0], "unread": [list(v) for v in inbox[1].items()]}
        try:
            for press in presses:
                if press[0] == "choose":
                    choose(run.menu, press[1])
                elif press[0] == "previous":
                    run.menu.scroll(-4)
                elif press[0] == "next":
                    run.menu.scroll(4)
                elif press[0] == "message":
                    run._click_chat(press[1])
                elif press[0] == "partner":
                    run.click(press[1])
                else:
                    run.reply_in_battle(press[1])
            if window.writing:
                for letter in typed:
                    run.menu.type_character(letter)
            run.step(now, 1, 7, visible, local, peers, friends, inbox=inbox, spectate=watched.append, in_battle=in_battle)
            notice = None
            if Notice.shown:
                label, action = Notice.shown[:2]
                action()
                notice, run.chat_peer = [run.chat_peer, label], None
                Notice.shown = label, action, notice[0]
            content = plain(window.content)
            state = compact([content, window.writing, run.menu.active is not None, watched[0] if watched else None, notice, worker.take()])
        except Exception:
            out.append([op, CLOSED])
            break
        out.append([op, state])
    return out


class Ruler:
    def getlength(self, text):
        return sum(((ord(c) * 7) % 29 + 4) / 4 for c in text)


def bare_key(draw, x, y, label):
    draw.ellipse((x, y, x + 10, y + 10), fill=(250, 250, 250), outline=(56, 56, 56))


@contextlib.contextmanager
def without_glyphs():
    kept = ds._font, ds._text, ds._key
    ds._font, ds._text, ds._key = lambda *_: Ruler(), lambda *_, **__: None, bare_key
    try:
        yield
    finally:
        ds._font, ds._text, ds._key = kept


def rgb(image):
    return hashlib.sha256(image.convert("RGB").tobytes()).hexdigest()


def rgba(image):
    return hashlib.sha256(image.convert("RGBA").tobytes()).hexdigest()


def a_content(rng):
    rows = tuple(words(rng, 5) or "x" for _ in range(rng.randrange(5)))
    return (rng.choice(("Mourad", "W" * 40)), words(rng), tuple(words(rng) for _ in range(rng.randrange(4))), rows,
            rng.randrange(max(1, len(rows))), (rng.random() < .5, rng.random() < .5))


def drawings(rng, count):
    out = []
    with without_glyphs():
        for _ in range(count):
            content = a_content(rng)
            whole, hits = ds.draw_dialogue(content, None)
            upper, box = ds.draw_upper(content, None)
            lower, below = ds.draw_lower(content)
            out.append([content, rgb(whole), hits, rgb(upper), box, rgb(lower), below])
    return out


def layouts(rng, count):
    ruler, out = Ruler(), []
    with without_glyphs():
        for _ in range(count):
            text, width = words(rng), rng.choice((20, 60, 100, 216, 224, 232))
            out.append([text, width, ds._trim(text, width, ruler), ds._wrap(text, width, ruler)])
    return out


def paragraphs(rng, count):
    pieces = ["-", "--", "a", "é", "1", " ", "\t", "\n", "_", "!", "'", ",", "abc", "\u0301", "²", "x" * 40, "\u00a0", "Ⅷ", "—"]
    out = []
    for _ in range(count):
        text = "".join(rng.choice(pieces) for _ in range(rng.randrange(40)))
        out.append([text, dialogue.wrap(text, width=36)])
    return out


def neighbours(rng, count):
    out = []
    for _ in range(count):
        local = a_pose(rng) if rng.random() < .95 else None
        peers = {f"p{i}": a_pose(rng) if rng.random() < .9 else None for i in range(rng.randrange(6))}
        friends = {peer: rng.choice(("Zoé", "Ana", "")) for peer in peers if rng.random() < .9}
        facing = rng.random() < .6
        out.append([local, list(peers.items()), list(friends.items()), facing,
                    dialogue.nearby_partners(local, peers, friends, facing=facing)])
    return out


def faced(rng, count):
    out = []
    for _ in range(count):
        local = (rng.uniform(-3, 3), rng.uniform(-3, 3)) if rng.random() < .8 else (rng.randrange(-3, 4), rng.randrange(-3, 4))
        face = rng.choice((None, (0, 1), (0, -1), (-1, 0), (1, 0), coop_talk.yaw_vector(rng.uniform(-4, 4))))
        partners = [{"peer": f"p{i}", "here": rng.random() < .9, "battle": rng.random() < .1, "x": rng.randrange(-4, 5),
                     "y": rng.randrange(-4, 5)} for i in range(rng.randrange(6))]
        for partner in partners:
            if rng.random() < .1:
                partner["x"] = None
        reach, close = rng.choice(((1.6, 1.05), (4.0, 0.0), (2.5, 0.0)))
        out.append([local, face, partners, reach, close, coop_talk.facing_partner(local, face, partners, reach, close)])
    return out


def boxed(width, height, paint):
    import win32api
    import win32gui
    import win32ui
    window = object.__new__(plate.BattleChatToast)
    window.win, window.api = win32gui, win32api
    screen = win32gui.GetDC(0)
    memory = win32gui.CreateCompatibleDC(screen)
    bitmap = win32gui.CreateCompatibleBitmap(screen, width, height)
    previous = win32gui.SelectObject(memory, bitmap)
    window._fill(memory, (0, 0, width, height), plate.TRANSPARENT_KEY)
    paint(window, memory)
    win32gui.GdiFlush() if hasattr(win32gui, "GdiFlush") else None
    raw = win32ui.CreateBitmapFromHandle(bitmap).GetBitmapBits(True)
    win32gui.SelectObject(memory, previous)
    win32gui.DeleteObject(bitmap)
    win32gui.DeleteDC(memory)
    win32gui.ReleaseDC(0, screen)
    from PIL import Image
    return Image.frombuffer("RGB", (width, height), raw, "raw", "BGRX", 0, 1)


def badge(width, height):
    def paint(window, memory):
        window._fill(memory, (0, 0, width, height), plate.DS_EDGE, 7)
        window._fill(memory, (1, 1, width - 1, height - 1), plate.DS_TRIM, 6)
        window._fill(memory, (2, 2, width - 2, height - 2), plate.DS_PAPER, 5)
        window._fill(memory, (8, 8, 12, 12), plate.BADGE_ACCENT)
    return boxed(width, height, paint)


def plates():
    out = []
    for cap in range(6):
        for facing in range(4):
            for unit in (1, 2, 3):
                for trade, battle in ((None, None), (cap, None), (None, cap + facing)):
                    size = 13 * unit if battle is not None else 25 * unit
                    icon = 13 * unit if battle is not None else 21 * unit if trade is not None else 0
                    window = object.__new__(plate.PartnerNameplate)
                    window.appearance = cap, facing, unit, icon, 3 * unit
                    window.battle_frame, window.invitation_frame, window.label = battle, trade, ""
                    height = icon + 6 * unit
                    out.append([cap, facing, unit, trade, battle, size, height, rgba(window._render_plate(size, height))])
    return out


def places(rng, count):
    sys.path.insert(0, os.path.join(ROOT, "tests"))
    import test_nameplate_font as fake
    out = []
    for _ in range(count):
        size = rng.choice(((256, 192), (512, 384), (640, 480), (960, 720), (69, 60)))
        name = rng.choice(("Mourad", "gaby", "Élise-Anne", "W" * 30, "", "M"))
        cap, facing = rng.randrange(8), rng.randrange(4)
        trade, battle = rng.choice(((None, None), (None, None), (rng.randrange(8), None), (None, rng.randrange(12))))
        spot, clamp = (rng.uniform(-.1, 1.1), rng.uniform(-.1, 1.2)), rng.random() < .3
        window, _ = fake.fake_nameplate()
        window._top_screen = lambda width, height, size=size: (0, 0, *size)
        window.show(1, 2, spot, name, cap, facing, invitation_frame=trade, battle_frame=battle, clamp_to_screen=clamp,
                    plain_name=True)
        x, y, *shape = window.bounds or (0, 0, 0, 0)
        found = [x - 100, y - 100, *shape] if window.visible else None
        out.append([*size, *spot, name, cap, facing, trade, battle, clamp, found])
    return out


def names():
    import tempfile
    from PIL import Image
    import coop_mgba
    font, out = plate.plain_name_font(), []
    with tempfile.TemporaryDirectory() as folder:
        for name, color, widest in (("Mourad", "#f6f5f0", None), ("gaby", "#78c85a", None), ("Élise-Anne", "#78c85a", None),
                                    ("W" * 24, "#f6f5f0", 120), ("x", "#f6f5f0", None)):
            rgb = tuple(bytes.fromhex(color[1:]))
            smooth = plate.render_plain_name(name, rgb, font, widest)
            with Image.open(coop_mgba.name_image(name, color, folder)) as small:
                small = small.convert("RGBA")
            out.append([name, list(rgb), widest, *smooth.size, smooth.tobytes().hex(), *small.size, small.tobytes().hex()])
    return out


def printable():
    ranges = []
    for point in range(0x110000):
        char = chr(point)
        kind = 1 if char.isprintable() else 2 if unicodedata.category(char) == "Cn" else 0
        if 0xD800 <= point < 0xE000:
            kind = 2
        if not ranges or ranges[-1][1] != kind:
            ranges.append([point, kind])
    return ranges


def main():
    path, many = sys.argv[1], int(sys.argv[2])
    full = len(sys.argv) > 3
    dialogue.PartnerNameplate = Notice
    keep = (lambda text: text) if full else digest

    def pack(run):
        return [[op, state if state == CLOSED else keep(state)] for op, state in run]

    menus = [pack(menu_run(seed, 90)) for seed in range(many)]
    runs = [[seed % 2 == 0, pack(runtime_run(seed, 120, seed % 2 == 0))] for seed in range(many)]
    rng = random.Random("divers")
    out = {"menus": menus, "runs": runs, "neighbours": neighbours(rng, 400), "faced": faced(rng, 400),
           "layouts": layouts(rng, 400), "paragraphs": paragraphs(rng, 600), "drawings": drawings(rng, 150),
           "tiles": [plate.trade_icon_tiles(frame) for frame in range(8)],
           "battle": [list(plate.battle_icon_tiles(frame)) for frame in range(12)],
           "frames": [[now / 7, plate.trade_icon_frame(now / 7), plate.battle_icon_frame(now / 7)] for now in range(60)],
           "plates": plates(), "places": places(rng, 300), "names": names(), "printable": printable(),
           "boxes": [[w, h, rgb(boxed(w, h, lambda window, memory: window._ds_box(memory, (0, 0, w, h))))]
                     for w, h in ((380, 62), (380, 32), (300, 62), (232, 32), (136, 40))],
           "badges": [[w, h, rgb(badge(w, h))] for w, h in ((120, 20), (77, 20), (200, 20))]}
    with open(path, "w", encoding="utf-8", newline="\n") as file:
        file.write(compact(out))
    for name, runs in (("menus", menus), ("runs", [run for _, run in out["runs"]])):
        steps = [state for run in runs for _, state in run]
        print(name, len(runs), "suites", len(steps), "actions", steps.count(CLOSED), "arrets Python")
    print("choix sur dialogue fermé", LEFT_OUT)
    print(os.path.getsize(path), "octets")


main()
