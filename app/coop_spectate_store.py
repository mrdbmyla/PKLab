import base64
import binascii
import re
import threading
import time

from social_coop import CoopError, TransportPackets


MAX_FRAME = 24 * 1024
MAX_SPECTATE_BODY = (MAX_FRAME * 4 // 3) + 512
LEASE = 2.5


def _jpeg_size_ok(jpeg, max_width=384, max_height=384):
    if not jpeg.startswith(b"\xff\xd8") or not jpeg.endswith(b"\xff\xd9"):
        return False
    offset = 2
    while offset + 4 <= len(jpeg) and jpeg[offset] == 255:
        marker = jpeg[offset + 1]
        size = int.from_bytes(jpeg[offset + 2:offset + 4], "big")
        end = offset + 2 + size
        if size < 2 or end > len(jpeg):
            return False
        if marker in (0xC0, 0xC2) and size >= 8:
            height = int.from_bytes(jpeg[offset + 5:offset + 7], "big")
            width = int.from_bytes(jpeg[offset + 7:offset + 9], "big")
            return 16 <= width <= max_width and 16 <= height <= max_height
        if marker == 0xDA:
            return False
        offset = end
    return False


class BattleStreams:
    def __init__(self):
        self.lock = threading.Lock()
        self.sharing = {}
        self.viewing = {}

    def request(self, db, me, data):
        link = data.get("session")
        peer = TransportPackets.pair(db, me, link)
        op = data.get("op")
        if op not in ("offer", "frame", "stop", "watch") or not isinstance(op, str):
            raise CoopError("invalid")
        ticket = data.get("ticket")
        if op != "watch" and (not isinstance(ticket, str) or re.fullmatch(r"[a-f0-9]{32}", ticket) is None):
            raise CoopError("invalid")
        if op == "frame":
            frame = data.get("frame")
            if not isinstance(frame, str) or not 1 <= len(frame) <= MAX_FRAME * 4 // 3:
                raise CoopError("invalid")
            try:
                jpeg = base64.b64decode(frame, validate=True)
            except binascii.Error as error:
                raise CoopError("invalid") from error
            if len(jpeg) > MAX_FRAME or not _jpeg_size_ok(jpeg):
                raise CoopError("invalid")
            seq = data.get("seq")
            if type(seq) is not int or not 0 <= seq < 2**31:
                raise CoopError("invalid")
        with self.lock:
            now = time.monotonic()
            for cache in (self.sharing, self.viewing):
                expired = [key for key, value in cache.items() if value[0] <= now]
                for key in expired:
                    del cache[key]
            if op == "watch":
                key = link, peer
                if len(self.viewing) >= 128 and key not in self.viewing:
                    raise CoopError("spectate_busy")
                self.viewing[key] = (now + LEASE,)
                source = self.sharing.get(key)
                if source is None:
                    return {"sharing": False}
                result = {"sharing": True, "ticket": source[1], "seq": source[2]}
                if source[3] and (data.get("ticket") != source[1] or data.get("seq") != source[2]):
                    result["frame"] = source[3]
                return result
            key = link, me
            current = self.sharing.get(key)
            watching = key in self.viewing
            if op == "offer":
                if current is None or current[1] != ticket:
                    if current is None and len(self.sharing) >= 128:
                        raise CoopError("spectate_busy")
                    current = (0.0, ticket, -1, None, 0.0)
                self.sharing[key] = (now + LEASE, ticket, current[2], current[3] if watching else None, current[4])
            elif op == "stop":
                if current is not None and current[1] == ticket:
                    del self.sharing[key]
            elif current is None or current[1] != ticket:
                raise CoopError("spectate_expired")
            elif watching and seq > current[2] and now - current[4] >= 0.155:
                self.sharing[key] = (now + LEASE, ticket, seq, frame, now)
            return {"watching": watching}
