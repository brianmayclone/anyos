"""Rent computers and end them again: order, adopt, last day, overview.

Everything that costs money goes through here and is written into the book
(book.py) first. lab.py calls it for a person, a timer calls end_late().
"""
from datetime import datetime, timedelta, timezone

import book
from far import Far
import hetzner
import runs


def place(args):
    """Check an offer against the limit and order it, one computer at a time."""
    public = (book.CONFIG / "key.pub").read_text().strip()
    with book.opened() as pages:
        if any(not e.get("ended") for e in pages["computers"]):
            raise SystemExit("There is a computer already, see: lab.py status")
        found = hetzner.offer(args.product)
        print(", ".join(found["text"]))
        if args.cpu not in found["cpu"]:
            raise SystemExit(f"Refused: this is an {found['cpu']}, not {args.cpu}")
        if found["setup"]:
            raise SystemExit(f"Refused: the setup costs {found['setup']:.2f} EUR without VAT")
        start = book.now()
        entry = {"name": args.name, "number": None, "begin": start.isoformat(), "days": args.days, "hour": found["hour"],
                 "setup": 0, "latest": book.latest_end((start + timedelta(days=args.days)).date().isoformat()).isoformat()}
        gross = book.check(pages, entry)
        key = hetzner.fingerprint(public)
        if args.buy:
            # In the book first. If the answer gets lost, no second one is ordered.
            entry["transaction"] = "unknown"
            pages["computers"].append(entry)
            book.save(pages)
        try:
            answer = hetzner.order(args.product, key, args.buy)
        except SystemExit as error:
            if args.buy and isinstance(error, hetzner.Refused) and 400 <= error.status < 500:  # for certain
                pages["computers"].remove(entry)
                book.save(pages)
            raise
        if args.buy:
            entry["transaction"] = answer["id"]
    print(f"{'Ordered' if args.buy else 'Hetzner would take this order'}: {found['hour'] * vat():.4f} EUR an hour, "
          f"{gross:.2f} EUR with VAT at most in {args.days} days")


def arrived(entry):
    """Fill in an ordered computer as soon as Hetzner has it ready."""
    if entry["transaction"] == "unknown":
        print(f"The answer to the order of {entry['name']} is missing. Look at {hetzner.SITE}")
        return
    answer = hetzner.ordered(entry["transaction"])
    if answer["status"] == "cancelled":
        entry.update(ended=entry["begin"], refused=True)
    elif answer["status"] == "ready":
        entry.update(number=answer["server_number"], address=answer["server_ip"])
        entry["until"] = (book.now() + timedelta(days=entry["days"])).isoformat()
        day = entry["until"][:10]
        entry["latest"] = book.latest_end(day).isoformat()
        try:
            entry["provider_ends"] = hetzner.cancel(entry["number"], day)
        except SystemExit as error:
            print(error)  # The computer has to be in the book all the same.


def adopt(args):
    if args.days < 1 or args.days > 31:
        raise SystemExit("Between one day and 31 days")
    start = datetime.fromisoformat(args.since).astimezone(timezone.utc) if args.since else book.now()
    until = (book.now() + timedelta(days=args.days)).isoformat()
    day = until[:10]
    entry = {"name": args.name, "number": args.number, "begin": start.isoformat(), "hour": args.hour,
             "setup": args.setup, "until": until, "latest": book.latest_end(day).isoformat()}
    with book.opened() as pages:
        if any(e["name"] == args.name for e in pages["computers"]):
            raise SystemExit(f"The name {args.name} is in the book already")
        # In the book in any case: it is rented already and costs money.
        entry["address"] = hetzner.server(args.number)["server_ip"]
        entry["provider_ends"] = hetzner.cancel(args.number, day)
        try:
            gross = book.check(pages, entry)
            print(f"The month can cost {gross:.2f} EUR with VAT if the computer ends in time.")
        except SystemExit as error:
            entry["blocked"] = True
            print(f"{error}\nThe computer is in the book but cannot be used. End it: lab.py end {args.name}")
        pages["computers"].append(entry)
    if entry["provider_ends"]:
        print(f"{args.name} ends on {day} by itself.")
    else:
        print(f"WARNING: The provider did not take {day} as the end. Only this computer ends {args.name}, when it runs.")
    return 1 if entry.get("blocked") else 0


def due():
    """Called by a timer. A fault is written down for the page and "status"."""
    try:
        end_late()
    except BaseException as error:
        book.beat((str(error) or type(error).__name__).strip()[:300])
        raise
    book.beat()


