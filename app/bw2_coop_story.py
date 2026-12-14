import hashlib
import os
from pathlib import Path
import struct
import tempfile

from bw2_coop_actor import ROM_SHA256
from save_editor import GEN5_BLOCKS, Gen5Save, _crc16_ccitt, _gen5_fix
from social_client import SocialError


ROM_GAMES = {
    ROM_SHA256: "POKEMON W2",
    "693c009dc031e74d01e00385f7156386c457640ebf800e1a04629e1e07aa7d37": "POKEMON B2",
}
EVENT_WORK = (0x1FF00, 0x4E0, 0x5A)
GYM_WORK = EVENT_WORK[0] + 0xA9 * 2
FLAG_BASE = EVENT_WORK[0] + 0x35E
GYM_INTRO = 0x73
GYM_TRAINERS = {
    "aspertia.gym.pedro": 0x69B,
    "aspertia.gym.serena": 0x69C,
}


def _flag(raw, flag):
    return bool(raw[FLAG_BASE + flag // 8] & (1 << (flag % 8)))


def _trainer_count(raw):
    return sum(_flag(raw, flag) for flag in GYM_TRAINERS.values())


def _read_save(path):
    raw = path.read_bytes()
    if len(raw) != 0x80000:
        raise SocialError("coop_save_unreadable")
    start, length, mirror = EVENT_WORK
    table, table_length = GEN5_BLOCKS["B2W2"]["table"]
    block_crc = _crc16_ccitt(raw[start:start + length])
    if (struct.unpack_from("<H", raw, start + length + 2)[0] != block_crc
            or struct.unpack_from("<H", raw, table + mirror)[0] != block_crc
            or struct.unpack_from("<H", raw, table + table_length + 0xE)[0]
            != _crc16_ccitt(raw[table:table + table_length])):
        raise SocialError("coop_save_unreadable")
    save = Gen5Save(raw, "B2W2")
    if save.problems:
        raise SocialError("coop_save_unreadable")
    if not _flag(raw, GYM_INTRO) or struct.unpack_from("<H", raw, GYM_WORK)[0] != 1 + _trainer_count(raw):
        raise SocialError("coop_story_prerequisite")
    return raw, save


def _replace_save(path, previous, updated):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as pending:
        temporary = Path(pending.name)
    try:
        with temporary.open("wb") as target:
            target.write(updated)
            target.flush()
            os.fsync(target.fileno())
        if path.read_bytes() != previous:
            raise SocialError("coop_save_changed")
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)


class BW2Story:
    def __init__(self, client, session, rom_path):
        rom = Path(rom_path).resolve()
        with rom.open("rb") as source:
            self.digest = hashlib.file_digest(source, "sha256").hexdigest()
        self.game = ROM_GAMES.get(self.digest)
        if self.game is None:
            raise SocialError("coop_incompatible_rom")
        self.client = client
        self.session = session
        self.path = rom.with_suffix(".sav")

    def _request(self, action, **data):
        return self.client.coop_request(action, session=self.session, **data)["session"]

    def _state(self):
        state = self._request("coop_state")
        if state["game"] != self.game or state["rom"] != self.digest:
            raise SocialError("coop_incompatible_rom")
        if state["closed"] or not state["joined"]:
            raise SocialError("coop_session_inactive")
        return state

    def publish_saved_win(self, event):
        flag = GYM_TRAINERS.get(event)
        if flag is None:
            raise SocialError("coop_story_unsupported")
        state = self._state()
        previous, _ = _read_save(self.path)
        if not _flag(previous, flag):
            raise SocialError("coop_save_pending")
        if state["checkpoint"] != event:
            state = self._request("coop_checkpoint", event=event, revision=state["revision"] + 1)
        return self._request("coop_saved", revision=state["revision"])

    def apply_offline(self):
        state = self._state()
        flag = GYM_TRAINERS.get(state["checkpoint"])
        if flag is None:
            raise SocialError("coop_story_unsupported")
        revision = state["revision"]
        if max(state["saved"].values()) != revision:
            raise SocialError("coop_save_pending")
        previous, save = _read_save(self.path)
        if not _flag(previous, flag):
            if state["confirmed"] == revision or save.badge_mask() & 1:
                raise SocialError("coop_story_prerequisite")
            save.raw[FLAG_BASE + flag // 8] |= 1 << (flag % 8)
            struct.pack_into("<H", save.raw, GYM_WORK, 1 + _trainer_count(save.raw))
            _gen5_fix(save, *EVENT_WORK)
            _replace_save(self.path, previous, save.raw)
            written, _ = _read_save(self.path)
            if written != save.raw:
                raise SocialError("coop_save_changed")
        return self._request("coop_saved", revision=revision)
