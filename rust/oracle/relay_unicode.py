import os
import sys

OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
                   "crates", "pklab-relay", "src", "unicode.rs")


def ranges(test):
    found, start = [], None
    for point in range(sys.maxunicode + 2):
        inside = point <= sys.maxunicode and test(chr(point))
        if inside and start is None:
            start = point
        elif not inside and start is not None:
            found.append((start, point - 1))
            start = None
    return found


def table(name, found):
    rows = "".join(f"    (0x{low:x}, 0x{high:x}),\n" for low, high in found)
    return f"static {name}: [(u32, u32); {len(found)}] = [\n{rows}];\n"


CODE = """
fn within(table: &[(u32, u32)], c: char) -> bool {
    let point = c as u32;
    table
        .binary_search_by(|&(low, high)| {
            if high < point {
                std::cmp::Ordering::Less
            } else if low > point {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

pub fn is_word(c: char) -> bool {
    c == '_' || within(&ALNUM, c)
}

pub fn is_digit(c: char) -> bool {
    within(&DECIMAL, c)
}

pub fn is_space(c: char) -> bool {
    within(&SPACE, c)
}
"""

with open(OUT, "w", encoding="utf-8", newline="\n") as file:
    file.write(table("ALNUM", ranges(str.isalnum)) + "\n" + table("DECIMAL", ranges(str.isdecimal)) + "\n"
               + table("SPACE", ranges(str.isspace)) + CODE)
print("unicode.rs", sys.version.split()[0])
