#!/usr/bin/env python3
"""Stage Android 14 ART and libcore for a private AXE overlay. No system install."""
import argparse
import base64
import hashlib
import os
import json
import re
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile

SDK_SHA1 = "5f6a249f9bc3b1b4c459b13ce2eb646c9680bed1"
AOSP = ("https://android.googlesource.com/platform/prebuilts/runtime/+/"
        "android-14.0.0_r1/mainline/platform/impl/x86_64/")
# Android 14 platform implementations for the APEX libraries.
PLATFORM = {
    "libandroid_runtime_lazy": "7adb65ec5345a05704b9efa78049fed08957bb69f6647697471a0913df0499c0",
    "libartpalette-system": "aa3955d041d84242e65ca5b02f51367f93af3c438e17273c5f893f6b070ed23f",
    "libbinder": "c0a5437a7a125f6f2386a86436f9e2d98800f039dd1aecead13b934c8e6851fe",
    "libbinder_ndk": "5f101178406c9608161201cb3cf3095f0d8838718b315ca303ec3feb7a0adbe8",
    "libcutils": "63c54635eaa57c46ae8f39706283a54e334d26ba7c1273fe808c32dc249ad8df",
    "liblog": "cbadce2a174bdbe9745ba1a08b3025b9f348464314f66abb67a4236ddab79f76",
    "libutils": "fc7236a41703d2aab3a2bf98357ce62eb6c00712bee856c1ddbef6a5f9de77df",
    "libvndksupport": "074085a9433b17f8a9a27d8d10f26b4da19fee4b1160a01d1292ca7e79a95f85",
}


def dump(image, src, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["debugfs", "-R", f'dump {src} "{dest.name}"', str(image)],
                   cwd=dest.parent, check=True, capture_output=True)
    if not dest.is_file() or not dest.stat().st_size:
        raise RuntimeError(f"cannot extract {src}")


def unpack(archive, member, dest):
    with ZipFile(archive) as z, z.open(member) as src, dest.open("wb") as target:
        shutil.copyfileobj(src, target)


def verified_aegis(apk):
    # Pin this specific upstream release. Its optimized class and method
    # descriptors are version-dependent. Reject arbitrary input before copying.
    expected = "fa091c91912c0d56ec3553394fac4158f9a9d178e93bcbb35419601d788cb528"
    with apk.open("rb") as f:
        data = f.read(6881897 + 1)
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("expected the official Aegis v3.4.3 release APK")
    return data


def build_registry(work):
    """Compile the local Binder adapter without shipping a prebuilt DEX."""
    source = Path(__file__).with_name("LocalRegistry.java")
    classes = work / "registry"
    classes.mkdir()
    subprocess.run(["javac", "-source", "8", "-target", "8", "-g:none",
                    "-Xlint:-options", "-d", str(classes), str(source), str(source.with_name("SessionKeys.java"))], check=True)
    subprocess.run(["d8", "--min-api", "34", "--output", str(classes),
                    *map(str, sorted(classes.rglob("*.class")))], check=True)
    dex = (classes / "classes.dex").read_bytes()
    with (work / "registry.dex.h").open("w") as f:
        f.write("static unsigned char registry_classes_dex[] = {\n")
        for i in range(0, len(dex), 16):
            f.write("".join(f"{b}," for b in dex[i:i+16]) + "\n")
        f.write("};\n")


