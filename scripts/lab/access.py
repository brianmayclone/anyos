#!/usr/bin/env python3
"""Give the lab access to Hetzner. The person who pays runs this in a terminal.

    python3 scripts/lab/access.py          asks for user, password and limit
    python3 scripts/lab/access.py --key    only makes the SSH key and shows its public part

The password is not shown and not passed on. It is kept in ~/.config/anyos-lab,
readable only by this user. A timer of this user ends computers that are over
their last day, whenever this computer runs.
"""
import getpass
import json
import os
from pathlib import Path
import subprocess
import sys

import book
import hetzner

UNITS = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "systemd/user"


def keep(name, value):
    path = book.CONFIG / name
    part = path.with_suffix(".part")
    part.unlink(missing_ok=True)
    with os.fdopen(os.open(part, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as file:
        json.dump(value, file)
    part.replace(path)


def key():
    path = book.CONFIG / "key"
    if not path.exists():
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "anyos-lab", "-f", path], check=True)
    return path.with_suffix(".pub").read_text().strip()


def timer():
    UNITS.mkdir(parents=True, exist_ok=True)
    lab = Path(__file__).resolve().parent / "lab.py"
    (UNITS / "anyos-lab-due.service").write_text(
        f'[Unit]\nDescription=anyOS Hardware Lab: end rented computers\n\n[Service]\nType=oneshot\n'
        f'ExecStart="{sys.executable}" "{lab}" due\n')
    (UNITS / "anyos-lab-due.timer").write_text(
        "[Unit]\nDescription=anyOS Hardware Lab: end rented computers\n\n[Timer]\nOnBootSec=3min\nOnUnitActiveSec=10min\n\n"
        "[Install]\nWantedBy=timers.target\n")
    subprocess.run(["systemctl", "--user", "daemon-reload"], check=True)
    subprocess.run(["systemctl", "--user", "enable", "--now", "anyos-lab-due.timer"], check=True)


def main():
    book.CONFIG.mkdir(parents=True, exist_ok=True, mode=0o700)
    public = key()
    if sys.argv[1:] == ["--key"]:
        return print(public)
    print("Zugang für das Hardware Lab. Die Daten bleiben auf diesem Rechner.\n")
    user = input("Webservice-Benutzer (beginnt meist mit #ws+): ").strip()
    password = getpass.getpass("Webservice-Kennwort (wird nicht angezeigt): ")
    month = input("Höchstens wie viel Euro im Monat, mit Mehrwertsteuer? [25] ").strip().replace(",", ".") or "25"
    if not user or not password or not 0 <= float(month) <= 500:
        raise SystemExit("Nichts gespeichert: Angaben fehlen, oder die Grenze liegt nicht zwischen 0 und 500 Euro.")
    keep("hetzner.json", {"user": user, "password": password})
    keep("limit.json", {"month": float(month), "vat": 19})
    timer()
    try:
        found = hetzner.ask("/server")
    except SystemExit as error:
        # Hetzner answers 404 if there is no computer yet, but 401 for a wrong password.
        if "404" not in str(error):
            raise SystemExit(f"Gespeichert, aber die Anmeldung klappt nicht: {error}\nBitte noch einmal starten.") from None
        found = []
    print("\nAnmeldung klappt. Rechner in deinem Konto:")
    for entry in found:
        print(f"  Nummer {entry['server']['server_number']}, {entry['server']['product']}")
    if not found:
        print("  noch keine")


if __name__ == "__main__":
    main()
