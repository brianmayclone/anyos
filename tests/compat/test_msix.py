"""Synthetic file and manifest validation tests, independent of signing tools."""
import base64
import hashlib
from io import BytesIO
from pathlib import Path
import tempfile
import unittest
from zipfile import ZipFile

import msix


class MSIXTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def unpack(self, data, mapped, extra=None):
        blocks = ""
        for pos in range(0, len(mapped), 65536):
            digest = hashlib.sha256(mapped[pos:pos + 65536]).digest()
            blocks += f'<Block Hash="{base64.b64encode(digest).decode()}"/>'
        stream = BytesIO()
        with ZipFile(stream, "w") as archive:
            archive.writestr("AppxBlockMap.xml", f"""
                <BlockMap xmlns="{msix.MAP[1:-1]}"
                          HashMethod="http://www.w3.org/2001/04/xmlenc#sha256">
                  <File Name="sub\\a file" Size="{len(data)}">{blocks}</File>
                </BlockMap>""")
            archive.writestr("sub/a%20file", data)
            if extra:
                archive.writestr(extra, b"")
        with ZipFile(stream) as archive:
            return msix.unpack(archive, self.root)

    def test_partial_last_block(self):
        data = b"x" * 65536 + b"y"
        self.assertEqual(self.unpack(data, data), 1)
        self.assertEqual((self.root / "sub/a file").read_bytes(), data)

    def test_modified_block(self):
        with self.assertRaisesRegex(ValueError, "invalid block"):
            self.unpack(b"abc", b"abd")

    def test_missing_block(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            self.unpack(b"abc", b"")

    def test_unmapped_file(self):
        with self.assertRaisesRegex(ValueError, "unmapped"):
            self.unpack(b"", b"", "extra")

    def test_reject_aliases_and_unsafe_names(self):
        for name in ("SUB/a file", "%2e%2e/file", "/file", "dir/CON.txt", "a:b", "a%5cb"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.unpack(b"", b"", name)

    def test_desktop_manifest(self):
        (self.root / "example.exe").touch()
        (self.root / "AppxManifest.xml").write_text(f"""
          <Package xmlns="{msix.MANIFEST[1:-1]}">
            <Identity ProcessorArchitecture="x64" Name="Example.App" Version="1.2.3.4" Publisher="CN=Example, S=State"/>
            <Applications>
              <Application Id="Desktop" Executable="example.exe"
                           EntryPoint="Windows.FullTrustApplication"/>
              <Application Id="Other" Executable="example.exe"
                           EntryPoint="Windows.PartialTrustApplication"/>
            </Applications>
          </Package>""")
        subject = "CN=Example,ST=State"
        self.assertEqual(msix.application(self.root, "Desktop", subject), "example.exe")
        fields = msix.receipt(self.root, "Desktop", "example.exe").splitlines()
        self.assertEqual(len(fields), 11)
        self.assertTrue(fields[0].endswith(fields[6] + r"\example.exe"))
        self.assertEqual(fields[7], fields[5] + "!Desktop")
        self.assertEqual(fields[9], hashlib.sha256(b"").hexdigest())
        with self.assertRaisesRegex(ValueError, "publisher"):
            msix.application(self.root, "Desktop", "CN=Other")
        with self.assertRaisesRegex(ValueError, "full trust"):
            msix.application(self.root, "Other", subject)


if __name__ == "__main__":
    unittest.main()
