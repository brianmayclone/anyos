"""Prepared packages against the installer of WXE, built for this machine.

    python3 tests/compat/test_msix_install.py

The packages are complete: the digests in the signature stand-in fit unless a
test changes the file afterwards. After every rejection the folder of the
packages has to be empty and no package may be registered.
"""
import base64
import ctypes as c
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
import zlib

REPO = Path(__file__).resolve().parents[2]
PUBLISHER = "CN=Example"
CORRUPT, NO_SIGNATURE, BAD_DIGEST = "80080206", "800b0100", "80096010"
BLOCK_MAP, BAD_BLOCK, MANIFEST = "80080205", "80080207", "80080204"


def build(folder, *, stage=False):
    wxe, zlib_dir = REPO / "libs/libwxecore/win32", REPO / "third_party/libgit2/deps/zlib"
    bear = REPO / "third_party/bearssl"
    out = folder / "msix_host"
    flags = ["-O1", "-g", "-no-pie", "-fsanitize=address,undefined", "-fno-sanitize-recover=undefined", "-fshort-wchar", "-fno-builtin",
             "-D__declspec(x)=", "-D__stdcall=", "-D__cdecl=", "-w", "-DZ_SOLO", "-I", bear / "inc", "-I", bear / "src", "-I", zlib_dir]
    sources = [wxe / f"{n}.c" for n in ("msix_archive", "msix_deploy", "package_identity", "package_inventory", "xml_parser", "xml_query")]
    sources += [zlib_dir / f"{n}.c" for n in ("inflate", "inftrees", "inffast", "adler32", "crc32", "zutil")]
    sources += [bear / "src" / f"{n}.c" for n in ("hash/sha2small", "codec/dec32be", "codec/enc32be")]
    if stage:
        flags.extend(["-DWXE_STAGE_HOST", "-ffunction-sections", "-Wl,--gc-sections", "-I", wxe])
        sources.extend([Path(__file__).with_name("winrt_stage_host.c"), wxe / "package_manager.c"])
    subprocess.run(["gcc", *flags, Path(__file__).with_name("msix_host.c"), *sources, "-o", out], check=True)
    return out


def manifest(publisher=PUBLISHER, name="Example.App", version="1.0.0.0"):
    return (f'<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"><Identity Name="{name}" '
            f'Publisher="{publisher}" Version="{version}" ProcessorArchitecture="x64"/></Package>').encode()


def block_map(files):
    text = '<BlockMap xmlns="http://schemas.microsoft.com/appx/2010/blockmap" HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">'
    for name, data in files:
        text += f'<File Name="{name}" Size="{len(data)}">'
        for at in range(0, len(data), 65536):
            text += f'<Block Hash="{base64.b64encode(hashlib.sha256(data[at:at + 65536]).digest()).decode()}"/>'
        text += "</File>"
    return (text + "</BlockMap>").encode()


def archive(files, attributes=None):
    """The records and the central directory of FILES, deflated."""
    records, central = b"", []
    for name, data in files:
        raw = name.encode() if isinstance(name, str) else name
        z = zlib.compressobj(9, zlib.DEFLATED, -15)
        packed = z.compress(data) + z.flush()
        sizes = struct.pack("<III", zlib.crc32(data), len(packed), len(data))
        head = struct.pack("<HHHHH", 20, 0x800, 8, 0, 0) + sizes + struct.pack("<HH", len(raw), 0)
        # Made by Unix, so that a mode can claim to be a symbolic link.
        central.append(struct.pack("<IH", 0x02014b50, 0x314) + head + struct.pack("<HHHII", 0, 0, 0, (attributes or {}).get(name, 0), len(records)) + raw)
        records += struct.pack("<I", 0x04034b50) + head + raw + packed
    return records, central


def close(records, central):
    directory = b"".join(central)
    return directory + struct.pack("<IHHHHIIH", 0x06054b50, 0, 0, len(central), len(central), len(directory), len(records), 0)


def package(files, *, mapped=None, publisher=PUBLISHER, status=0, sign=True, attributes=None, text=None, late=()):
    """FILES are (name in the archive, data). MAPPED are the names in the map."""
    files = [("AppxManifest.xml", text or manifest())] + list(files)
    blocks = block_map(mapped if mapped is not None else [(n.replace("/", "\\"), d) for n, d in files])
    types = b"<Types/>"
    records, central = archive(files + [("AppxBlockMap.xml", blocks), ("[Content_Types].xml", types)], attributes)
    if not sign:
        return records + close(records, central)
    digest = lambda data: hashlib.sha256(data).digest()
    signature = b"PKCX" + struct.pack("<I", status) + digest(records) + digest(close(records, central))
    signature += digest(types) + digest(blocks) + bytes(32) + struct.pack("<i", 0) + publisher.encode("utf-16-le")
    more, tail = archive([("AppxSignature.p7x", signature), *late])
    for i, record in enumerate(tail):
        offset = struct.unpack_from("<I", record, 42)[0] + len(records)
        tail[i] = record[:42] + struct.pack("<I", offset) + record[46:]
    records += more
    return records + close(records, central + tail)


class InstallTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tools = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tools.cleanup)
        cls.program = build(Path(cls.tools.name))

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.outside = Path(temp.name)
        self.root = self.outside / "a/b/c/drive"
        self.packages = self.root / "Program Files/WindowsApps"
        self.packages.mkdir(parents=True)
        self.full = "Example.App_1.0.0.0_x64__" + self.identifier()

    @staticmethod
    def identifier():
        value = int.from_bytes(hashlib.sha256(PUBLISHER.encode("utf-16-le")).digest()[:8], "big") << 1
        return "".join("0123456789abcdefghjkmnpqrstvwxyz"[value >> (60 - 5 * i) & 31] for i in range(13))

    def run_host(self, *arguments, data=None):
        if data is not None:
            (self.root / "p.msix").write_bytes(data)
        out = subprocess.run([self.program, self.root, *arguments], check=True, capture_output=True, text=True).stdout
        return [tuple(line.split()) for line in out.splitlines()]

    def everything(self):
        return sorted(str(p.relative_to(self.outside)) for p in self.outside.rglob("*") if p.name != "p.msix")

    def rejects(self, data, *codes, options=()):
        before = self.everything()
        [(status, keys, menu)] = self.run_host(*options, "add", "C:\\p.msix", data=data)
        self.assertIn(status, codes)
        self.assertEqual(keys, "0", "a registration is left")
        self.assertEqual(menu, "0", "a menu entry is left")
        self.assertEqual(self.everything(), before, "files are left")

    def test_install_and_remove(self):
        big = os.urandom(150000)
        files = [("app.exe", b"program"), ("sub/a%20file", big), ("empty", b"")]
        mapped = [("AppxManifest.xml", manifest()), ("app.exe", b"program"), ("sub\\a file", big), ("empty", b"")]
        data = package(files, mapped=mapped)
        self.assertEqual(self.run_host("add", "C:\\p.msix", data=data), [("00000000", "1", "1")])
        self.assertEqual((self.packages / self.full / "sub/a file").read_bytes(), big)
        self.assertEqual(self.run_host("add", "C:\\p.msix", "remove", self.full), [("00000000", "1", "1"), ("00000000", "0", "0")])
        self.assertEqual(list(self.packages.iterdir()), [])

    def test_every_changed_byte(self):
        data = package([("app.exe", b"program" * 20)])
        for at in range(len(data)):
            changed = bytearray(data)
            changed[at] ^= 1
            with self.subTest(offset=at):
                (self.root / "p.msix").write_bytes(changed)
                [(status, keys, menu)] = self.run_host("add", "C:\\p.msix")
                if status == "00000000":
                    # Bytes that nothing reads: CRC and other fields of the signature's own record.
                    self.assertGreaterEqual(at, data.index(b"AppxSignature.p7x") - 30)
                    self.run_host("remove", self.full)
                    subprocess.run(["rm", "-r", self.packages / self.full], check=True)
                else:
                    self.assertEqual(keys, "0")
                self.assertEqual(list(self.packages.iterdir()), [])

    def test_changed_file_with_old_map(self):
        # The archive fits its signature, only one block differs from the map.
        mapped = [("AppxManifest.xml", manifest()), ("first", b"1"), ("app.exe", b"program")]
        self.rejects(package([("first", b"1"), ("app.exe", b"prograM")], mapped=mapped), BAD_BLOCK)

    def test_changed_map(self):
        data = package([("app.exe", b"program")])
        # Same archive, but the signature vouches for another map.
        digest = hashlib.sha256(block_map([("AppxManifest.xml", manifest()), ("app.exe", b"program")])).digest()
        start = data.index(b"AppxSignature.p7x") + 17
        signature = zlib.decompressobj(-15).decompress(data[start:])
        self.assertIn(digest, signature)
        self.rejects(self.resign(data, signature.replace(digest, bytes(32))), BAD_DIGEST)

    @staticmethod
    def resign(data, signature):
        """DATA with another signature at the end."""
        start = data.index(b"AppxSignature.p7x") - 30
        end = len(data) - 22
        count, size, offset = struct.unpack_from("<HII", data, end + 10)
        directory = data[offset:offset + size]
        last = directory.index(b"AppxSignature.p7x") - 46
        more, tail = archive([("AppxSignature.p7x", signature)])
        record = tail[0][:42] + struct.pack("<I", start) + tail[0][46:]
        records = data[:start] + more
        directory = directory[:last] + record
        return records + directory + struct.pack("<IHHHHIIH", 0x06054b50, 0, 0, count, count, len(directory), len(records), 0)

    def test_signature_and_certificate(self):
        files = [("app.exe", b"program")]
        self.rejects(package(files, sign=False), NO_SIGNATURE)
        for status in ("800b0109", "800b010a", "800b010c", "80096010", "80092013"):
            with self.subTest(status=status):
                self.rejects(package(files, status=int(status, 16)), status)
        self.rejects(package(files, publisher="CN=Somebody else"), "8007000b")

    def test_names_that_leave_the_folder(self):
        for name in ("../evil", "../../evil", "sub/../../evil", "sub/../evil", "%2e%2e/evil", "%2E%2E%5Cevil", "..\\evil", "sub\\..\\..\\evil",
                     "/evil", "//server/share/evil", "\\evil", "C:/evil", "C:evil", "%43%3a/evil", "./evil", "sub//evil", "sub/", "...", ".. /evil",
                     "evil:stream", "evil.", "evil ", "nul%00.txt", b"\xc0\xae\xc0\xae/evil", b"\xff", ""):
            shown = name if isinstance(name, str) else "x"
            for mapped in (shown, shown.replace("/", "\\")):
                with self.subTest(name=name, mapped=mapped):
                    listed = [("AppxManifest.xml", manifest()), (mapped, b"x")]
                    self.rejects(package([(name, b"x")], mapped=listed), CORRUPT, BLOCK_MAP)

    def test_links(self):
        # A Unix mode of a link in the archive is just a file with a text.
        target = b"../../../../evil"
        data = package([("link", target), ("link2", b"x")], attributes={"link": 0o120777 << 16})
        self.assertEqual(self.run_host("add", "C:\\p.msix", data=data), [("00000000", "1", "1")])
        written = self.packages / self.full / "link"
        self.assertFalse(written.is_symlink())
        self.assertEqual(written.read_bytes(), target)
        subprocess.run(["rm", "-r", self.packages / self.full], check=True)
        # A file below it needs a folder of the same name.
        self.rejects(package([("link", target), ("link/evil", b"x")], attributes={"link": 0o120777 << 16}), "80070002", "80070005", "80070003", "800700b7")

    def test_links_in_leftovers(self):
        # Links in the folder of an interrupted run are removed, not followed.
        precious = self.outside / "precious"
        precious.mkdir()
        (precious / "file").write_text("keep")
        left = self.packages / self.full
        left.mkdir()
        (left / "folder").symlink_to(precious)
        (left / "app.exe").symlink_to(precious / "file")
        data = package([("app.exe", b"program"), ("folder/file", b"new")])
        self.assertEqual(self.run_host("add", "C:\\p.msix", data=data), [("00000000", "1", "1")])
        self.assertEqual((precious / "file").read_text(), "keep")
        self.assertFalse((left / "folder").is_symlink())
        self.assertEqual((left / "app.exe").read_bytes(), b"program")

    def test_lists_that_do_not_fit(self):
        files, m = [("app.exe", b"program")], ("AppxManifest.xml", manifest())
        self.rejects(package(files, mapped=[m]), BLOCK_MAP)                                      # not listed
        self.rejects(package(files, mapped=[m, ("app.exe", b"program"), ("more", b"x")]), BLOCK_MAP)  # not there
        self.rejects(package(files, mapped=[m, ("app.exe", b"program"), ("app.exe", b"program")]), BLOCK_MAP)
        self.rejects(package(files * 2), "80070050", "800700b7", BLOCK_MAP)                      # twice
        self.rejects(package(files, late=[("evil", b"x")]), CORRUPT)                            # behind the signature
        self.rejects(package(files)[:-30], CORRUPT)
        self.rejects(package(files, text=b"<Package/>"), MANIFEST)
        self.rejects(package(files, text=manifest(name="..\\..\\evil")), MANIFEST)

    def test_interruptions(self):
        data = package([("one", os.urandom(200000)), ("sub/two", os.urandom(200000)), ("sub/three", b"3")])
        for writes in range(4):
            with self.subTest(writes=writes):
                self.rejects(data, "80070070", options=("disk", str(writes)))
        for values in range(2):
            with self.subTest(values=values):
                self.rejects(data, "80070005", options=("registry", str(values)))
        # The same package installs afterwards.
        self.assertEqual(self.run_host("add", "C:\\p.msix", data=data), [("00000000", "1", "1")])


if __name__ == "__main__":
    unittest.main()
