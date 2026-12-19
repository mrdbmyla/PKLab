import struct
from threading import RLock
import secrets

from bw2_coop_actor import PAYLOAD, BW2Partner
from bw2_coop_story import (
    BW2Story, EVENT_WORK, FLAG_BASE, GYM_INTRO, GYM_TRAINERS, GYM_WORK, _read_save,
)
from save_editor import BAG5_BLOCK, GEN5_BLOCKS, _crc16_ccitt
from social_client import SocialError
from social_coop import LIVE_WINS


GYM_ZONE = 489
GYM_STAGE = GYM_WORK - 2
BADGE = GEN5_BLOCKS["B2W2"]["money"][0] + 4
TM_POCKET = BAG5_BLOCK["B2W2"][0] + (310 + 83) * 4
TM_SLOTS = 109
TM83 = 410
CHEREN = LIVE_WINS[-1]
CHEREN_SET_FLAGS = (0x96E, 0x2E3, 0x3F7)
CHEREN_CLEAR_FLAG = 0x2E6
CHEREN_MEDAL = 0x25300 + 130 * 4
DISCOVERED_MEDAL = 0x90000

COMPARE_STORE = struct.pack(
    "<16H", 0xB5F0, 0x0003, 0x0014, 0xCBE0, 0x682F, 0x42B7, 0xD107, 0x3C01,
    0xD1F9, 0xC8E0, 0x602F, 0x3A01, 0xD1FB, 0x2001, 0xBDF0, 0x2000,
) + struct.pack("<2H", 0xBDF0, 0x46C0)


def _mask(flag):
    return 1 << (flag % 8)


