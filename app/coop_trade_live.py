import struct

import save_editor as saves
from social_relay import SocialError


class LiveSave:
    def __init__(self, disk, regions, read, write, gen):
        self.disk = bytes(disk)
        self.regions = regions
        self.read = read
        self.write = write
        self.gen = gen

    def snapshot(self):
        raw = bytearray(self.disk)
        for offset, length, address in self.regions:
            data = self.read(address, length)
            if data is None or len(data) != length:
                raise SocialError("coop_trade_live_field")
            raw[offset:offset + length] = data
        return self.finish(raw)

    def finish(self, raw):
        return bytes(raw)

    def changes(self, before, after):
        found = []
        for offset, length, address in self.regions:
            old, new = before[offset:offset + length], after[offset:offset + length]
            spots = [index for index in range(length) if old[index] != new[index]]
            runs = []
            for index in spots:
                if runs and index - runs[-1][1] <= 8:
                    runs[-1][1] = index + 1
                else:
                    runs.append([index, index + 1])
            found.extend((address + a, bytes(old[a:b]), bytes(new[a:b])) for a, b in runs)
        return found

    def apply(self, changes):
        changes = list(changes)
        occupied = []
        for address, before, after in changes:
            if (type(address) is not int or not isinstance(before, bytes) or not isinstance(after, bytes)
                    or not before or len(before) != len(after)
                    or not any(base <= address and address + len(before) <= base + length
                               for _, length, base in self.regions)
                    or any(address < end and start < address + len(before) for start, end in occupied)):
                raise SocialError("coop_trade_changed")
            occupied.append((address, address + len(before)))
            if self.read(address, len(before)) != before:
                raise SocialError("coop_trade_changed")
        attempted = []
        try:
            for address, before, after in changes:
                attempted.append((address, before))
                if self.write(address, after) is False:
                    raise SocialError("coop_trade_changed")
            for address, _, after in changes:
                if self.read(address, len(after)) != after:
                    raise SocialError("coop_trade_changed")
        except Exception as error:
            restored = True
            for address, before in reversed(attempted):
                try:
                    if self.read(address, len(before)) != before:
                        self.write(address, before)
                    restored = self.read(address, len(before)) == before and restored
                except Exception:
                    restored = False
            if not restored:
                raise SocialError("coop_trade_rollback_failed") from error
            raise


class _Gen4Live(LiveSave):
    def __init__(self, disk, family, base, read, write):
        save = saves.Gen4Save(disk, family)
        layout = saves.GEN4_LAYOUT[family]
        self.family = family
        self.block = save.blocks["general"]
        length = layout["general"][1] - layout["footer"]
        super().__init__(disk, [(self.block, length, base)], read, write, 4)

    def finish(self, raw):
        save = saves.Gen4Save(raw, self.family)
        save.blocks["general"] = self.block
        saves._gen4_fix_block(save, "general")
        return bytes(save.raw)


def ds_live(reader, party, disk, game):
    def read(address, length):
        try:
            return bytes(reader.pm.read_bytes(reader.host(address), length))
        except Exception:
            return None

    def write(address, data):
        reader.pm.write_bytes(reader.host(address), data, len(data))

    family = saves.GEN4_FAMILY.get(game)
    if family is not None:
        layout = saves.GEN4_LAYOUT[family]
        base = party - layout["party"] - 4
        live = _Gen4Live(disk, family, base, read, write)
        head = read(base + layout["trainer"] + 0x10, 4)
        disk_save = saves.Gen4Save(disk, family)
        if head is None or head != bytes(disk_save.general()[layout["trainer"] + 0x10:layout["trainer"] + 0x14]):
            raise SocialError("coop_trade_live_field")
        return live
    family = saves.GEN5_FAMILY.get(game)
    if family == "BW":
        base = reader.save_addr(party, "bag_items") - 0x18400
        if base + 0x18E08 != party:
            raise SocialError("coop_trade_live_field")
        table = saves.GEN5_BLOCKS[family]["table"][0]
        live = LiveSave(disk[:len(disk)], [(0, table, base)], read, write, 5)
        if read(base + 0x19414, 4) != bytes(disk[0x19414:0x19418]):
            raise SocialError("coop_trade_live_field")
        return live
    return None


def party_count(raw, game):
    family = saves.GEN4_FAMILY.get(game)
    if family is not None:
        save = saves.Gen4Save(raw, family)
        return struct.unpack_from("<I", save.general(), saves.GEN4_LAYOUT[family]["party"])[0]
    return struct.unpack_from("<I", raw, 0x18E04)[0]


class _BridgeLive(LiveSave):
    def __init__(self, disk, regions, call, gen):
        self.call = call
        super().__init__(disk, regions, self._peek, self._write, gen)

    def _peek(self, address, length):
        chunks = []
        for start in range(0, length, 0x800):
            size = min(0x800, length - start)
            out = self.call(f"peek:{address + start:x}:{size:x}")
            if out is None or len(out) != 2 * size:
                return None
            chunks.append(bytes.fromhex(out))
        return b"".join(chunks)

    def _write(self, address, after):
        before = self.read(address, len(after))
        if before is None or self.call(f"swap:{address:x}:{before.hex()}:{after.hex()}") is None:
            raise SocialError("coop_trade_changed")


