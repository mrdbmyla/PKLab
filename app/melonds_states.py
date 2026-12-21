import hashlib
import json
import os
import shutil
import struct
from functools import lru_cache
from pathlib import Path
import tempfile


def _signature(path):
    stat = path.stat()
    return stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns, stat.st_ino


@lru_cache(maxsize=128)
def _digest(path, signature):
    with path.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    if _signature(path) != signature:
        raise OSError("File changed during hashing")
    return digest


def _sha(path):
    return _digest(path, _signature(path))


def slot(base, rom, *, create=False):
    rom = Path(rom).resolve()
    key = hashlib.sha256(os.fsencode(os.path.normcase(str(rom)))).hexdigest()
    library = Path(base) / "melonds_states" / key
    if not create and not library.is_dir():
        return None
    folder = library / _sha(rom)
    if create:
        folder.mkdir(parents=True, exist_ok=True)
    return folder / (rom.stem + ".ml1")


def _metadata(state):
    return state.with_suffix(".ml1.pklab.json")


def seal(state):
    state = Path(state)
    with state.open("rb") as file:
        if file.read(4) != b"MELN":
            raise ValueError("Invalid melonDS state")
    manifest = {"rom": state.parent.name, "state": _sha(state)}
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=state.parent, delete=False) as file:
        temp = Path(file.name)
        json.dump(manifest, file)
    try:
        temp.replace(_metadata(state))
    finally:
        temp.unlink(missing_ok=True)


def matches(state):
    if state is None:
        return False
    state = Path(state)
    try:
        manifest = json.loads(_metadata(state).read_text(encoding="utf-8"))
        return manifest == {"rom": state.parent.name, "state": _sha(state)}
    except (OSError, ValueError):
        return False


def _cartridge(state, header):
    with Path(state).open("rb") as file:
        magic, major, _, length = struct.unpack("<4sHHI", file.read(12))
        if magic != b"MELN" or major not in (12, 13) or length != os.fstat(file.fileno()).st_size:
            return None
        prefix = file.read(0x401000 - 12)
        position = prefix.find(header, 0x3FFE00 - 12)
        if not 0x3FFE00 - 12 <= position < 0x400E00 - 12:
            return None
        offset = 16
        while offset + 16 <= length:
            file.seek(offset)
            tag, section_length = struct.unpack("<4sI", file.read(8))
            if not 16 <= section_length <= length - offset:
                return None
            if tag == b"NDSC":
                if section_length != 16455:
                    return None
                file.seek(offset + section_length - 8)
                return struct.unpack("<II", file.read(8))
            offset += section_length
    return None


def _rom_header(rom):
    with Path(rom).open("rb") as file:
        header = file.read(0x170)
    if len(header) != 0x170:
        raise ValueError("Invalid DS ROM header")
    return header


def legacy(rom):
    if not rom:
        return None
    state = Path(rom).with_suffix(".ml1")
    try:
        if state.is_file() and _cartridge(state, _rom_header(rom)) is not None:
            return state
    except (OSError, ValueError, struct.error):
        pass
    return None


def migrate(old, witness, rom):
    old, witness = Path(old), Path(witness)
    try:
        header = _rom_header(rom)
        with tempfile.TemporaryDirectory(dir=witness.parent) as temp:
            candidate = Path(temp) / witness.name
            shutil.copy2(old, candidate)
            previous = _cartridge(candidate, header)
            if previous is None or previous != _cartridge(witness, header):
                return False
            candidate.replace(witness)
        seal(witness)
        return True
    except (OSError, ValueError, struct.error):
        return False


def copy_save(source, target):
    fd, temporary = tempfile.mkstemp(prefix=target.name + ".", suffix=".tmp", dir=target.parent)
    try:
        with os.fdopen(fd, "wb") as file, source.open("rb") as src:
            shutil.copyfileobj(src, file)
            file.flush()
            os.fsync(file.fileno())
        shutil.copystat(source, temporary)
        os.replace(temporary, target)
    finally:
        Path(temporary).unlink(missing_ok=True)


def available_save(path):
    candidate = path
    index = 0
    while os.path.lexists(candidate):
        index += 1
        candidate = path.with_name(f"{path.stem}.{index}{path.suffix}")
    return candidate


def adopt_save(source, sav):
    if sav.is_file():
        backup = sav.with_name(f"{sav.name}.{int(sav.stat().st_mtime)}.bak")
        copy_save(sav, available_save(backup))
    copy_save(source, sav)


def adopt_relocated_save(sav):
    if not sav:
        return False
    sav = Path(sav)
    strays = [sav.with_name(sav.stem + f".ml{n}.sav") for n in range(10)]
    strays = [p for p in strays if p.is_file()]
    if not strays:
        return False
    newest = max(strays, key=lambda p: p.stat().st_mtime_ns)
    size = newest.stat().st_size
    if not size or (sav.is_file() and sav.stat().st_size != size):
        return False
    adopted = not sav.is_file() or newest.stat().st_mtime_ns > sav.stat().st_mtime_ns
    if adopted:
        adopt_save(newest, sav)
    for stray in strays:
        os.replace(stray, stray.with_name(stray.name + ".bak"))
    return adopted