def _flag(event_work, flag):
    return bool(event_work[FLAG_BASE - EVENT_WORK[0] + flag // 8] & _mask(flag))


def _set_flag(data, flag, enabled):
    offset = FLAG_BASE - EVENT_WORK[0] + flag // 8
    data[offset] = (data[offset] | _mask(flag)) if enabled else (data[offset] & ~_mask(flag))


def _gym_wins(event_work, badges, pocket):
    trainers = tuple(name for name, flag in GYM_TRAINERS.items() if _flag(event_work, flag))
    stage, counter = struct.unpack_from("<HH", event_work, GYM_STAGE - EVENT_WORK[0])
    if not _flag(event_work, GYM_INTRO) or counter != 1 + len(trainers):
        return None
    if (badges & 1 and len(trainers) == len(GYM_TRAINERS) and stage >= 2
            and _flag(event_work, 0x2E3) and _flag(event_work, 0x3F7)
            and any(item == TM83 and count for item, count in struct.iter_unpack("<HH", pocket))):
        return (*trainers, CHEREN)
    return trainers


class _StoryFrame(BW2Partner):
    scratch_size = 0x800

    def compare_and_store(self, scene, records):
        payload = COMPARE_STORE + b"".join(struct.pack("<III", *record) for record in records)
        return self._call(scene, PAYLOAD | 1, PAYLOAD + len(COMPARE_STORE), payload, len(records)) == 1


class BW2LiveStory(BW2Story):
    SHARE_WINS = False

    def __init__(self, client, session, rom_path, reader):
        super().__init__(client, session, rom_path)
        if reader.key != self.game:
            raise SocialError("coop_incompatible_rom")
        self.field = _StoryFrame(reader, rom_path)
        self.lock = RLock()
        self.frame_lock = RLock()
        self.trade_token = secrets.token_hex(16)
        self.saved_revision = 0
        self.partner_name = None

    def _view(self):
        active = self.field.reader.read_coop_field()
        if active is None:
            return None
        field, _, pose = active
        word = self.field._word
        system = word(field + 4)
        game = word(field + 8)
        system_address = self.field.reader.coop_system_address
        if system_address is None or word(system_address) != system or word(system + 0x1C) != game or word(system + 0x18):
            return None
        saving = word(game + 0x1C0)
        if saving & 0xFF:
            return None
        event = word(game + 0x1AC)
        base = event - EVENT_WORK[0]
        save_control = word(game)
        if word(save_control + 0xCC) != base or word(game + 0x190) != base + BAG5_BLOCK["B2W2"][0]:
            return None
        if word(field + 0xD4) != 3:
            return None
        guards = [
            (field + 8, game), (field + 0xD4, 3), (system + 0x18, 0), (game + 0x1C0, saving),
            (game + 0x1AC, event), (save_control + 0xCC, base),
        ]
        return (field, pose["zone"]), base, guards

    def _trade_view(self):
        view = self._view()
        if view is None:
            raise SocialError("coop_trade_live_field")
        scene, base, guards = view
        game = self.field._word(scene[0] + 8)
        party = self.field._word(game + 0x194)
        if party != base + GEN5_BLOCKS["B2W2"]["party"][0]:
            raise SocialError("coop_trade_live_field")
        return scene, base, [*guards, (game + 0x194, party)]

    def trade_snapshot(self):
        with self.frame_lock:
            _, base, _ = self._trade_view()
            data = self.field._read(base, GEN5_BLOCKS["B2W2"]["backup"])
            return data.ljust(0x80000, b"\x00")

    def trade_apply(self, words):
        with self.frame_lock:
            scene, base, guards = self._trade_view()
            if all(self.field._word(base + offset) == value for offset, _, value in words):
                return
            records = [(address, value, value) for address, value in guards]
            records.extend((base + offset, before, after) for offset, before, after in words)
            if not self.field.compare_and_store(scene, records):
                raise SocialError("coop_trade_changed")

    def _live_blocks(self, base):
        event_work = self.field._read(base + EVENT_WORK[0], EVENT_WORK[1])
        badge_word = self.field._word(base + BADGE)
        pocket = self.field._read(base + TM_POCKET, TM_SLOTS * 4)
        return event_work, badge_word, pocket

    def _apply(self, view, blocks, shared):
        scene, base, guards = view
        event_work, badges, pocket = blocks
        local = _gym_wins(*blocks)
        if local is None or all(event in local for event in shared):
            return
        changed = bytearray(event_work)
        records = [(address, value, value) for address, value in guards]
        for event, flag in GYM_TRAINERS.items():
            if event in shared:
                _set_flag(changed, flag, True)
        count = sum(_flag(changed, flag) for flag in GYM_TRAINERS.values())
        struct.pack_into("<H", changed, GYM_WORK - EVENT_WORK[0], count + 1)
        if CHEREN in shared and CHEREN not in local:
            stage = struct.unpack_from("<H", changed, GYM_STAGE - EVENT_WORK[0])[0]
            if count != len(GYM_TRAINERS) or stage > 1 or badges & 1:
                raise SocialError("coop_story_prerequisite")
            items = tuple(struct.iter_unpack("<HH", pocket))
            if not any(item == TM83 and quantity for item, quantity in items):
                slot = next((i for i, entry in enumerate(items) if entry == (0, 0)), None)
                if slot is None:
                    raise SocialError("coop_story_bag_full")
                records.append((base + TM_POCKET + slot * 4, 0, TM83 | (1 << 16)))
            for flag in CHEREN_SET_FLAGS:
                _set_flag(changed, flag, True)
            _set_flag(changed, CHEREN_CLEAR_FLAG, False)
            struct.pack_into("<H", changed, GYM_STAGE - EVENT_WORK[0], 2)
            records.append((base + BADGE, badges, badges | 1))
            if self.field._word(base + CHEREN_MEDAL) == 0:
                records.append((base + CHEREN_MEDAL, 0, DISCOVERED_MEDAL))
        for index, ((before,), (after,)) in enumerate(zip(
                struct.iter_unpack("<I", event_work), struct.iter_unpack("<I", changed))):
            if before != after:
                records.append((base + EVENT_WORK[0] + index * 4, before, after))
        self.field.compare_and_store(scene, records)

    def _confirm(self, state):
        if not self.SHARE_WINS or not state["live_wins"] or state["revision"] <= self.saved_revision:
            return state
        try:
            raw, save = _read_save(self.path)
            start, length, mirror = BAG5_BLOCK["B2W2"]
            crc = _crc16_ccitt(raw[start:start + length])
            table = GEN5_BLOCKS["B2W2"]["table"][0]
            if crc != struct.unpack_from("<H", raw, start + length + 2)[0] or crc != struct.unpack_from(
                    "<H", raw, table + mirror)[0]:
                return state
            on_disk = _gym_wins(raw[EVENT_WORK[0]:EVENT_WORK[0] + EVENT_WORK[1]], save.badge_mask(),
                               raw[TM_POCKET:TM_POCKET + TM_SLOTS * 4])
        except (OSError, ValueError, SocialError):
            return state
        if on_disk is None or any(event not in on_disk for event in state["live_wins"]):
            return state
        revision = state["revision"]
        state = self._request("coop_saved", revision=revision)
        self.saved_revision = revision
        return state

    def local_wins(self):
        if not self.SHARE_WINS:
            return ()
        view = self._view()
        return (_gym_wins(*self._live_blocks(view[1])) or ()) if view is not None else ()

    def _publish_wins(self, state, local):
        for event in local:
            if event not in state["live_wins"]:
                state = self._request("coop_live_win", event=event)
        return state

    def sync_story(self, local):
        with self.lock:
            return self._confirm(self._publish_wins(self._state(), local))

    def apply_received_story(self, state):
        me = getattr(self.client, "me", None)
        host, guest = state.get("host"), state.get("guest")
        peer = guest if me == host else host if me == guest else None
        self.partner_name = getattr(self.client, "friend_names", {}).get(peer)
        if self.SHARE_WINS and state["live_wins"]:
            view = self._view()
            if view is not None and view[0][1] == GYM_ZONE:
                self._apply(view, self._live_blocks(view[1]), state["live_wins"])

    def tick(self):
        with self.lock:
            state = self._publish_wins(self._state(), self.local_wins())
            self.apply_received_story(state)
            return self._confirm(state)


White2LiveStory = BW2LiveStory
