"""Stage a signed x64 desktop MSIX as input to common_base.overlay.

Supply trusted CA bundles and the expected PEM code signing certificate.
Requires osslsigncode with APPX support and Python cryptography. This stages
files only. It never registers a package or grants process capabilities.
"""
import argparse
import base64
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from urllib.parse import unquote
from xml.etree import ElementTree as ET
from zipfile import ZipFile

MAP = "{http://schemas.microsoft.com/appx/2010/blockmap}"
MANIFEST = "{http://schemas.microsoft.com/appx/manifest/foundation/windows10}"
FOOTPRINT = {"AppxBlockMap.xml", "AppxSignature.p7x", "[Content_Types].xml",
             "AppxMetadata/CodeIntegrity.cat"}


def member(name):
    for part in name.split("/"):
        if (not part or part.endswith((".", " ")) or
                re.search(r'[\x00-\x1f<>:"\\|?*]', part) or
                re.fullmatch(r"(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\..*)?", part, re.I)):
            raise ValueError(f"invalid package path {name!r}")
    return name


def unpack(package, directory):
    """Expand only block-mapped payload files into a new private directory."""
    entries = {}
    seen = set()
    for entry in package.infolist():
        name = member(unquote(entry.orig_filename, errors="strict"))
        if name.casefold() in seen:
            raise ValueError("ambiguous package member")
        seen.add(name.casefold())
        entries[name] = entry
    root = ET.fromstring(package.read("AppxBlockMap.xml"))
    if (root.tag != MAP + "BlockMap" or
            root.get("HashMethod") != "http://www.w3.org/2001/04/xmlenc#sha256"):
        raise ValueError("unsupported block map")
    for item in root:
        name = member(item.attrib["Name"].replace("\\", "/"))
        if item.tag != MAP + "File" or name in FOOTPRINT or name not in entries:
            raise ValueError("invalid or duplicate block map entry")
        entry = entries.pop(name)
        if entry.file_size != int(item.attrib["Size"]):
            raise ValueError("inconsistent file size")
        path = directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with package.open(entry) as source, path.open("xb") as target:
            for block in item.findall(MAP + "Block"):
                payload = source.read(65536)
                digest = base64.b64decode(block.attrib["Hash"], validate=True)
                if not payload or hashlib.sha256(payload).digest() != digest:
                    raise ValueError(f"invalid block in {name}")
                target.write(payload)
            if source.read(1) or target.tell() != entry.file_size:
                raise ValueError("incomplete block map")
    if entries.keys() - FOOTPRINT:
        raise ValueError("unmapped package payload")
    return len(root)


def application(directory, app_id, subject):
    root = ET.parse(directory / "AppxManifest.xml").getroot()
    identity, = root.findall(MANIFEST + "Identity")
    if root.tag != MANIFEST + "Package" or identity.get("ProcessorArchitecture") != "x64":
        raise ValueError("expected an x64 package")
    # Restrict publisher names to simple, unescaped RDNs.
    publisher = identity.attrib["Publisher"]
    if not re.fullmatch(r"[A-Z]+=[\w .-]+(?:, [A-Z]+=[\w .-]+)*", publisher):
        raise ValueError("unsupported publisher name")
    if publisher.replace(", ", ",").replace(",S=", ",ST=") != subject:
        raise ValueError("publisher does not match the signing certificate")
    apps = root.findall(MANIFEST + "Applications/" + MANIFEST + "Application")
    app, = [a for a in apps if a.get("Id") == app_id]
    if app.get("EntryPoint") != "Windows.FullTrustApplication":
        raise ValueError("expected a full trust desktop application")
    exe = member(app.attrib["Executable"].replace("\\", "/"))
    if not (directory / exe).is_file():
        raise ValueError("missing application executable")
    return exe


def receipt(directory, app_id, exe):
    """Build input for offline AppModel metadata, never a capability token."""
    manifest = directory / "AppxManifest.xml"
    identity = ET.parse(manifest).getroot().find(MANIFEST + "Identity")
    name, publisher = identity.attrib["Name"], identity.attrib["Publisher"]
    version = identity.attrib["Version"]
    if (not re.fullmatch(r"[a-zA-Z0-9.-]{3,50}", name) or
            not re.fullmatch(r"[a-zA-Z0-9.-]{1,64}", app_id) or
            not re.fullmatch(r"[0-9]{1,5}(?:\.[0-9]{1,5}){3}", version) or
            any(int(x) > 65535 for x in version.split(".")) or
            identity.get("ResourceId") or len(publisher) > 8192):
        raise ValueError("unsupported application identity")
    alphabet = "0123456789abcdefghjkmnpqrstvwxyz"
    digest = hashlib.sha256(publisher.encode("utf-16le")).digest()
    encoded = base64.b32encode(digest[:8]).decode().rstrip("=")
    publisher_id = encoded.translate(str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", alphabet))
    family = name + "_" + publisher_id
    full = f"{name}_{version}_x64__{publisher_id}"
    root = "C:\\Program Files\\WindowsApps\\" + full
    lines = [root + "\\" + exe.replace("/", "\\"), root + "\\AppxManifest.xml",
             name, publisher, publisher_id, family, full, family + "!" + app_id, version]
    for path in (directory / exe, manifest):
        with path.open("rb") as source:
            lines.append(hashlib.file_digest(source, "sha256").hexdigest())
    return "\n".join(lines) + "\n"


def stage(args):
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes

    signer = x509.load_pem_x509_certificate(args.signer.read_bytes())
    if args.output.exists() or args.output.is_symlink():
        raise FileExistsError(args.output)
    with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        # Keep verification and extraction on the same private snapshot.
        archive = Path(tmp) / "input.msix"
        shutil.copyfile(args.package, archive)
        subprocess.run(["osslsigncode", "verify", "-CAfile", args.ca,
                        "-TSA-CAfile", args.tsa_ca, "-require-leaf-hash",
                        "SHA256:" + signer.fingerprint(hashes.SHA256()).hex(),
                        "-in", archive], check=True)
        payload = Path(tmp) / "payload"
        payload.mkdir(mode=0o700)
        with ZipFile(archive) as package:
            count = unpack(package, payload)
        exe = application(payload, args.app, signer.subject.rfc4514_string())
        if args.receipt:
            with args.receipt.open("x", encoding="utf-8") as out:
                out.write(receipt(payload, args.app, exe))
        payload.rename(args.output)
    print(f"Staged {count} files, entry point {exe}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--app", required=True)
    parser.add_argument("--receipt", type=Path,
                        help="write a private WXE_MSIX_CATALOG build input")
    for option in ("--ca", "--tsa-ca", "--signer"):
        parser.add_argument(option, required=True, type=Path)
    stage(parser.parse_args())
