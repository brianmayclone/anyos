"""Host regression for opening LXE downloads. Never run the installer or open a window."""
import configparser
import os
import shutil
from pathlib import Path
import subprocess
import tempfile
import unittest


LINKS = Path(__file__).resolve().parents[2] / "bin/lxe/linux/links"

# Return the actual working directory and argument boundaries to the test.
WRAPPER = r"""
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int __wrap_execv(const char *file, char *const argv[]) {
    char *cwd = getcwd(NULL, 0);
    if (!cwd) exit(100);
    printf("%s%c%s%c", cwd, 0, file, 0);
    free(cwd);
    for (size_t i = 0; argv[i]; ++i) printf("%s%c", argv[i], 0);
    exit(0);
}
"""


class Installer(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.root = Path(tmp.name).resolve()
        cls.downloads = cls.root / "Meine Downloads"
        cls.downloads.mkdir()
        cls.helper = cls.root / "xdg-open"
        wrapper = cls.root / "wrapper.c"
        wrapper.write_text(WRAPPER)
        subprocess.run(["cc", "-O2", "-Wall", "-Wextra", LINKS / "main.c", wrapper,
                        "-Wl,--wrap=execv", "-lxcb", "-o", cls.helper], check=True)

    @unittest.skipUnless(shutil.which("gio"), "needs GIO")
    def test_gio_defaults(self):
        apps = self.root / "applications"
        apps.mkdir()
        shutil.copy(LINKS / "mimeapps.list", apps)
        desktop = "anyos-installer.desktop"
        # GIO ignores entries whose executable is absent from this computer.
        text = (LINKS / desktop).read_text().replace("/usr/local/bin/xdg-open", "/bin/true")
        (apps / desktop).write_text(text)
        env = dict(os.environ, XDG_DATA_HOME=str(self.root), XDG_CONFIG_HOME=str(self.root),
                   XDG_CONFIG_DIRS=str(self.root), LC_ALL="C")
        for mime in ("application/x-msi", "application/vnd.microsoft.portable-executable",
                     "application/vnd.debian.binary-package"):
            result = subprocess.check_output(["gio", "mime", mime], env=env)
            self.assertTrue(result.splitlines()[0].endswith(desktop.encode()), result)

    def test_registration(self):
        desktop = "anyos-installer.desktop"
        config = configparser.ConfigParser(interpolation=None)
        config.read([LINKS / desktop, LINKS / "mimeapps.list"])
        entry = config["Desktop Entry"]
        self.assertEqual(entry["Exec"], "/usr/local/bin/xdg-open --installer %f")
        types = set(entry["MimeType"].strip(";").split(";"))
        for aliases in ({"application/x-ms-dos-executable", "application/vnd.microsoft.portable-executable",
                         "application/x-msdownload", "application/x-dosexec"},
                        {"application/x-msi", "application/x-ms-installer"},
                        {"application/vnd.debian.binary-package", "application/x-debian-package"}):
            self.assertTrue(types & aliases, aliases)
        self.assertNotIn("application/octet-stream", types)
        defaults = config["Default Applications"]
        for mime in types:
            self.assertEqual(defaults[mime].rstrip(";"), desktop)
        self.assertEqual(defaults["x-scheme-handler/https"].rstrip(";"), "anyos-browser.desktop")

    def invoke(self, *args):
        return subprocess.run([self.helper, "--installer", *args], cwd=self.root, capture_output=True)

    def test_argument_and_directory(self):
        for name in ("Prüfung (1).exe", "--choose.msi", "hello.deb", "Copy & Paste.EXE"):
            with self.subTest(name=name):
                path = self.downloads / name
                path.touch()
                result = self.invoke(path)
                self.assertEqual(result.returncode, 0, result.stderr)
                cwd, file, command, *args = result.stdout.decode().split("\0")
                self.assertEqual(cwd, str(self.downloads))
                self.assertEqual(file, "/usr/local/bin/aos")
                self.assertEqual(Path(command).name, "aos")
                self.assertEqual(args, ["/System/bin/open", "./" + name, ""])

    def test_rejected_before_exec(self):
        package = self.downloads / "setup.exe"
        package.touch()
        directory = self.downloads / "folder.msi"
        directory.mkdir()
        link = self.downloads / "link.exe"
        link.symlink_to(package)
        other = self.downloads / "setup.exe.txt"
        other.touch()
        for args in ((), (directory,), (link,), (other,), (self.downloads / "missing.deb",),
                     (package.relative_to(self.root),), (package, "extra")):
            with self.subTest(args=args):
                result = self.invoke(*args)
                self.assertGreater(result.returncode, 0)
                self.assertEqual(result.stdout, b"")


if __name__ == "__main__":
    unittest.main()
