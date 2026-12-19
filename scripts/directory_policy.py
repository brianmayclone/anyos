"""Apply supported interactive logon rights from an effective security template."""
import argparse
import configparser
import hashlib
from pathlib import Path
import re
import struct
import sys


def sid_bytes(item):
    well_known = {"*S-1-1-0": (1, 0), "*S-1-5-4": (5, 4), "*S-1-5-11": (5, 11)}
    if item.strip() in well_known:
        authority, rid = well_known[item.strip()]
        return struct.pack("<BB6sI", 1, 1, authority.to_bytes(6, "big"), rid).hex()
    match = re.fullmatch(r"\*S-1-5-21-([0-9]+)-([0-9]+)-([0-9]+)-([0-9]+)", item.strip())
    if not match:
        raise ValueError("Unresolved name or unsupported SID in console rights")
    parts = [int(n) for n in match.groups()]
    if any(n > 0xffffffff for n in parts):
        raise ValueError("Invalid SID component")
    return struct.pack("<BB6sIIIII", 1, 5, (5).to_bytes(6, "big"), 21, *parts).hex()


def compile_profile(profile, template):
    fields = profile.removesuffix("\n").split("|")
    if len(fields) not in (7, 8) or fields[0] != "ad" or (
            len(fields) == 8 and fields[7] != "logonHours") or any(
                not field.isprintable() or not field for field in fields):
        raise ValueError("Use an original AD profile without imported rights")
    config = configparser.ConfigParser(interpolation=None, delimiters=("=",),
                                       empty_lines_in_values=False)
    try:
        config.read_string(template)
    except configparser.Error as exc:
        raise ValueError("Malformed or duplicate policy entries") from exc
    sections = [s for s in config.sections() if s.casefold() == "privilege rights"]
    if len(sections) != 1 or config.defaults():
        raise ValueError("Expected one [Privilege Rights] section and no defaults")
    rights = config[sections[0]]
    options = []
    for key, name in (("SeInteractiveLogonRight", "allow"),
                      ("SeDenyInteractiveLogonRight", "deny")):
        if key in rights:
            raw = rights[key].strip()
            sids = [sid_bytes(x) for x in raw.split(",")] if raw else []
            options.append(name + "=" + ",".join(sids))
    if not options:
        raise ValueError("No supported interactive logon rights found")
    result = ("|".join(fields + options) + "\n").encode()
    if len(result) > 4096:
        raise ValueError("Profile exceeds the kernel limit")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", type=Path)
    parser.add_argument("template", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    data = args.template.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    try:
        profile = compile_profile(args.profile.read_text(encoding="utf-8"), data.decode(encoding))
    except (ValueError, configparser.Error, struct.error) as error:
        parser.error(str(error))
    with args.output.open("xb") as out:
        out.write(profile)
    print("Imported console allow/deny rights only. Other settings are not applied.", file=sys.stderr)
    print(hashlib.sha256(profile).hexdigest())


if __name__ == "__main__":
    main()
