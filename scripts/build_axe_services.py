"""The free services that Android apps expect from Google: microG, for the AXE tree.

They come from the packages that the project publishes, with fixed checksums.
Parts that are of no use here or have no clear license stay out.
"""
import hashlib
import inspect
import shutil
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo

import axe_map_style
from build_axe import acquire

VERSION = "0.3.19.252432"
SOURCE = f"https://raw.githubusercontent.com/microg/GmsCore/v{VERSION}/"
SERVICES = (f"microg-{VERSION}.apk", "https://microg.org/fdroid/repo/com.google.android.gms-252432038.apk",
            "9538d04e2a9dec0d4bc6bf1fdc6f10fa1d538633b5c2bef828f4225ab3fe2390")
# Apps look whether this package is there. It sells nothing and vouches for nothing.
COMPANION = ("microg-companion-0.3.19.52225.apk", "https://microg.org/fdroid/repo/com.android.vending-85222538.apk",
             "8d4cd000ea32321e6a26f5aa81781d38f9a245420a46061122564b7d284fc82e")
LICENSES = (
    ("microg-Apache-2.0.txt", SOURCE + "LICENSES/Apache-2.0.txt", "44b0a56e80b41a1b0a6bd1292515e806539fd97b30be54c2719e6c763190ab57"),
    ("microg-CC-BY-4.0.txt", SOURCE + "LICENSES/CC-BY-4.0.txt", "b89aeb7c2a164a0576786dd2a8b57f2fb628b23981f0a06bd77e2f99a9befa0f"),
    ("microg-CC0-1.0.txt", SOURCE + "LICENSES/CC0-1.0.txt", "a2010f343487d3f7618affe54f789f5487602331c0a8d03f49e9a7c547cf0499"),
    ("microg-maplibre.txt", "https://raw.githubusercontent.com/maplibre/maplibre-native/android-v11.8.0/LICENSE.md",
     "554cff8b6f6d2e77629e8c6eab769844ab86adc610ca2d60401ba2e0dce3c229"),
)
SOURCES = (SERVICES, COMPANION, *LICENSES)
# Maps are drawn inside of the app that shows them, with this library for the
# processor of the app. No other library is needed.
LEFT_OUT = ("lib/", "META-INF/")
MAPS = ("lib/x86_64/libmapbox-gl.so", "lib/arm64-v8a/libmapbox-gl.so")
# microG's own styles load everything from companies, with keys of the microG
# project. One of them has no license of its own.
STYLES = tuple(f"assets/style-{name}.json" for name in (
    "microg-normal-mapbox", "microg-satellite-mapbox", "mapbox-outdoors-v12",
    "microg-normal-stadia", "microg-satellite-stadia", "stadia-outdoors"))


def name():
    return "services-" + hashlib.sha256((repr(SOURCES) + repr(LEFT_OUT + MAPS + STYLES) + axe_map_style.text().decode() + inspect.getsource(pack) + inspect.getsource(build)).encode()).hexdigest()[:24]


def pack(source, target):
    """Repeat a package without those parts. Code and tables are stored so that they can be mapped."""
    with ZipFile(source) as old, ZipFile(target, "w") as new:
        for item in sorted(old.infolist(), key=lambda i: i.filename):
            if item.is_dir() or item.filename.startswith(LEFT_OUT) and item.filename not in MAPS:
                continue
            plain = item.compress_type == ZIP_STORED or item.filename.endswith((".dex", ".arsc")) or item.filename == MAPS[0]
            entry = ZipInfo(item.filename, (2026, 1, 1, 0, 0, 0))
            entry.compress_type = ZIP_STORED if plain else ZIP_DEFLATED
            entry.external_attr = 0o644 << 16
            if plain:
                at = new.start_dir + 30 + len(item.filename.encode())
                # The linker maps a library right from the package, in whole pages.
                entry.extra = b"\0" * (-at % (4096 if item.filename == MAPS[0] else 4))
            new.writestr(entry, axe_map_style.text() if item.filename in STYLES else old.read(item))


def build(cache, out):
    folder = out / "tree/product/app/gms"
    folder.mkdir(parents=True)
    pack(acquire(cache, SERVICES), folder / "gms.apk")
    pack(acquire(cache, COMPANION), folder / "shop.apk")
    for file in folder.iterdir():
        file.chmod(0o644)
    (out / "licenses").mkdir()
    for text in LICENSES:
        shutil.copyfile(acquire(cache, text), out / "licenses" / text[0])