def end_late():
    """End what is over its time. The day that is fixed at the provider lasts until
    midnight, so it is only the net below: we end the computer after exactly D days."""
    with book.opened() as pages:
        for entry in pages["computers"]:
            if entry["number"] is None and not entry.get("ended"):
                arrived(entry)
        late = [e for e in pages["computers"] if e["number"] and not e.get("ended") and over(e)]
        for entry in late:
            if entry.get("provider_ends") and datetime.fromisoformat(entry["latest"]) <= book.now():
                entry["ended"] = entry["latest"]
    failed = []
    for entry in late:
        if not entry.get("ended"):
            try:
                end(entry["name"])
            except SystemExit as error:  # The others have to end all the same.
                failed.append(f"{entry['name']}: {error}")
    if failed:
        raise SystemExit("; ".join(failed))


def over(entry):
    return datetime.fromisoformat(entry.get("until", entry["latest"])) <= book.now()


def ready(pages, name):
    entry = book.find(pages, name)
    if entry.get("transaction") and entry["number"] is None:
        arrived(entry)
        if entry["number"] is None:
            raise SystemExit(f"{name} is ordered but not ready yet")
    return entry


def setup(name, disk=None):
    with book.opened() as pages:
        entry = ready(pages, name)
    Far(entry).setup(lambda ssh, host: hetzner.install(ssh, host, disk))


def restart(name):
    with book.opened() as pages:
        hetzner.restart(ready(pages, name)["number"])


def firewall(name, closed=False):
    with book.opened() as pages:
        number = ready(pages, name)["number"]
    hetzner.firewall(number, closed)


def rescue(name):
    """Restart into the rescue system, for a Linux that does not start any more"""
    with book.opened() as pages:
        entry = ready(pages, name)
    hetzner.rescue(entry["number"], hetzner.fingerprint((book.CONFIG / "key.pub").read_text()))
    hetzner.restart(entry["number"])
    Far(entry).forget()


def end(name):
    with book.opened() as pages:
        entry = ready(pages, name)
        try:
            hetzner.cancel(entry["number"], "now")
        except SystemExit:
            entry["provider_ends"] = False
            book.save(pages)
            entry["provider_ends"] = hetzner.ends(entry["number"])
            book.save(pages)
            raise
        entry["ended"] = book.now().isoformat()
        print(f"{name} is cancelled. It cost about {book.cost(entry, book.now()) * vat():.2f} EUR with VAT.")


def vat():
    return 1 + book.limit()["vat"] / 100


def status():
    with book.opened() as pages:
        month = book.now().isoformat()[:7]
        for e in pages["computers"]:
            state = "ended" if e.get("ended") else f"ends by {e.get('until', e['latest'])[:16]} UTC"
            state += ", over the limit" if e.get("blocked") else ""
            moment = min(book.now(), book.last_moment(e))
            print(f"{e['name']}: {state}, {book.cost(e, moment) * vat():.2f} EUR so far, "
                  f"{book.cost(e, book.last_moment(e)) * vat():.2f} EUR at most")
        for warning in book.warnings(pages, hetzner.SITE):
            print("WARNING:", warning)
        print(f"{month}: {book.planned(pages, month) * vat():.2f} EUR at most, limit {book.limit()['month']:.2f} EUR")


def state():
    """Everything that the page of the agents shows, without addresses and numbers of computers"""
    with book.opened() as pages:
        now, rules = book.now(), book.limit()
        month = now.isoformat()[:7]
        spent = sum(book.cost(e, min(now, book.last_moment(e))) for e in pages["computers"] if e["begin"].startswith(month))
        computers = [{"name": e["name"], "begin": e["begin"], "until": e.get("ended") or e.get("until") or book.last_moment(e).isoformat(),
                      "over": bool(e.get("ended")) or (bool(e.get("provider_ends")) and book.last_moment(e) <= now),
                      "blocked": bool(e.get("blocked")), "waiting": e["number"] is None and not e.get("ended"),
                      "provider_ends": bool(e.get("provider_ends")), "hour": e["hour"] * vat(),
                      "spent": book.cost(e, min(now, book.last_moment(e))) * vat(),
                      "most": book.cost(e, book.last_moment(e)) * vat()} for e in reversed(pages["computers"])]
        return {"month": month, "limit": rules["month"], "spent": spent * vat(),
                "most": book.planned(pages, month) * vat(), "computers": computers, "runs": runs.listed(),
                "warnings": book.warnings(pages, hetzner.SITE)}
