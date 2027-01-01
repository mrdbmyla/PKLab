import argparse
import hashlib
import os
import plistlib
import stat
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = "PKLab.app"
NAME = "PKLab-macos.zip"
PAGES = {0x0100000C: 0x4000, 0x01000007: 0x1000}
RCODESIGN_SHA256 = "4763d9e8a66a01a5cff91ad77071ec8a7032f2ebd103ba78fccddab397bb5dea"
MINIMUMS = {
    "boxart": 25,
    "data/fonds": 25,
    "data/sprites": 1614,
    "data/hd": 1614,
    "data/snaps": 25,
    "data/ui": 461,
}
IMAGES = {".png", ".jpg", ".json"}
RESOURCES = f"{ROOT}/Contents/Resources"
PROGRAM = f"{ROOT}/Contents/MacOS/PKLab"
INFO = f"{ROOT}/Contents/Info.plist"
MARK = f"{RESOURCES}/PAQUET_INCOMPLET.txt"
REQUIRED = [
    PROGRAM,
    INFO,
    *(f"{RESOURCES}/{name}" for name in (
        "PKLab.icns", "pklab.html", "favicon.png",
        "mgba_gen2_bridge.lua", "mgba_gen3_bridge.lua",
        "licences/MoltenVK-LICENSE.txt", "licences/MoltenVK-TIERS.txt",
    )),
    f"{ROOT}/Contents/Frameworks/libMoltenVK.dylib",
]
LIMIT = 1024 * 1024 * 1024
REPOSITORY = Path(__file__).resolve().parents[2]


class Refused(Exception):
    pass


def safe(name):
    parts = name.removesuffix("/").split("/")
    return (
        name.isascii()
        and name.isprintable()
        and "\\" not in name
        and ":" not in name
        and parts[0] == ROOT
        and not any(part in ("", ".", "..") for part in parts)
    )


def read_archive(path):
    files, seen, total = {}, set(), 0
    with zipfile.ZipFile(path) as archive:
        for item in archive.infolist():
            name, mode = item.orig_filename, item.external_attr >> 16
            key = name.rstrip("/").lower()
            kind = stat.S_IFMT(mode)
            expected = stat.S_IFDIR if name.endswith("/") else stat.S_IFREG
            if not safe(name) or kind not in (0, expected) or key in seen:
                raise Refused(f"entrée refusée dans l'archive : {name!r}")
            seen.add(key)
            total += item.file_size
            if total > LIMIT:
                raise Refused("archive trop grosse")
            if not name.endswith("/"):
                files[name] = (archive.read(item), 0o100755 if mode & 0o111 else 0o100644)
    missing = [name for name in (PROGRAM, INFO) if name not in files]
    if missing or files[PROGRAM][1] != 0o100755:
        raise Refused("programme ou Info.plist absent, ou programme non exécutable")
    return files


def linked(path):
    info = os.lstat(path)
    return stat.S_ISLNK(info.st_mode) or bool(getattr(info, "st_file_attributes", 0) & 0x400)


def private_files(sources, minimums):
    found = {}
    for folder, least in minimums.items():
        top, count = sources / folder, 0
        if not top.is_dir() or linked(top):
            raise Refused(f"dossier absent ou lien : {folder}")
        for base, folders, names in os.walk(top):
            for name in folders + names:
                if linked(Path(base) / name):
                    raise Refused(f"lien dans les sources : {Path(base) / name}")
            for name in names:
                path = Path(base) / name
                if ".bak" in name or "avant" in name or name.endswith(".tsv"):
                    continue
                target = f"{RESOURCES}/{path.relative_to(sources).as_posix()}"
                if path.suffix.lower() not in IMAGES or not safe(target):
                    raise Refused(f"fichier inattendu dans les sources : {path}")
                found[target] = path.read_bytes()
                count += 1
        if count < least:
            raise Refused(f"{folder} : {count} fichiers sur {least} au moins")
    return found


