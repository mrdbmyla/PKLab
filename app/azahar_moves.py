import struct

def battle_moves(b, off=0, *, with_max=False):
    if not b or len(b) < off + 56:
        return None
    moves, pp, maximum = [], [], []
    for k in range(4):
        m, cur, mx = struct.unpack_from("<HBB", b, off + 14 * k)
        m2 = struct.unpack_from("<H", b, off + 14 * k + 6)[0]
        if m > 1000 or m2 != m or cur > mx or mx > 64 or (m == 0 and (cur or mx)) or (m and not mx):
            return None
        moves.append(m)
        pp.append(cur)
        maximum.append(mx)
    if not moves[0]:
        return None
    return (moves, pp, maximum) if with_max else (moves, pp)
