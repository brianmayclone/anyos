"""What rented computers cost, and the limit that nobody passes by accident.

The book lies outside the repository in ~/.local/state/anyos-lab/book.json, the
limit in ~/.config/anyos-lab/limit.json as {"month": 25, "vat": 19}. Without
that file the limit is zero and only free computers can be used.
"""
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
import fcntl
import json
import math
import os
from pathlib import Path

CONFIG = Path(os.environ.get("ANYOS_LAB_CONFIG", Path.home() / ".config/anyos-lab"))
STATE = Path(os.environ.get("ANYOS_LAB_STATE", Path.home() / ".local/state/anyos-lab"))


def now():
    return datetime.now(timezone.utc)


def limit():
    try:
        return {"month": 0, "vat": 19} | json.loads((CONFIG / "limit.json").read_text())
    except FileNotFoundError:
        return {"month": 0, "vat": 19}


def cost(entry, until):
    """Net cost of a computer up to a moment. Every started hour counts."""
    begin = datetime.fromisoformat(entry["begin"])
    end = min(until, datetime.fromisoformat(entry["ended"])) if entry.get("ended") else until
    hours = math.ceil(max((end - begin).total_seconds(), 0) / 3600)
    return entry["setup"] + hours * entry["hour"]


def last_moment(entry):
    """When the cost stops. Without an end at the provider a late computer goes on."""
    if entry.get("ended"):
        return datetime.fromisoformat(entry["ended"])
    latest = datetime.fromisoformat(entry["latest"])
    return latest if entry.get("provider_ends") else max(latest, now())


def planned(book, month):
    """Net cost of all computers that began in this month, up to their latest end"""
    return sum(cost(e, last_moment(e)) for e in book["computers"] if e["begin"].startswith(month))


def check(book, entry):
    """Refuse a computer that could pass the limit, even if nobody ends it early."""
    rules = limit()
    month = entry["begin"][:7]
    gross = (planned(book, month) + cost(entry, last_moment(entry))) * (1 + rules["vat"] / 100)
    if gross > rules["month"]:
        raise SystemExit(f"Refused: {month} could cost {gross:.2f} EUR with VAT, the limit is {rules['month']:.2f} EUR")
    return gross


@contextmanager
def opened():
    """The book, locked. It is written back when the block ends well."""
    STATE.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (STATE / "lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        path = STATE / "book.json"
        book = json.loads(path.read_text()) if path.exists() else {"computers": []}
        yield book
        save(book)


def save(book):
    """Only inside of opened()"""
    part = STATE / "book.part"
    part.write_text(json.dumps(book, indent=1) + "\n")
    part.replace(STATE / "book.json")


def find(book, name):
    for entry in book["computers"]:
        if entry["name"] == name and not entry.get("ended"):
            return entry
    raise SystemExit(f"There is no running computer {name}, see: lab.py status")


def latest_end(day):
    """A cancellation is given as a day, so the whole day has to be paid."""
    return datetime.fromisoformat(day).replace(tzinfo=timezone.utc) + timedelta(days=1)