def stage_fonts(image, work, out):
    # Limit the software display profile to four Latin font families.
    config = work / "fonts.xml"
    dump(image, "/system/etc/fonts.xml", config)
    if hashlib.sha256(config.read_bytes()).hexdigest() != (
            "1f1da3e5a27e34e2b8fdf622526152b9cca7c081877268a7f0bc5a64760da98a"):
        raise RuntimeError("invalid SDK font configuration")
    tree = ET.parse(config)
    families = {"sans-serif", "sans-serif-condensed", "serif", "monospace"}
    for node in list(tree.getroot()):
        if node.tag == "family" and node.get("name") in families:
            continue
        if node.tag == "alias" and node.get("to") in families:
            continue
        tree.getroot().remove(node)
    fonts = {
        "DroidSansMono.ttf": "db19a1fdaba41cc4a2fec0330e5c15e71c6dd68a3ef074f4f28268828b45c862",
        "NotoSerif-Bold.ttf": "d245c6187216b7e2f943431525beb29a22c2141dd1c9e4a9de14f3899e6ab699",
        "NotoSerif-BoldItalic.ttf": "e9421c1ca461ff0e5c9c3149e05a9880f92378def342dd09a567ee104330eef5",
        "NotoSerif-Italic.ttf": "bb2ad30a8b95b367ed9576cea42bc085b7e69a6f81e6fe53ac3db6f10c7ff5f3",
        "NotoSerif-Regular.ttf": "1e65d9bbb6864fd4a32b96a8f0de3739b667c9eac793ec2d6d00bab7adb5a965",
        "Roboto-Regular.ttf": "9ca9debb09459bf4e3e7f826f5cd0f35f253902b85684921fce2ba3f28dd0f50",
    }
    if {node.text.strip() for node in tree.iter("font")} != set(fonts):
        raise RuntimeError("unexpected SDK font inventory")
    for name, digest in fonts.items():
        dest = out / "system/fonts" / name
        dump(image, "/system/fonts/" + name, dest)
        if hashlib.sha256(dest.read_bytes()).hexdigest() != digest:
            raise RuntimeError(f"invalid SDK font {name}")
    (out / "system/etc").mkdir(exist_ok=True)
    tree.write(out / "system/etc/fonts.xml")


def stage_graphics(image, lib):
    # HWUI depends on platform-only Binder symbols. Use the SDK versions
    # of both Binder libraries alongside its HWUI dependency set.
    manifest = Path(__file__).with_name("hwui.sha256")
    for line in manifest.read_text().splitlines():
        digest, name = line.split()
        if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._+@-]*[.]so", name):
            raise ValueError(f"invalid HWUI library name {name}")
        dest = lib / name
        dump(image, "/system/lib64/" + name, dest)
        with dest.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                raise RuntimeError(f"invalid SDK graphics library {name}")


# Label, exact upstream APK SHA-256, application ID, Application and launcher.
# Class names refer to the unmodified DEX in each pinned release.
APPS = (
    ("Unciv", "fa1b429b5ac3c9698e32c3ab284670aab6ad5ded01e52d047a7fe05ebe1ba71f",
     "com.unciv.app", "android.app.Application", "com.unciv.app.AndroidLauncher"),
    ("TwoFas", "a2fcf26b4995e3add78b5508d3d434ebffff1e839ad0edee27a4d269f0ca1739",
     "com.twofasapp", "com.twofasapp.App", "com.twofasapp.ui.main.StartActivity"),
    ("FossifyCalculator", "7c5443c22d6d62c67dfe80df33ea9161ff0fa440f92590bcb45d7008b57613ed",
     "org.fossify.math", "org.fossify.commons.FossifyApp", "org.fossify.math.activities.SplashActivity"),
    ("K9Mail", "34560ccb60798c071df1624eafddd0432f4178e2651d73496530f5863a30943b",
     "com.fsck.k9", "app.k9mail.K9App", "net.thunderbird.app.common.MainActivity"),
    ("NewPipe", "0ab2b9b5103bd3173cb4540f9a2fe660d93a44ac17254e7d13b26d1d8f012192",
     "org.schabi.newpipe", "org.schabi.newpipe.App", "org.schabi.newpipe.MainActivity"),
)


def profiles(directory, work, out):
    declarations = []
    for label, digest, package, app, launcher in APPS:
        if directory is None or not (directory / (label + ".apk")).exists():
            continue
        path = f"/system/app/{label}/{label}.apk"
        source = directory / (label + ".apk")
        with source.open("rb") as f:
            data = f.read(64 * 1024 * 1024 + 1)
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"unrecognized {label} APK")
        target = out / path.lstrip("/")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        declarations.append(f'{{"{package}", "{path}", {{"{app}", "{launcher}"}}}},\n')
    if directory is not None and not declarations:
        raise ValueError("no recognized APKs in the profile directory")
    (work / "profiles.h").write_text("".join(declarations))


def software_renderer(work):
    # This static library is linked into the Android runtime. The Rust
    # allocator and diagnostics use Bionic. No anyOS worker threads or JIT.
    manifest = Path(__file__).resolve().parents[2] / "libs/libgl/Cargo.toml"
    target = "x86_64-unknown-linux-gnu"
    env = os.environ.copy()
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    env["RUSTFLAGS"] = ("-C panic=abort -C relocation-model=pic "
                        "-C target-feature=+sse4.1,+sse4.2,+ssse3 -C codegen-units=1")
    out = work / "renderer"
    subprocess.run(["cargo", "build", "--release", "--offline", "--locked",
                    "--manifest-path", str(manifest), "--features", "axe",
                    "--target", target, "--target-dir", str(out)], cwd=work, env=env, check=True)
    return [str(Path(__file__).resolve().with_name("egl.c")),
            "-Wl,--export-dynamic-symbol=egl*,--export-dynamic-symbol=gl[A-Z]*,--gc-sections",
            str(out / target / "release/liblibgl.a"), "-lm"]


