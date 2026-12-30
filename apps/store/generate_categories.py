#!/usr/bin/env python3
"""Build a display-only index from verified local F-Droid snapshots.

Run 'python3 apps/store/generate_categories.py DIR' where DIR contains the
pinned <source>/index-v2.json snapshots for the offline sidebar. Source
keys and fingerprints are maintained in libs/libaxe/src/source.rs. This
script reads only metadata. It neither downloads nor authorizes packages.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent

# Update after verifying new entry.jar signatures and index hashes against
# the corresponding AXE repository. These pins make regeneration repeatable.
SNAPSHOTS = {
    "fdroid": "2e29fa42ff2289f5c637581b6f7e1a86e9a1d31ce226375088c706b12184a4e6",
    "guardian": "b33fdfa82cf983d21c381a085ee59fab8024218ab2885847c0afa7c8f1283b38",
    "izzy": "11a73e1721417e3d27734109397d2b7fb3a6de0d09892e0928d6ee8065c7c542",
    "kde": "b04c6fbcd900f079ff97ecf38cdf6bd68ccfbdeabb4d9a5a9d5432a9efe44e0a",
    "molly": "e84f096606805e96c254f7e3d395787f326d23ce0a6b9647d9b58c583b996175",
}

# First matching group wins. Specific uses outrank general tags such as
# "Internet", "System" and "Multimedia". Keep in sync with the Store sidebar.
GROUPS = (
    ("games", {"Games", "Game Helper", "Dice", "Visual Novel"}),
    ("dev", {"Development", "Code & Forge"}),
    ("security", {"Password & 2FA", "File Encryption & Vault", "Text Encryption"}),
    ("graphics", {"Graphics", "Draw", "Camera", "Gallery"}),
    ("audio", {"Music", "Music Practice Tool", "Podcast", "Radio", "Lyrics",
               "Ambient Sound", "Audiobook"}),
    ("media", {"Online Media Player", "Local Media Player", "Recorder", "Cast"}),
    ("web", {"Browser"}),
    ("network", {"Messaging", "Email", "Voice & Video Chat", "Social Network",
                 "Phone & SMS", "Forum", "VPN & Proxy", "DNS & Hosts", "News",
                 "Network Analyzer", "File Transfer", "Download", "Remote Access",
                 "AI Chat", "Cloud Storage & File Sync", "Bookmark", "Push"}),
    ("education", {"Education", "Science & Education", "Translation & Dictionary", "Religion"}),
    ("office", {"Office", "Writing", "Reading", "Note", "Task", "Finance Manager",
                "Calendar & Agenda", "Schedule", "Inventory", "Shopping List", "Money",
                "Ebook Reader", "Time Tracker", "Contact", "Text Editor", "OCR"}),
    ("media", {"Multimedia"}),
    ("security", {"Security", "Firewall"}),
    ("network", {"Internet", "Network", "Connectivity"}),
    ("system", {"System", "Keyboard & IME", "Launcher", "App Manager", "Notification",
                "Theming", "Xposed", "App Store & Updater", "Icon Pack", "Battery"}),
    ("utils", {"Utility", "Sports & Health", "Navigation", "Timer", "Health Manager",
               "Wallpaper", "Remote Controller", "Workout", "Calculator", "Habit Tracker",
               "Market & Price", "Wallet", "Weather", "Alarm Clock", "Clock",
               "Location Tracker & Sharer", "Public Transport", "Diet", "Digital Wellbeing",
               "Clipboard", "Meditation", "Medication", "Mental Health", "File Manager",
               "Speech Recognizer", "Emergency Action", "Recipe Manager", "Flashlight",
               "Stopwatch", "Unit Convertor", "Volume", "Text to Speech", "Emulator",
               "Pass Wallet", "Time", "Automation", "Food"}),
)


def category(tags):
    if any(tag.endswith(" Game") for tag in tags):
        return "games"
    return next((name for name, group in GROUPS if group.intersection(tags)), None)


def generate(root):
    sources = defaultdict(list)
    for row in (HERE / "android.tsv").read_text(encoding="utf-8").splitlines():
        app, _, _, _, _, _, source = row.split("\t")
        if not re.fullmatch(r"[a-z]+", source) or not re.fullmatch(r"[a-zA-Z0-9_.]+", app):
            raise ValueError(f"Invalid source or application ID: {source}, {app}")
        if source != "upstream":
            sources[source].append(app)

    rows = {}
    for source, apps in sorted(sources.items()):
        index = (root / source / "index-v2.json").read_bytes()
        if hashlib.sha256(index).hexdigest() != SNAPSHOTS[source]:
            raise ValueError(f"Different {source} snapshot, verify before updating pins")
        packages = json.loads(index)["packages"]
        for app in apps:
            tags = packages.get(app, {}).get("metadata", {}).get("categories", [])
            name = category(tags)
            if name:
                rows[app] = name
            else:
                print(f"No matching category for {source}/{app}: {tags}")
    return "".join(f"{app}\t{name}\n" for app, name in sorted(rows.items()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--output", type=Path, default=HERE / "android-categories.tsv")
    args = parser.parse_args()
    args.output.write_bytes(generate(args.root).encode("ascii"))
