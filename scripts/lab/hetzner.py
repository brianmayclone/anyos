"""Dedicated computers of Hetzner through the Robot web service.

This file can restart and cancel a computer. It cannot order one, on purpose:
that stays with the person who pays. The access data lie in
~/.config/anyos-lab/hetzner.json as {"user": "...", "password": "..."}.
https://robot.hetzner.com/doc/webservice/en.html
"""
import base64
import json
import os
import urllib.error
import urllib.parse
import urllib.request

import book

ADDRESS = os.environ.get("ANYOS_LAB_ROBOT", "https://robot-ws.your-server.de")


def ask(path, **fields):
    """GET without fields, POST with them. Errors never show the access data."""
    secret = book.CONFIG / "hetzner.json"
    if not secret.exists():
        raise SystemExit(f"The access data are missing: {secret}")
    if secret.stat().st_mode & 0o077:
        raise SystemExit(f"Others can read {secret}, run: chmod 600 {secret}")
    access = json.loads(secret.read_text())
    request = urllib.request.Request(ADDRESS + path, urllib.parse.urlencode(fields).encode() if fields else None)
    token = base64.b64encode(f"{access['user']}:{access['password']}".encode()).decode()
    request.add_header("Authorization", "Basic " + token)
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            return json.load(answer)
    except urllib.error.HTTPError as error:
        try:
            reason = json.load(error)["error"]["code"]
        except (ValueError, KeyError, TypeError):
            reason = error.reason
        raise SystemExit(f"Hetzner refused {path}: {error.code} {reason}") from None
    except urllib.error.URLError as error:
        raise SystemExit(f"Hetzner cannot be reached: {error.reason}") from None


def server(number):
    return ask(f"/server/{int(number)}")["server"]


def cancel(number, day):
    """Cancel for a day or "now". False if the end on that day was not confirmed:
    Hetzner's help says that dedicated computers can only be cancelled at once,
    the description of the web service knows a day."""
    path = f"/server/{int(number)}/cancellation"
    state = ask(path)["cancellation"]
    fields = {"cancellation_date": day}
    if state.get("reservation_possible"):
        fields["reserve_location"] = "false"
    if day == "now":
        # The computer may be gone from the list afterwards, so nothing to ask.
        ask(path, **fields)
        return True
    try:
        ask(path, **fields)
    except SystemExit as error:
        print(error)
        return False
    state = ask(path)["cancellation"]
    return bool(state["cancelled"]) and state["cancellation_date"] == day


def restart(number):
    """The hardware reset of the computer"""
    offered = ask(f"/reset/{int(number)}")["reset"]["type"]
    if "hw" not in offered:
        raise SystemExit(f"This computer has no hardware reset, only {', '.join(offered)}")
    ask(f"/reset/{int(number)}", type="hw")