def stage(image, work, out, aegis=None, apps=None, *, release=False, jni_header=None):
    framework = release or aegis is not None
    def notice(apex, name):
        if release:
            dest = out / "licenses" / (name.rsplit(".", 1)[0] + ".html.gz")
            unpack(apex, "assets/NOTICE.html.gz", dest)
    notice(out / "runtime.apex", "runtime")
    with (out / "runtime.apex").open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != (
                "f5c29f27b3d0cd0fe297e6f46dcbfba89485549086599348d90ca075f2eab3fa"):
            raise RuntimeError("expected the Android 14 Bionic test runtime")
    lib = out / "system/lib64"
    if release:
        unpack(out / "runtime.apex", "apex_payload.img", work / "runtime.img")
        dump(work / "runtime.img", "/bin/linker64", out / "system/bin/linker64")
        for name in ("libc", "libdl", "libm"):
            dump(work / "runtime.img", "/lib64/bionic/" + name + ".so", lib / (name + ".so"))
    for name in ("heapprofd_client_api libprocinfo libz libpackagelistparser libpcre2 "
                 "libprocessgroup libcgrouprc libselinux libtombstoned_client").split():
        dump(image, f"/system/lib64/{name}.so", lib / f"{name}.so")
    payload = work / "payload.img"
    for apex, libs in {
        "art.capex": ("libsigchain libprofile libopenjdkjvm libopenjdk libnativeloader "
                      "libnativehelper libnativebridge liblz4 libjavacore libexpat "
                      "libdexfile libcrypto libartpalette libartbase libart libandroidio "
                      "libunwindstack liblzma libbase libc++"),
        "i18n.apex": "libandroidicu libicu libicui18n libicuuc libicu_jni",
        "tzdata.apex": "",
        "os.statsd.apex": "libstatssocket",
    }.items():
        dump(image, "/system/apex/com.android." + apex, work / apex)
        source = work / apex
        if apex.endswith(".capex"):
            unpack(source, "original_apex", work / "art.apex")
            source = work / "art.apex"
        notice(source, apex)
        unpack(source, "apex_payload.img", payload)
        for name in libs.split():
            dump(payload, f"/lib64/{name}.so", lib / f"{name}.so")
        if apex == "i18n.apex":
            dump(payload, "/javalib/core-icu4j.jar", out / "system/framework/core-icu4j.jar")
            dump(payload, "/etc/icu/icudt72l.dat", out / "system/etc/icu/icudt72l.dat")
        if apex == "tzdata.apex":
            for name in ("icu/icu_tzdata.dat", "tz/tzdata", "tz/tz_version"):
                dump(payload, "/etc/" + name, out / "system/etc" / name)
        if apex == "art.capex":
            for name in ("dexdump", "dalvikvm64"):
                dump(payload, "/bin/" + name, out / "system/bin" / name)
            for name in ("core-oj", "core-libart", "okhttp", "bouncycastle", "apache-xml"):
                dump(payload, f"/javalib/{name}.jar", out / f"system/framework/{name}.jar")
    unpack(out / "runtime.apex", "apex_payload.img", payload)
    dump(payload, "/lib64/bionic/libdl_android.so", lib / "libdl_android.so")
    for name, digest in PLATFORM.items():
        if release:
            dump(image, "/system/lib64/" + name + ".so", lib / (name + ".so"))
            continue
        if aegis is not None and name in ("libbinder", "libbinder_ndk", "libcutils"):
            continue
        data = base64.b64decode(subprocess.check_output(
            ["curl", "-fsSL", AOSP + name + ".so?format=TEXT"]))
        if hashlib.sha256(data).hexdigest() != digest:
            raise RuntimeError(f"invalid Android platform library {name}")
        (lib / f"{name}.so").write_bytes(data)
    jni = jni_header if jni_header is not None else base64.b64decode(subprocess.check_output([
        "curl", "-fsSL", "https://android.googlesource.com/platform/libnativehelper/"
        "+/android-14.0.0_r1/include_jni/jni.h?format=TEXT"]))
    if hashlib.sha256(jni).hexdigest() != "c88ce2cb6ce10378cd4c706a3a2ad017794aedb9314ddcc341e39b470cdb601a":
        raise RuntimeError("invalid JNI header")
    (work / "jni.h").write_bytes(jni)
    compiler = [
        "clang", "--target=x86_64-linux-android34", "-D_GNU_SOURCE",
        "-isystem", "/usr/include/x86_64-linux-gnu", "-I", str(work),
        "-fPIE", "-pie", "-nostdlib", "-ffreestanding", "-fno-stack-protector",
        "-fuse-ld=lld", "-O2", "-Wl,-e,_start,--dynamic-linker=/system/bin/linker64",
        "-L", str(lib), str(Path(__file__).with_name("art-probe.c")),
        "-lc", "-llog", "-lnativehelper"
    ]
    subprocess.run(compiler + ["-o", str(out / "system/bin/art-probe")], check=True)
    if framework:
        data = verified_aegis(aegis) if aegis is not None else None
        profiles(apps, work, out)
        stage_graphics(image, lib)
        # Expose an explicit unsupported playback error on the Android profile
        # without requiring the system media service or waiting on AudioFlinger.
        subprocess.run(["clang", "--target=x86_64-linux-android34", "-fPIC", "-shared",
                        "-nostdlib", "-ffreestanding", "-fno-stack-protector", "-fuse-ld=lld",
                        "-O2", "-I", str(work), "-Wl,-soname,libmedia_jni.so",
                        str(Path(__file__).with_name("media.c")), "-o", str(lib / "libmedia_jni.so")],
                       check=True)
        stage_fonts(image, work, out)
        build_registry(work)
        # The resource adapter uses this exact x86_64 C++ ABI.
        resources = {
            "lib64/libandroidfw.so": "11f33c7eb6e7e95e7d745ecd57c021f673be4c0a25a3c613036b290ed5aaad83",
            "lib64/libincfs.so": "9ab796274c294c30d51c82f37cd7db83481ea49af3152562e3c0fe4819bc4de5",
            "framework/framework-res.apk": "ef4b4f6b4f2ad94c340576c36a0be775ca57df5156ebfd2a09228bd7f4569aa3",
        }
        for path, digest in resources.items():
            dest = out / "system" / path
            dump(image, "/system/" + path, dest)
            with dest.open("rb") as f:
                if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                    raise RuntimeError(f"invalid Android framework resource {path}")
        # Android client libraries referenced by SystemServiceRegistry.
        # No service processes or Play services are staged.
        boot = []
        for apex, libs in {
            "adservices.capex": "framework-adservices.jar framework-sdksandbox.jar",
            "appsearch.capex": "framework-appsearch.jar",
            "btservices.apex": "framework-bluetooth.jar",
            "configinfrastructure.capex": "framework-configinfrastructure.jar",
            "devicelock.apex": "framework-devicelock.jar",
            "healthfitness.apex": "framework-healthfitness.jar",
            "media.capex": "updatable-media.jar",
            "ondevicepersonalization.capex": "framework-ondevicepersonalization.jar",
            "permission.capex": "framework-permission-s.jar framework-permission.jar",
            "scheduling.capex": "framework-scheduling.jar",
            "sdkext.apex": "framework-sdkextensions.jar",
            "tethering.capex": "framework-connectivity-t.jar framework-connectivity.jar framework-tethering.jar",
            "uwb.capex": "framework-uwb.jar",
            "virt.apex": "framework-virtualization.jar",
            "wifi.capex": "framework-wifi.jar",
            "ipsec.capex": "android.net.ipsec.ike.jar",
            "os.statsd.apex": "framework-statsd.jar",
        }.items():
            source = work / "module"
            dump(image, "/system/apex/com.android." + apex, source)
            if apex.endswith(".capex"):
                unpack(source, "original_apex", work / "module.apex")
                source = work / "module.apex"
            notice(source, apex)
            unpack(source, "apex_payload.img", payload)
            if apex == "tethering.capex":
                jni = "libframework-connectivity-tiramisu-jni.so"
                dump(payload, "/lib64/" + jni, lib / jni)
            for jar in libs.split():
                dump(payload, "/javalib/" + jar, out / "system/framework" / jar)
                boot.append(jar)
        (work / "boot.h").write_text("".join(
            f'":/system/framework/{jar}"\n' for jar in sorted(boot)))
        # Expose only SDK release and ABI metadata to android.os.Build.
        dump(image, "/system/build.prop", work / "build.prop")
        props = {}
        for line in (work / "build.prop").read_text().splitlines():
            key, sep, value = line.partition("=")
            if sep and (key.startswith("ro.build.version.") or
                        key in ("ro.product.cpu.abi", "ro.build.id")):
                props[key] = value
        for key in ("ro.product.cpu.abilist", "ro.product.cpu.abilist64"):
            props[key] = props["ro.product.cpu.abi"]
        props["debug.choreographer.vsync"] = "false"
        (work / "props.h").write_text("".join(
            f"{{{json.dumps(k)}, {json.dumps(v)}}},\n" for k, v in props.items()
        ))
        dump(image, "/system/framework/framework.jar", out / "system/framework/framework.jar")
        dump(image, "/system/apex/com.android.conscrypt.capex", work / "conscrypt.capex")
        unpack(work / "conscrypt.capex", "original_apex", work / "conscrypt.apex")
        notice(work / "conscrypt.apex", "conscrypt")
        unpack(work / "conscrypt.apex", "apex_payload.img", payload)
        for name in ("libssl.so", "libjavacrypto.so"):
            dump(payload, "/lib64/" + name, lib / name)
        dump(payload, "/javalib/conscrypt.jar", out / "system/framework/conscrypt.jar")
        if data is not None:
            app = out / "system/app/Aegis"
            app.mkdir(parents=True, exist_ok=True)
            (app / "Aegis.apk").write_bytes(data)
        if release:
            compiler.append("-DAXE_RELEASE")
        subprocess.run(compiler + ["-DAXE_AEGIS", "-lbinder_ndk", "-lbinder", "-landroidfw", "-lutils",
                                   "-lcutils", "-lhwui", "-landroid_runtime", "-lcrypto", *software_renderer(work), "-o", str(out / "system/bin/aegis-probe")],
                       check=True)
        # Install the fixed runtime independently of the CLI diagnostic.
        if release:
            (out / "system/bin/aegis-probe").rename(out / "system/bin/axe-runtime")
        else:
            shutil.copyfile(out / "system/bin/aegis-probe", out / "system/bin/axe-runtime")
        (out / "system/bin/axe-profiles").write_text("org.anyos.axe.fdroid.aegis\norg.anyos.axe.upstream.twofas\norg.anyos.axe.fdroid.unciv\norg.anyos.axe.fdroid.feudal\norg.anyos.axe.fdroid.shattered\n")
    (out / "linkerconfig").mkdir(exist_ok=True)
    (out / "linkerconfig/ld.config.txt").write_text(
        "dir.system = /system/bin\n[system]\nnamespace.default.isolated = false\n"
        "namespace.default.visible = true\nnamespace.default.search.paths = /system/${LIB}\n")
    (out / "system/etc").mkdir(exist_ok=True)
    (out / "system/etc/public.libraries.txt").write_text(
        "libc.so\nlibm.so\nlibdl.so\nliblog.so\nlibframework-connectivity-tiramisu-jni.so\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sdk", type=Path, help="local x86_64-34_r04.zip from the Android SDK")
    parser.add_argument("out", type=Path, help="existing Bionic test directory")
    parser.add_argument("--aegis", type=Path, help="also stage the official v3.4.3 APK for testing")
    parser.add_argument("--apps", type=Path, help="directory of optional pinned compatibility APKs")
    args = parser.parse_args()
    if args.apps and not args.aegis:
        parser.error("--apps requires the Android framework profile (--aegis)")
    with args.sdk.open("rb") as f:
        if hashlib.file_digest(f, "sha1").hexdigest() != SDK_SHA1:
            parser.error("expected the Android SDK x86_64-34_r04.zip archive")
    with tempfile.TemporaryDirectory(dir=args.out) as tmp:
        work = Path(tmp).resolve()
        image = work / "system.ext4"
        with ZipFile(args.sdk) as z, z.open("x86_64/system.img") as src, image.open("wb") as dest:
            src.seek(3 * 1024 * 1024)  # Offset of the ext4 partition in this SDK revision.
            shutil.copyfileobj(src, dest)
        stage(image, work, args.out.resolve(), args.aegis, args.apps)


if __name__ == "__main__":
    main()
