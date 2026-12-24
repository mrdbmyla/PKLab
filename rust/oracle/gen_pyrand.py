import json
import random
import struct
import sys

OUT = sys.argv[1]


def bits(x):
    return struct.pack(">d", x).hex()


def run(rng):
    ops = []
    script = random.Random("script")
    for step in range(400):
        kind = script.choice(["random", "bits", "below", "range", "choice", "weights", "shuffle", "sample"])
        if kind == "random":
            ops.append([kind, bits(rng.random())])
        elif kind == "bits":
            k = script.randrange(1, 65)
            ops.append([kind, k, str(rng.getrandbits(k))])
        elif kind == "below":
            n = script.choice([1, 2, 3, 17, 18, 255, 256, 257, 65536, 1 << 32, (1 << 32) + 1, (1 << 63) + 5])
            ops.append([kind, str(n), str(rng.randrange(n))])
        elif kind == "range":
            a = script.randrange(-500, 500)
            b = a + script.randrange(1, 2000)
            ops.append([kind, a, b, rng.randrange(a, b)])
        elif kind == "choice":
            n = script.randrange(1, 900)
            ops.append([kind, n, rng.choice(range(n))])
        elif kind == "weights":
            n = script.randrange(1, 60)
            if script.random() < 0.5:
                w = [script.randrange(0, 300) for _ in range(n)]
                w[0] += 1
            else:
                w = [script.random() ** 3 + 1e-9 for _ in range(n)]
            ops.append([kind, [bits(float(x)) for x in w], rng.choices(range(n), weights=w)[0]])
        elif kind == "shuffle":
            n = script.randrange(0, 400)
            v = list(range(n))
            rng.shuffle(v)
            ops.append([kind, n, v])
        else:
            n = script.choice([3, 6, 20, 21, 22, 36, 37, 38, 85, 86, 100, 277, 278, 800])
            k = script.randrange(0, min(n, 120) + 1)
            ops.append([kind, n, k, rng.sample(range(n), k)])
    return ops


texts = [
    "", "a", "abcd", "abcde", "POKEMON W:123:{}", "é:日本:🎲",
    'emerald:PKLAB:{"abilities": "random", "hardcore": true, "levelPct": 12.5}',
    "x" * 3000, "\x00\x00\x00\x00zero",
]
ints = [0, 1, 24, 0xFFFFFFFF, 0x100000000, 0xDEADBEEF ^ 7, (1 << 64) - 1]

script = random.Random("floats")
floats = [0.0, -0.0, 1.0, -1.5, 0.1, 1e15, 1e16, 1.5e16, 123456789012345680.0, 1e-4, 1e-5, 0.00012345,
          1e22, 1e23, 5e-324, 1.7976931348623157e308, 100.0, 12.5, 2.0 ** 53, 9999999999999998.0]
while len(floats) < 5000:
    x = struct.unpack(">d", script.getrandbits(64).to_bytes(8, "big"))[0]
    if x == x and abs(x) != float("inf"):
        floats.append(x)
    floats.append(round(script.random() * 1000, script.randrange(0, 6)))

documents = [
    {},
    {"b": 1, "a": [1, 2.0, None, True, False], "A": {"z": "é", "y": "🎲", "é": "\u2028"}},
    {"\u00ff": 1, "\uffff": 2, "🎲": 3, "a\"b\\c/\b\f\n\r\t\x00\x1f\x7f": "\x7f\x80"},
    {"seed": "x", "n": -5, "big": 18446744073709551615, "min": -9223372036854775808, "e": 1e100, "vide": [], "o": {}},
]

json.dump({
    "python": sys.version.split()[0],
    "texts": [[t, run(random.Random(t))] for t in texts],
    "ints": [[str(i), run(random.Random(i))] for i in ints],
    "floats": [[bits(x), repr(x)] for x in floats],
    "documents": [[json.dumps(d, ensure_ascii=False), json.dumps(d, sort_keys=True), json.dumps(d)] for d in documents],
}, open(OUT, "w", encoding="utf-8", newline="\n"), ensure_ascii=True, separators=(",", ":"))
