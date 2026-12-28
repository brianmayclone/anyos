#!/usr/bin/env python3
"""Give the lab access to Hetzner. The person who pays runs this in a terminal.

    python3 scripts/lab/access.py          asks for user, password and limit
    python3 scripts/lab/access.py --link   asks on a page that is only open in the own Tailscale network
    python3 scripts/lab/access.py --console  the same page for a remote console: address, user, password
    python3 scripts/lab/access.py --stdin  the same for the page of the agents: {"user", "password", "month"}
    python3 scripts/lab/access.py --timer  installs the present tool for the timer again
    python3 scripts/lab/access.py --key    only makes the SSH key and shows its public part

The password is not shown and not passed on. It is kept in ~/.config/anyos-lab,
readable only by this user. A timer of this user ends computers that are over
their last day, whenever this computer runs. The page of --link has a secret address,
works once and closes after an hour.
"""
import getpass
import hmac
import html
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import time
from urllib.parse import parse_qs

import book
import hetzner

UNITS = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "systemd/user"
HOME = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "anyos-lab"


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


def install():
    """A copy of the tool for the timer. It works without this folder and while the
    tool is being changed, and only replaces the old copy if it starts."""
    HOME.parent.mkdir(parents=True, exist_ok=True)
    new, old = HOME.with_name(HOME.name + ".new"), HOME.with_name(HOME.name + ".old")
    for folder in (new, old):
        shutil.rmtree(folder, ignore_errors=True)
    new.mkdir(mode=0o700)
    for module in Path(__file__).resolve().parent.glob("*.py"):
        shutil.copyfile(module, new / module.name)
    json.loads(subprocess.run([sys.executable, "-B", new / "lab.py", "state"], check=True, capture_output=True, cwd="/").stdout)
    if HOME.exists():
        HOME.rename(old)
    new.rename(HOME)
    shutil.rmtree(old, ignore_errors=True)


def timer():
    install()
    UNITS.mkdir(parents=True, exist_ok=True)
    lab = HOME / "lab.py"
    (UNITS / "anyos-lab-due.service").write_text(
        f'[Unit]\nDescription=anyOS Hardware Lab: end rented computers\n\n[Service]\nType=oneshot\n'
        f'ExecStart="{sys.executable}" -B "{lab}" due\n')
    (UNITS / "anyos-lab-due.timer").write_text(
        "[Unit]\nDescription=anyOS Hardware Lab: end rented computers\n\n[Timer]\nOnBootSec=3min\nOnUnitActiveSec=10min\n\n"
        "[Install]\nWantedBy=timers.target\n")
    subprocess.run(["systemctl", "--user", "daemon-reload"], check=True)
    subprocess.run(["systemctl", "--user", "enable", "--now", "anyos-lab-due.timer"], check=True)


def accept(user, password, month):
    """Keep the access data and try them. Returns if they work, and the answer for the person."""
    user, month = user.strip(), month.strip().replace(",", ".") or "25"
    try:
        limit = float(month)
    except ValueError:
        limit = -1
    if not user or not password or not 0 <= limit <= 500:
        return False, "Nichts gespeichert: Angaben fehlen, oder die Grenze liegt nicht zwischen 0 und 500 Euro."
    keep("hetzner.json", {"user": user, "password": password})
    keep("limit.json", {"month": limit, "vat": 19})
    try:
        found = hetzner.ask("/server")
    except SystemExit as error:
        # Hetzner answers 404 if there is no computer yet, but 401 for a wrong password.
        if not isinstance(error, hetzner.Refused) or error.status != 404:
            return False, f"Gespeichert, aber die Anmeldung klappt nicht: {error}"
        found = []
    timer()
    names = [f"Nummer {e['server']['server_number']}, {e['server']['product']}" for e in found]
    return True, "Anmeldung klappt. Rechner in deinem Konto: " + ("; ".join(names) or "noch keine")


def console(address, user, password):
    """Keep the access data of a remote console (KVM over IP) that the provider sent by mail"""
    address = address.strip()
    if not address.startswith("https://") or not user.strip() or not password:
        return False, "Nichts gespeichert: Es fehlt etwas, oder die Adresse beginnt nicht mit https://."
    keep("console.json", {"address": address, "user": user.strip(), "password": password})
    return True, "Gespeichert. Die Hardware-Lab-Sitzung kann die Konsole jetzt öffnen."


