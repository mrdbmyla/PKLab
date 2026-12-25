import struct

import save_editor as saves
import save_gen2


def close(raw, disk, game):
    if game == "GOLD":
        start, end, at = save_gen2.LAYOUT["GS"]["main"]
        sums = [(at, save_gen2._sum(raw, start, end))]
    elif game in ("RUBY", "SAPPHIRE", "EMERALD", "FIRERED", "LEAFGREEN"):
        starts = [saves.Gen3Save(bytes(disk[:0x20000])).sections[sid][0] for sid in range(5)]
        sums = [(at + 0xFF6, saves._g3_checksum(bytes(raw[at:at + saves.GEN3_SECTION_DATA.get(sid, 3968)]))) for sid, at in enumerate(starts)]
    elif saves.GEN4_FAMILY.get(game):
        family = saves.GEN4_FAMILY[game]
        layout = saves.GEN4_LAYOUT[family]
        at, size = saves.Gen4Save(bytes(disk), family).blocks["general"], layout["general"][1]
        sums = [(at + size - 2, saves._crc16_ccitt(bytes(raw[at:at + size - layout["footer"]])))]
    else:
        sums = []
    for at, value in sums:
        struct.pack_into("<H", raw, at, value)
    return sorted(at for at, _ in sums)
