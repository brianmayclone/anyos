"""Offline Store estimates against small Debian Packages indexes."""
from io import StringIO
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "apps/store"))
from details_sizes import sizes
sys.path.pop(0)


def record(name, size=1, kib=1, fields="", arch="amd64", version="1"):
    return (f"Package: {name}\nArchitecture: {arch}\nVersion: {version}\n"
            f"Filename: pool/{name}.deb\nSize: {size}\nInstalled-Size: {kib}\n"
            f"{fields}\n\n")


class DetailsSizes(unittest.TestCase):
    def test_shared_and_cyclic_dependencies_per_install(self):
        packages = (record("one", 10, 2, "Depends: lib:any (>= 3), lib, base", version="2:3-4")
                    + record("two", 20, 3, "Depends: lib\nRecommends: extra")
                    + record("lib", 5, 6, "Pre-Depends: cycle", arch="all")
                    + record("cycle", 7, 1, "Depends: lib")
                    + record("extra", 900))
        installed = {"base"}
        self.assertEqual(sizes(StringIO(packages), {"one", "two"}, installed),
                         {"one": ("2:3-4", 22, 9 * 1024), "two": ("1", 32, 10 * 1024)})
        self.assertEqual(installed, {"base"})

    def test_predepends_before_alternatives_and_installed_roots(self):
        packages = (record("app", fields="Depends: huge | selected,\n huge | base\nPre-Depends: selected")
                    + record("huge", 100) + record("selected", 3) + record("base"))
        self.assertEqual(sizes(StringIO(packages), {"app", "base"}, {"base"}),
                         {"app": ("1", 4, 2048), "base": ("1", 0, 0)})

    def test_providers_and_exact_names(self):
        packages = (record("app", fields="Depends: virtual, real, awk, absent | real")
                    + record("foreign", 1000, fields="Provides: virtual", arch="arm64")
                    + record("first", 2, fields="Provides: real,\n virtual:any (= 1), awk")
                    + record("later", 4, fields="Provides: virtual")
                    + record("mawk", 8) + record("real", 16) + record("real", 32))
        stream = StringIO(packages.rstrip().replace("\n", "\r\n"))
        self.assertEqual(sizes(stream, {"app", "foreign", "absent"}, set()),
                         {"app": ("1", 27, 4096)})

    def test_unknown_is_not_a_partial_total(self):
        packages = (record("missing", fields="Depends: absent")
                    + record("broken", fields="Depends: bad")
                    + record("bad", kib="n/a") + record("empty", size="")
                    + record("large", kib=2**54) + record("negative", size="-1")
                    + record("fine", 0, 0))
        ids = {"missing", "broken", "bad", "empty", "large", "negative", "fine"}
        self.assertEqual(sizes(StringIO(packages), ids, set()), {"fine": ("1", 0, 0)})

    def test_support_uses_installed_and_planned_packages_once(self):
        packages = (record("app", fields="Depends: libgl1")
                    + record("libgl1", 2) + record("libgl1-mesa-dri", 4)
                    + record("libglx-mesa0", 8, fields="Depends: libgl1-mesa-dri"))
        self.assertEqual(sizes(StringIO(packages), {"app"}, {"libqt5gui5"}), {})
        packages += record("adwaita-icon-theme", 16)
        self.assertEqual(sizes(StringIO(packages), {"app"}, {"libqt5gui5"}),
                         {"app": ("1", 31, 5120)})

    def test_store_companions_and_setup_packages(self):
        packages = (record("diffuse", fields="Depends: lib") + record("lib", 3)
                    + record("python3-distutils", 4, fields="Depends: lib")
                    + record("blender") + record("python3-numpy", 9))
        self.assertEqual(sizes(StringIO(packages), {"blender", "diffuse"}, set()),
                         {"blender": ("1", 10, 2048), "diffuse": ("1", 8, 3072)})


if __name__ == "__main__":
    unittest.main()
