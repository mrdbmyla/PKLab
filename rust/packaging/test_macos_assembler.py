import hashlib
import plistlib
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path

import macos_assembler as assembler

MINIMUMS = {folder: 1 for folder in assembler.MINIMUMS}
PROGRAM = b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01program"
PLIST = {
    "CFBundleExecutable": "PKLab",
    "CFBundleIdentifier": "io.github.mrdbmyla.pklab",
    "CFBundleShortVersionString": "1.1.0",
    "CFBundleDisplayName": "PKLab (essai incomplet)",
}
MAIN = "PKLab.app/Contents/MacOS/PKLab"
LIBRARY = "PKLab.app/Contents/Frameworks/libMoltenVK.dylib"
LICENCES = "PKLab.app/Contents/Resources/licences"
MARK = "PKLab.app/Contents/Resources/PAQUET_INCOMPLET.txt"


def entry(out, name, data, mode):
    info = zipfile.ZipInfo(name)
    info.create_system, info.external_attr = 3, mode << 16
    out.writestr(info, data)


def signed_library(body=b"vulkan" * 2000):
    head = struct.pack("<8I", 0xFEEDFACF, 0x0100000C, 0, 6, 1, 16, 0, 0)
    start = len(head) + 16 + len(body)
    data = head + struct.pack("<4I", 0x1D, 16, start, 0) + body
    pages = [data[at:at + 4096] for at in range(0, start, 4096)]
    code = struct.pack(">9I4BI", 0xFADE0C02, 44 + 32 * len(pages), 0x20400, 2, 44, 0, 0, len(pages), start, 32, 2, 0, 12, 0)
    code += b"".join(hashlib.sha256(page).digest() for page in pages)
    return data + struct.pack(">5I", 0xFADE0CC0, 20 + len(code), 1, 0, 20) + code


def runner_archive(path, extra=(), without=()):
    files = {
        "PKLab.app/Contents/Info.plist": (plistlib.dumps(PLIST), 0o100644),
        MAIN: (PROGRAM, 0o100755),
        MARK: (b"boxart\n", 0o100644),
        "PKLab.app/Contents/Resources/PKLab.icns": (b"icns", 0o100644),
        "PKLab.app/Contents/Resources/pklab.html": (b"page", 0o100644),
        "PKLab.app/Contents/Resources/favicon.png": (b"icon", 0o100644),
        "PKLab.app/Contents/Resources/mgba_gen2_bridge.lua": (b"two", 0o100644),
        "PKLab.app/Contents/Resources/mgba_gen3_bridge.lua": (b"three", 0o100644),
        "PKLab.app/Contents/Resources/tool.sh": (b"tool", 0o100755),
        LIBRARY: (signed_library(), 0o100755),
        f"{LICENCES}/MoltenVK-LICENSE.txt": (b"apache", 0o100644),
        f"{LICENCES}/MoltenVK-TIERS.txt": (b"bsd", 0o100644),
        "PKLab.app/Contents/Resources/data/ui/balls/a.png": (b"ball", 0o100644),
    }
    with zipfile.ZipFile(path, "w") as out:
        entry(out, "PKLab.app/", b"", 0o040755)
        for name, (data, mode) in files.items():
            if name in without:
                continue
            entry(out, name, data, mode)
        for name, data, mode in extra:
            entry(out, name, data, mode)


def seal(bundle):
    contents = bundle / "Contents"
    listed = {}
    for path in sorted(contents.rglob("*")):
        name = path.relative_to(contents).as_posix()
        if path.is_file() and name not in ("Info.plist", "MacOS/PKLab") and not name.startswith("_CodeSignature/"):
            if name.startswith("Frameworks/"):
                listed[name] = {"cdhash": assembler.code_hash(path.read_bytes()), "requirement": "cdhash"}
                continue
            listed[name] = {"hash2": hashlib.sha256(path.read_bytes()).digest()}
    resources = contents / "_CodeSignature" / "CodeResources"
    resources.parent.mkdir(exist_ok=True)
    resources.write_bytes(plistlib.dumps({"files2": listed}))
    program = contents / "MacOS" / "PKLab"
    program.write_bytes(
        PROGRAM
        + hashlib.sha256((contents / "Info.plist").read_bytes()).digest()
        + hashlib.sha256(resources.read_bytes()).digest()
    )