def slices(data):
    found = {}
    try:
        magic, count = struct.unpack_from(">II", data)
        if magic != 0xCAFEBABE or count != len(PAGES):
            raise Refused("programme universel attendu (arm64 et x86_64)")
        for index in range(count):
            cpu, _, start, size = struct.unpack_from(">4I", data, 8 + 20 * index)
            piece = data[start:start + size]
            if cpu not in PAGES or cpu in found or start % PAGES[cpu] or len(piece) != size:
                raise Refused("tranche inattendue, double, mal alignée ou coupée")
            if struct.unpack_from("<II", piece) != (0xFEEDFACF, cpu):
                raise Refused("tranche d'une autre architecture que celle annoncée")
            found[cpu] = piece
    except struct.error:
        raise Refused("programme universel illisible") from None
    return list(found.values())


def code_directory(data):
    try:
        at, start = 32, None
        for _ in range(struct.unpack_from("<I", data, 16)[0]):
            command, size = struct.unpack_from("<II", data, at)
            if command == 0x1D:
                start = struct.unpack_from("<I", data, at + 8)[0]
            at += size
        if start is None or struct.unpack_from(">I", data, start)[0] != 0xFADE0CC0:
            raise Refused("tranche non signée")
        for index in range(struct.unpack_from(">I", data, start + 8)[0]):
            code = start + struct.unpack_from(">I", data, start + 16 + 8 * index)[0]
            magic, length = struct.unpack_from(">II", data, code)
            if magic != 0xFADE0C02 or data[code + 36:code + 38] != b"\x20\x02":
                continue
            hashes, _, special, count, limit = struct.unpack_from(">5I", data, code + 16)
            page = 1 << data[code + 39]
            if limit != start or count != (limit + page - 1) // page:
                raise Refused("signature de tranche incomplète")
            first = code + hashes
            for slot in range(count):
                sealed = data[first + 32 * slot:first + 32 * slot + 32]
                if sealed != hashlib.sha256(data[slot * page:min((slot + 1) * page, limit)]).digest():
                    raise Refused("tranche modifiée après sa signature")
            others = {slot: data[first - 32 * slot:first - 32 * slot + 32] for slot in range(1, special + 1)}
            return hashlib.sha256(data[code:code + length]).digest()[:20], others
    except (struct.error, IndexError):
        raise Refused("tranche illisible") from None
    raise Refused("tranche sans signature SHA-256")


def code_hashes(data):
    return [code_directory(piece)[0] for piece in slices(data)]


def check_seal(bundle):
    contents = bundle / "Contents"
    resources = contents / "_CodeSignature" / "CodeResources"
    program = contents / "MacOS" / "PKLab"
    if not resources.is_file():
        raise Refused("signature absente")
    listed = plistlib.loads(resources.read_bytes()).get("files2", {})
    present = {
        path.relative_to(contents).as_posix()
        for path in contents.rglob("*")
        if path.is_file() and path not in (resources, program, contents / "Info.plist")
    }
    if present != set(listed):
        raise Refused(f"ressources non scellées : {sorted(present ^ set(listed))[:5]}")
    for name, seal in listed.items():
        wanted = seal.get("hash2") if isinstance(seal, dict) else None
        if isinstance(seal, dict) and "cdhash" in seal:
            hashes = code_hashes((contents / name).read_bytes())
            wanted = str(seal.get("requirement", "")).lower()
            if seal["cdhash"] not in hashes or any(found.hex() not in wanted for found in hashes):
                raise Refused(f"signature scellée fausse ou d'une seule architecture : {name}")
            continue
        if wanted != hashlib.sha256((contents / name).read_bytes()).digest():
            raise Refused(f"empreinte scellée fausse : {name}")
    for piece in slices(program.read_bytes()):
        _, sealed = code_directory(piece)
        for slot, path in ((1, contents / "Info.plist"), (3, resources)):
            if sealed.get(slot) != hashlib.sha256(path.read_bytes()).digest():
                raise Refused(f"une architecture du programme ne scelle pas {path.name}")


