from contextlib import suppress
import hashlib
import json
import os
import shutil
import stat
import struct
from functools import lru_cache
from pathlib import Path
import tempfile
import time
import warnings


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


DS_SAVE_SIZES = {512, 8192, 65536, 131072, 262144, 524288, 1048576, 8388608, 16777216, 67108864}


def _save_signature(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return None
    if not stat.S_ISREG(info.st_mode):
        raise OSError("Fichier de sauvegarde non ordinaire")
    return info.st_size, info.st_mtime_ns, info.st_ctime_ns, info.st_ino


def _backup(path, destination, size):
    try:
        output = destination.open("xb")
    except FileExistsError:
        output = tempfile.NamedTemporaryFile(dir=path.parent, prefix=path.name + ".", suffix=".bak", delete=False)
    with output, path.open("rb") as source:
        shutil.copyfileobj(source, output)
        if output.tell() != size:
            raise OSError("Sauvegarde de secours incomplète")
        output.flush()
        os.fsync(output.fileno())


def adopt_relocated_save(sav, *, log=warnings.warn, busy=None):
    if not sav:
        return False
    sav = Path(sav)
    strays = [sav.with_name(sav.stem + f".ml{n}.sav") for n in range(10)]

    def snapshot():
        return {p: sig for p in strays if (sig := _save_signature(p)) is not None}

    files = snapshot()
    if not files:
        return False
    main = _save_signature(sav)
    sizes = {main[0]} if main else DS_SAVE_SIZES
    valid = [p for p, sig in files.items() if sig[0] and sig[0] in sizes]
    now = time.time_ns()
    if (len(valid) != 1 or files[valid[0]][1] > now
            or (main and (main[1] > now or main[1] == files[valid[0]][1]))):
        log("[Sauvegarde] Taille ou dates incertaines, ou plusieurs fichiers .mlN.sav : fichiers conservés.")
        return False
    stray = valid[0]

    def check(expected):
        try:
            running = busy and busy()
        except Exception as error:
            raise OSError(f"Vérification de melonDS impossible : {error}") from error
        if running:
            raise OSError("melonDS est encore actif")
        if snapshot() != files or _save_signature(sav) != expected:
            raise OSError("Sauvegarde modifiée pendant la récupération")

    check(main)
    adopted = main is None or files[stray][1] > main[1]
    if adopted:
        if main:
            _backup(sav, sav.with_name(f"{sav.name}.{main[1] // 10**9}.bak"), main[0])
        fd, temporary = tempfile.mkstemp(prefix=sav.name + ".", suffix=".tmp", dir=sav.parent)
        try:
            with os.fdopen(fd, "wb") as file, stray.open("rb") as source:
                shutil.copyfileobj(source, file)
                file.flush()
                os.fsync(file.fileno())
            os.utime(temporary, ns=(files[stray][1], files[stray][1]))
            if os.stat(temporary).st_size != files[stray][0]:
                raise OSError("Copie de sauvegarde incomplète")
            check(main)
            if main:
                os.replace(temporary, sav)
            else:
                os.link(temporary, sav)
        except BaseException:
            with suppress(OSError):
                os.remove(temporary)
            raise
    try:
        if main is None:
            os.remove(temporary)
        current = _save_signature(sav) if adopted else main
        _backup(stray, stray.with_name(stray.name + ".bak"), files[stray][0])
        check(current)
        readonly = os.name == "nt" and not stray.stat().st_mode & stat.S_IWRITE
        if readonly:
            stray.chmod(stat.S_IWRITE)
        try:
            stray.unlink()
        except OSError:
            if readonly:
                with suppress(OSError):
                    stray.chmod(stat.S_IREAD)
            raise
    except OSError as error:
        log(f"[Sauvegarde] Échec de l’archivage de {stray.name} : {error}")
    return adopted
