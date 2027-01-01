"""English App Store details from the F-Droid repository's index-v2.json.

The caller supplies the index and the IDs from the F-Droid part of android.tsv.
These rows describe apps. AXE verifies the signed catalog and APK at install time.
"""
import re
from urllib.parse import quote, urlsplit


def _text(value):
    return " ".join(value.split()) if isinstance(value, str) else ""


def _website(value):
    url = _text(value)
    if " " in url or "\\" in url:
        return ""
    try:
        parts = urlsplit(url)
        if parts.scheme == "https" and parts.hostname and parts.username is None:
            return url
    except ValueError:
        pass
    return ""


def _screenshots(package_id, metadata):
    images = metadata.get("screenshots") or {}
    seen = set()
    for kind in ("phone", "sevenInch", "tenInch"):
        locales = images.get(kind) or {}
        for item in locales.get("en-US") or locales.get("en") or []:
            path = item.get("name") if isinstance(item, dict) else None
            if not isinstance(path, str) or not path.startswith(f"/{package_id}/"):
                continue
            if any(not part or part.startswith(".") or "\\" in part for part in path[1:].split("/")):
                continue
            if path not in seen and path.lower().endswith((".png", ".jpg", ".jpeg", ".webp")):
                seen.add(path)
                yield "https://f-droid.org/repo" + quote(path, safe="/=-._")


def _version(package):
    """Follow bin/axe/src/repo.rs, including its preference for native builds."""
    preferred = package["metadata"].get("preferredSigner")
    if not isinstance(preferred, str) or not re.fullmatch(r"[a-fA-F0-9]{64}", preferred):
        return None
    best = {}
    for digest, build in (package.get("versions") or {}).items():
        file = build.get("file") or {}
        manifest = build.get("manifest") or {}
        size = file.get("size")
        code = manifest.get("versionCode")
        sdk = (manifest.get("usesSdk") or {}).get("minSdkVersion", 1)
        abis = manifest.get("nativecode") or []
        translated = bool(abis) and "x86_64" not in abis
        if (type(size) is not int or not 0 < size <= 512 * 1024 * 1024
                or type(code) is not int or code < 0
                or type(sdk) is not int or sdk > 34
                or not re.fullmatch(r"[a-fA-F0-9]{64}", digest) or file.get("sha256") != digest
                or not re.fullmatch(r"/[a-zA-Z0-9_.-]{1,245}\.apk", _text(file.get("name")))
                or (manifest.get("signer") or {}).get("sha256") != [preferred]
                or (translated and "arm64-v8a" not in abis)):
            continue
        if translated not in best or code > best[translated][0]:
            best[translated] = code, _text(manifest.get("versionName"))[:32], size, manifest
    native, arm = best.get(False), best.get(True)
    if arm and native and arm[0] > native[0] and arm[1] != native[1]:
        return arm
    return native or arm


def _permissions(manifest):
    names = set()
    for field in ("usesPermission", "usesPermissionSdk23"):
        for item in manifest.get(field) or []:
            name = _text(item.get("name") if isinstance(item, dict) else item)
            if name:
                names.add(name)
    return ", ".join(sorted(names))


def rows(index, ids):
    """Yield the twelve detail fields, leaving unknown sizes and prose blank."""
    packages = index["packages"]
    for package_id in sorted(ids & packages.keys()):
        package = packages[package_id]
        meta = package["metadata"]
        build = _version(package)
        yield (
            package_id, _text(meta.get("authorName")), _website(meta.get("webSite")),
            build[1] if build else "", str(build[2]) if build else "", "",
            _text(meta.get("license")), "", " ".join(_screenshots(package_id, meta)),
            _permissions(build[3]) if build else "", "en", "",
        )