PAGE = """<!doctype html><html lang="de"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Hardware Lab</title><style>body{{font:17px system-ui;max-width:26em;margin:2em auto;padding:0 1em}}
input,button{{font:inherit;width:100%;box-sizing:border-box;padding:.6em;margin:.3em 0 1em}}</style>
<h1>Zugang für das Hardware Lab</h1><p>{text}</p>{form}</html>"""
FORM = """<form method="post" autocomplete="off"><label>Webservice-Benutzer<input name="user" required></label>
<label>Webservice-Kennwort<input name="password" type="password" autocomplete="new-password" required></label>
<label>Höchstens Euro im Monat, mit Mehrwertsteuer<input name="month" value="25" inputmode="decimal"></label>
<button>Speichern und prüfen</button></form>"""

CONSOLE = """<form method="post" autocomplete="off"><label>Adresse aus der E-Mail (https://…)<input name="address" required></label>
<label>Benutzer<input name="user" required></label>
<label>Kennwort<input name="password" type="password" autocomplete="new-password" required></label>
<button>Speichern</button></form>"""
KINDS = {"access": (FORM, accept, ("user", "password", "month")), "console": (CONSOLE, console, ("address", "user", "password"))}


class Form(BaseHTTPRequestHandler):
    timeout = 20

    def known(self):
        if hmac.compare_digest(self.path.encode(), self.server.secret.encode()):
            return True
        self.send_error(404)
        return False

    def page(self, text, form):
        body = PAGE.format(text=html.escape(text), form=form).encode()
        self.send_response(200)
        for name, value in (("Content-Type", "text/html; charset=utf-8"), ("Content-Length", len(body)),
                            ("Cache-Control", "no-store"), ("Referrer-Policy", "no-referrer"),
                            ("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'")):
            self.send_header(name, str(value))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.known():
            self.page("Die Daten bleiben auf deinem PC.", KINDS[self.server.kind][0])

    def do_POST(self):
        if not self.known():
            return
        length = int(self.headers.get("Content-Length") or 0)
        if not 0 < length < 5000:
            return self.send_error(400)
        fields = parse_qs(self.rfile.read(length).decode())
        # Three wrong passwords would close Hetzner's service for ten minutes.
        self.server.tries += 1
        form, take, names = KINDS[self.server.kind]
        self.server.done, text = take(*(fields.get(k, [""])[0] for k in names))
        self.page(text, "" if self.server.done or self.server.tries >= 3 else form)

    def log_message(self, *_):
        pass


def link(kind="access"):
    """Open the page in the background, so that the command ends at once and shows the address."""
    address = os.environ.get("ANYOS_LAB_ADDRESS")
    if not address:
        answer = subprocess.run(["tailscale", "ip", "-4"], capture_output=True, text=True)
        if answer.returncode or not answer.stdout.strip():
            raise SystemExit("Tailscale läuft nicht. Ohne das private Netz öffne ich keine Seite für ein Kennwort.")
        address = answer.stdout.split()[0]
    server = HTTPServer((address, 0), Form)
    server.kind = kind
    server.secret, server.done, server.tries = "/" + secrets.token_urlsafe(24), False, 0
    print(f"Diesen Link auf einem Gerät in deinem Tailscale-Netz öffnen, er gilt eine Stunde und nur einmal:\n\n"
          f"http://{address}:{server.server_port}{server.secret}", flush=True)
    if os.fork():
        return
    os.setsid()
    nothing = os.open(os.devnull, os.O_RDWR)
    for number in range(3):
        os.dup2(nothing, number)
    end, server.timeout = time.monotonic() + 60 * 60, 5
    while time.monotonic() < end and not server.done and server.tries < 3:
        server.handle_request()
    os._exit(0)


def main():
    book.CONFIG.mkdir(parents=True, exist_ok=True, mode=0o700)
    public = key()
    if sys.argv[1:] == ["--key"]:
        return print(public)
    if sys.argv[1:] == ["--timer"]:
        return timer()
    if sys.argv[1:] == ["--stdin"]:
        given = json.load(sys.stdin)
        good, text = accept(*(str(given.get(k) or "") for k in ("user", "password", "month")))
        return print(json.dumps({"good": good, "text": text}))
    if sys.argv[1:] == ["--link"]:
        return link()
    if sys.argv[1:] == ["--console"]:
        return link("console")
    print("Zugang für das Hardware Lab. Die Daten bleiben auf diesem Rechner.\n")
    good, text = accept(input("Webservice-Benutzer (beginnt meist mit #ws+): "),
                        getpass.getpass("Webservice-Kennwort (wird nicht angezeigt): "),
                        input("Höchstens wie viel Euro im Monat, mit Mehrwertsteuer? [25] "))
    print(text)
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
