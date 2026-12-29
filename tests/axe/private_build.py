#!/usr/bin/env python3
"""Check the staged Android files without building AOSP or using real keys."""
from pathlib import Path
import sys
import tempfile
from unittest.mock import patch
from xml.etree import ElementTree
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import android_private
import check_private

WORDS = {"home folder": "/home/jdoe", "account": "jdoe", "computer": "oak7"}


def expect_rejection(root, words=None):
    try:
        android_private.check(root, words)
    except (ValueError, RuntimeError, SystemExit):
        return
    raise AssertionError("Android passed the final inspection with private data")


def stage(work, account, host):
    source = work / account / "src"
    out = work / account / "out"
    output = out / "target/product/axe"
    root = work / account / "part"
    tree = root / "tree"
    system = tree / "system"
    for folder in (system, source, output):
        folder.mkdir(parents=True)

    props = system / "build.prop"
    props.write_text(f"# from {output}/buildinfo.prop\nro.build.user={account}\n"
                     f"ro.build.host={host}\nro.build.type=user\n")
    contexts = system / "plat_property_contexts"
    contexts.write_text(f'#line 1 "{out}/soong/.intermediates/newline"\nro.example u:object_r:default_prop:s0\n')
    xml = system / "compatibility_matrix.5.xml"
    xml.write_text(f'<!--\n    Input:\n        {out}/soong/matrix.xml\n-->\n<matrix level="5"/>\n')
    for name, prefix in (("libart.so", b"\x7fELF\0"), ("data.bin", b"\xff\0")):
        data = prefix + f"{source}/a.cpp\0{out}/soong/b.cpp\0".encode() + b"\xff"
        (system / name).write_bytes(data)
    # The staging copy may share an inode with an input of the next build.
    library = system / "libart.so"
    original_library = output / library.name
    original_library.hardlink_to(library)
    original_bytes = original_library.read_bytes()
    app = system / "sample.apk"
    with ZipFile(app, "w", ZIP_DEFLATED) as archive:
        archive.writestr("classes.dex", b"ordinary content")
    original = app.read_bytes()
    android_private.clean(tree, source, output)
    assert original_library.read_bytes() == original_bytes
    assert not library.samefile(original_library)
    assert app.read_bytes() == original
    assert props.read_text().splitlines() == ["ro.build.user=anyos", "ro.build.host=build", "ro.build.type=user"]
    assert contexts.read_text().splitlines() == ["ro.example u:object_r:default_prop:s0"]
    assert ElementTree.parse(xml).getroot().get("level") == "5"
    result = {}
    for file in system.iterdir():
        if file == app:
            continue
        data = result[file.name] = file.read_bytes()
        assert str(work).encode() not in data and account.encode() not in data
        if file.name in ("libart.so", "data.bin"):
            start, first, second, end = data.split(b"\0")
            assert start == (b"\x7fELF" if file.suffix == ".so" else b"\xff") and end == b"\xff"
            assert len(first) == len(f"{source}/a.cpp".encode()) and first.endswith(b"/a.cpp")
            assert len(second) == len(f"{out}/soong/b.cpp".encode()) and second.endswith(b"/soong/b.cpp")
    android_private.check(root)
    return result


def archives(work):
    tree = work / "tree"
    source = work / "src"
    output = work / "out/target/product/axe"
    for folder in (tree, source, output):
        folder.mkdir(parents=True)
    for suffix, method in (("apk", ZIP_STORED), ("jar", ZIP_DEFLATED), ("apex", ZIP_DEFLATED)):
        package = tree / f"sample.{suffix}"
        with ZipFile(package, "w", method) as archive:
            archive.writestr("payload", f"{source}/file.cpp\0/home/jdoe/src/file.cpp")
        original = package.read_bytes()
        if method == ZIP_DEFLATED:
            assert b"jdoe" not in original
        android_private.clean(tree, source, output)
        expect_rejection(tree)
        assert package.read_bytes() == original
        package.unlink()
    # Only the compiler, not the packer, knew this name.
    (tree / "build.prop").write_text("ro.build.user=anotherbuilder\nro.build.host=firstmachine\n")
    (tree / "vendor").mkdir()
    (tree / "vendor/build.prop").write_text("ro.build.user=secondbuilder\nro.build.host=secondmachine\n")
    with ZipFile(package, "w", ZIP_DEFLATED) as archive:
        archive.writestr("payload", "built by anotherbuilder")
    identifiers = android_private.clean(tree, source, output)
    assert {"anotherbuilder", "secondbuilder", "firstmachine", "secondmachine"} <= set(identifiers.values())
    expect_rejection(tree, identifiers)
    package.unlink()
    # Other stages can add files after cleaning, including license texts.
    (work / "licenses").mkdir()
    (work / "licenses/android.txt").write_text("built on oak7")
    expect_rejection(work)


def directory_names(work):
    part = work / "jdoe/part"
    (part / "data").write_text("ordinary content")
    android_private.check(part)
    private = part / "vendor/Oak7"
    private.mkdir(parents=True)
    expect_rejection(part)
    (private / "data").write_text("ordinary content")
    expect_rejection(part)


with tempfile.TemporaryDirectory() as folder, patch.object(check_private, "private_words", return_value=WORDS):
    root = Path(folder)
    # The packer and compiler can run under different accounts. Equal-length
    # source paths should produce identical bytes without moving ELF strings.
    assert stage(root, "jdoe", "oak7") == stage(root, "jroe", "elm8")
    directory_names(root)
    archives(root)
print("Android build privacy: PASS")