class Assembly(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.root = Path(self.folder.name)
        self.sources = self.root / "sources"
        for folder in MINIMUMS:
            self.put(f"{folder}/image.png", folder.encode())
        self.put("data/ui/balls/a.png", b"ball")
        self.put("data/ui/index.json", b"{}")
        self.put("data/sprites/image.bak.png", b"old")
        self.put("data/secret/token.txt", b"never")
        self.archive = self.root / "runner.zip"
        self.output = self.root / "out" / "PKLab-macos-arm64.zip"
        runner_archive(self.archive)

    def tearDown(self):
        self.folder.cleanup()

    def put(self, name, data):
        path = self.sources / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    def run_assembly(self, sign=seal, output=None):
        assembler.assemble(self.archive, self.sources, output or self.output, sign, MINIMUMS)

    def refused(self, **options):
        with self.assertRaises(assembler.Refused):
            self.run_assembly(**options)
        self.assertFalse(options.get("output", self.output).exists())

    def test_images_are_added_modes_kept_and_marks_removed(self):
        self.run_assembly()
        with zipfile.ZipFile(self.output) as made:
            modes = {item.filename: item.external_attr >> 16 for item in made.infolist()}
            plist = plistlib.loads(made.read("PKLab.app/Contents/Info.plist"))
            self.assertEqual(made.read("PKLab.app/Contents/Resources/data/hd/image.png"), b"data/hd")
        self.assertEqual(modes[MAIN], 0o100755)
        self.assertEqual(modes["PKLab.app/Contents/Resources/tool.sh"], 0o100755)
        self.assertEqual(modes[LIBRARY], 0o100755)
        self.assertEqual(modes["PKLab.app/Contents/Resources/boxart/image.png"], 0o100644)
        self.assertEqual(modes["PKLab.app/Contents/"], 0o040755)
        self.assertIn("PKLab.app/Contents/Resources/data/ui/index.json", modes)
        self.assertIn("PKLab.app/Contents/_CodeSignature/CodeResources", modes)
        self.assertNotIn(MARK, modes)
        self.assertNotIn("CFBundleDisplayName", plist)
        self.assertFalse([name for name in modes if "secret" in name or ".bak" in name])

    def test_a_short_or_missing_folder_is_refused(self):
        (self.sources / "data/hd/image.png").unlink()
        self.refused()

    def test_an_unexpected_file_type_is_never_packed(self):
        self.put("boxart/notes.txt", b"private")
        self.refused()

    def test_an_image_that_differs_from_the_runner_is_refused(self):
        self.put("data/ui/balls/a.png", b"other")
        self.refused()

    def test_links_and_outside_paths_are_refused(self):
        hostile = [
            ("PKLab.app/Contents/link", b"/etc", 0o120777),
            ("PKLab.app/../../evil", b"x", 0o100644),
            ("Other.app/evil", b"x", 0o100644),
            ("PKLab.app/a\\..\\evil", b"x", 0o100644),
            ("PKLab.app/C:evil", b"x", 0o100644),
            ("PKLab.app/Contents/info.plist", b"x", 0o100644),
        ]
        for item in hostile:
            with self.subTest(item[0]):
                runner_archive(self.archive, [item])
                self.refused()
                self.assertFalse(list(self.root.rglob("evil")))

    def test_a_stale_or_missing_seal_is_refused(self):
        self.refused(sign=lambda bundle: None)

        def stale(bundle):
            seal(bundle)
            (bundle / "Contents/Resources/pklab.html").write_bytes(b"changed")

        self.refused(sign=stale)

        def unsealed(bundle):
            seal(bundle)
            (bundle / "Contents/Resources/late.png").write_bytes(b"late")

        self.refused(sign=unsealed)

    def test_a_package_without_its_vulkan_library_or_licence_is_refused(self):
        for name in (LIBRARY, f"{LICENCES}/MoltenVK-LICENSE.txt", f"{LICENCES}/MoltenVK-TIERS.txt"):
            with self.subTest(name):
                runner_archive(self.archive, without=[name])
                self.refused()

    def test_a_library_changed_after_the_seal_is_refused(self):
        good = signed_library()
        changed = bytearray(good)
        changed[5000] ^= 1
        for data in (bytes(changed), signed_library(b"other" * 3000), good[:40], PROGRAM, b"x86"):
            def swapped(bundle, data=data):
                seal(bundle)
                (bundle / "Contents/Frameworks/libMoltenVK.dylib").write_bytes(data)

            with self.subTest(len(data)):
                self.refused(sign=swapped)

    def test_the_output_never_lands_in_the_repository(self):
        self.refused(output=Path(assembler.__file__).parent / "PKLab-macos-arm64.zip")


if __name__ == "__main__":
    unittest.main()