class _Gen3Live(_BridgeLive):
    def finish(self, raw):
        save = saves.Gen3Save(bytes(raw[:0x20000]))
        for sid in range(5):
            offset = save.sections[sid][0]
            size = saves.GEN3_SECTION_DATA.get(sid, 3968)
            struct.pack_into("<H", raw, offset + 0xFF6, saves._g3_checksum(bytes(raw[offset:offset + size])))
        return bytes(raw)


class _Gen2Live(_BridgeLive):
    def __init__(self, disk, regions, call, layout):
        self.layout = layout
        super().__init__(disk, regions, call, 2)

    def finish(self, raw):
        import save_gen2
        start, end, where = self.layout["main"]
        struct.pack_into("<H", raw, where, save_gen2._sum(raw, start, end))
        return bytes(raw)


def gb_live(call, disk, game):
    if call("livelayout") is None:
        raise SocialError("coop_trade_live_field")
    if 0x8000 <= len(disk) <= 0x8040:
        import save_gen2
        save = save_gen2.open_save(disk, game)
        layout = save_gen2.LAYOUT[save.family]
        regions = [(offset, end - start, start) for start, end, offset in layout["blocks"]]
        live = _Gen2Live(disk, regions, call, layout)
        where = save.at("id")
        if live.read(layout["w"]["id"], 2) != bytes(disk[where:where + 2]):
            raise SocialError("coop_trade_live_field")
        return live
    if len(disk) not in (0x20000, 0x20010):
        return None
    detail = call("livelayout")
    if not detail:
        raise SocialError("coop_trade_live_field")
    sb1, sb2, party, count, party_offset = (int(value, 16) for value in detail.split(","))
    save = saves.Gen3Save(disk[:0x20000])
    regions = [(save.sections[0][0], saves.GEN3_SECTION_DATA[0], sb2)]
    hole = (party_offset - 4, party_offset + 600)
    for sid in range(1, 5):
        offset, size = save.sections[sid][0], saves.GEN3_SECTION_DATA.get(sid, 3968)
        start = (sid - 1) * 0xF80
        for a, b in ((start, min(start + size, hole[0])), (max(start, hole[1]), start + size)):
            if a < b:
                regions.append((offset + a - start, b - a, sb1 + a))
    first = save.sections[1][0]
    regions.append((first + party_offset - 4, 1, count))
    regions.append((first + party_offset, 600, party))
    live = _Gen3Live(disk, regions, call, 3)
    if live.read(sb2 + 0xA, 4) != bytes(save.sections[0][1][0xA:0xE]):
        raise SocialError("coop_trade_live_field")
    return live


class _CtrLive(LiveSave):
    def finish(self, raw):
        save = saves.open_save_bytes(bytes(raw), self.game)
        save.problems = []
        return bytes(save.finish())


def ctr_live(reader, disk, game):
    info = reader.game or {}
    if info.get("key") != game or not info.get("party"):
        return None
    party, stride, stats = info["party"], info["stride"], info["stats"]

    def read(address, length):
        try:
            data = reader.rpc.read(address, length)
        except Exception:
            return None
        return bytes(data) if data is not None and len(data) == length else None

    def write(address, data):
        if not reader.write(address, bytes(data)):
            raise SocialError("coop_trade_changed")

    head = read(party - 0x400, 0x400)
    if head is None:
        raise SocialError("coop_trade_live_field")
    words = struct.unpack("<256I", head)
    count = None
    for index in range(250):
        first = words[index]
        if party - 0x100 < first <= party and all(words[index + k] == first + k * stride for k in range(6)):
            count = party - 0x400 + 4 * (index + 6)
            break
    if count is None:
        raise SocialError("coop_trade_live_field")
    save = saves.open_save_bytes(disk, game)
    size = 0x104
    regions = []
    for slot in range(6):
        regions.append((save.PARTY + size * slot, 232, party + stride * slot))
        regions.append((save.PARTY + size * slot + 232, 28, party + stride * slot + stats))
    regions.append((save.PARTY + 6 * size, 1, count))
    if info.get("money"):
        regions.append((save.MONEY, 4, info["money"]))
    pockets = info.get("pockets", {})
    if save.gen == 6:
        import save_gen6 as module
        bag = module.BAG
    else:
        import save_gen7 as module
        bag = save.at[0]
    table = module.POCKETS[save.family]
    offsets = {key: off for key, _, off, _, _ in table}
    if 1 in pockets and 50 in pockets and pockets[50][0] - pockets[1][0] == offsets["med"] - offsets["items"]:
        base = pockets[1][0] - offsets["items"]
        for key, _, off, slots, _ in table:
            regions.append((bag + off, 4 * slots, base + off))
    live = _CtrLive(disk, regions, read, write, save.gen)
    live.game = game
    number = read(count, 1)
    if number is None or not 1 <= number[0] <= 6:
        raise SocialError("coop_trade_live_field")
    return live
