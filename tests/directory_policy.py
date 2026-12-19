"""Offline checks for the AD interactive logon rights importer."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
from directory_policy import compile_profile

PROFILE = f"ad|dc.lab.test|{'a'*64}|alice@lab.test|cn=alice|{'b'*32}|cn=allowed"
SECTION = "[Privilege Rights]\r\n"
ALLOW = "SeInteractiveLogonRight = "
DENY = "SeDenyInteractiveLogonRight = "
SID = "*S-1-5-21-1-2-3-1000"
WIRE = "010500000000000515000000010000000200000003000000e8030000"


class ImportTests(unittest.TestCase):
    def test_utf16_export_and_digest(self):
        with tempfile.TemporaryDirectory() as work:
            profile, template, output = [Path(work) / p for p in ("base", "rights.inf", "new")]
            profile.write_text(PROFILE + "|logonHours\n")
            template.write_bytes((SECTION + ALLOW + SID + "\r\n" + DENY + "\r\n").encode("utf-16"))
            args = [sys.executable, ROOT / "scripts/directory_policy.py", profile, template, output]
            result = subprocess.run(args, capture_output=True, check=True)
            data = output.read_bytes()
            self.assertEqual(data.decode(), PROFILE + "|logonHours|allow=" + WIRE + "|deny=\n")
            self.assertEqual(result.stdout.strip().decode(), hashlib.sha256(data).hexdigest())
            self.assertNotEqual(subprocess.run(args, capture_output=True).returncode, 0)
            self.assertEqual(output.read_bytes(), data)

    def test_invalid_export(self):
        for line in (DENY + "Administrators", DENY + "*S-1-5-32-544", ALLOW + SID + ",",
                     DENY + SID + "\n" + DENY + SID, ALLOW + SID + "99999999999",
                     DENY + ",".join([SID] * 100), "UnrelatedRight = " + SID):
            with self.subTest(line=line), self.assertRaises(ValueError):
                compile_profile(PROFILE, SECTION + line)

    def test_no_reimport(self):
        for base in (PROFILE + '|deny=' + WIRE, PROFILE.replace('ad|', 'ldap|')):
            with self.assertRaises(ValueError):
                compile_profile(base, SECTION + ALLOW + SID)


if __name__ == '__main__':
    unittest.main()