def write_zip(tree, modes, target):
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as out:
        for path in [tree / ROOT, *sorted((tree / ROOT).rglob("*"))]:
            name = path.relative_to(tree).as_posix()
            folder = path.is_dir()
            info = zipfile.ZipInfo(name + "/" if folder else name)
            info.create_system = 3
            info.external_attr = (0o040755 if folder else modes.get(name, 0o100644)) << 16
            info.compress_type = zipfile.ZIP_STORED if folder else zipfile.ZIP_DEFLATED
            out.writestr(info, b"" if folder else path.read_bytes())


def assemble(archive, sources, output, sign, minimums=MINIMUMS):
    output = Path(output).resolve()
    if output.is_relative_to(REPOSITORY):
        raise Refused("la sortie doit rester hors du dépôt Git")
    files = read_archive(archive)
    for name, data in private_files(Path(sources), minimums).items():
        if name in files and files[name][0] != data:
            raise Refused(f"image différente de celle du runner : {name}")
        files.setdefault(name, (data, 0o100644))
    files.pop(MARK, None)
    plist = plistlib.loads(files[INFO][0])
    plist.pop("CFBundleDisplayName", None)
    files[INFO] = (plistlib.dumps(plist), 0o100644)
    missing = [name for name in REQUIRED if name not in files]
    if missing:
        raise Refused(f"paquet incomplet : {missing}")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as work:
        tree = Path(work) / "app"
        for name, (data, _) in files.items():
            target = tree / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        sign(tree / ROOT)
        check_seal(tree / ROOT)
        staged = Path(work) / NAME
        write_zip(tree, {name: mode for name, (_, mode) in files.items()}, staged)
        made = read_archive(staged)
        if any(name not in made for name in files):
            raise Refused("archive finale incomplète")
        os.replace(staged, output)
    return plist.get("CFBundleShortVersionString", "")


def rcodesign(tool):
    def run(*arguments):
        with tempfile.TemporaryDirectory() as empty:
            done = subprocess.run([str(tool), *arguments], cwd=empty, capture_output=True, text=True)
        if done.returncode:
            raise Refused(f"rcodesign {arguments[0]} : {done.stderr.strip()[-600:]}")
        return done.stdout

    def sign(bundle):
        run("sign", str(bundle))
        print(run("print-signature-info", str(bundle / "Contents" / "MacOS" / "PKLab"))[:1500])

    return sign


def main(arguments=None):
    parser = argparse.ArgumentParser(description="Assemble sur ce PC le paquet macOS complet à partir de l'archive d'essai du runner.")
    parser.add_argument("archive", type=Path, help="archive INCOMPLET produite par le runner")
    parser.add_argument("--sources", type=Path, required=True, help="dossier qui contient data et boxart")
    parser.add_argument("--sortie", type=Path, required=True, help=f"zip final, par exemple <dossier>\\{NAME}")
    parser.add_argument("--rcodesign", type=Path, required=True, help="rcodesign.exe 0.29.0")
    parser.add_argument("--verificateur", type=Path, help="pklab-livraison, pour l'accord de la mise à jour")
    options = parser.parse_args(arguments)
    try:
        if hashlib.sha256(options.rcodesign.read_bytes()).hexdigest() != RCODESIGN_SHA256:
            raise Refused("rcodesign : empreinte inattendue")
        version = assemble(options.archive, options.sources, options.sortie,
                           rcodesign(options.rcodesign.resolve()))
        if options.verificateur:
            subprocess.run([str(options.verificateur.resolve()), "mac",
                            str(options.sortie.resolve()), version], check=True)
    except (Refused, OSError, zipfile.BadZipFile, subprocess.CalledProcessError) as error:
        print(f"REFUS : {error}", file=sys.stderr)
        return 1
    data = options.sortie.read_bytes()
    print(f"{options.sortie} : {len(data)} octets, version {version}, sha256 {hashlib.sha256(data).hexdigest()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
