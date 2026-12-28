"""Dedicated computers of Hetzner through the Robot web service.

Everything that is special about this provider is here. rent.py and access.py use
it, nothing else does. It can order, install, restart and cancel a computer. Hetzner takes orders only after the
person who pays has allowed them in the settings of Robot. The access data lie in
~/.config/anyos-lab/hetzner.json as {"user": "...", "password": "..."}.
https://robot.hetzner.com/doc/webservice/en.html
"""
import base64
import ipaddress
import json
import os
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request

import book

SITE = "https://robot.hetzner.com"
ADDRESS = os.environ.get("ANYOS_LAB_ROBOT", "https://robot-ws.your-server.de")
MINE = os.environ.get("ANYOS_LAB_MINE", "https://ip.hetzner.com")


class Refused(SystemExit):
    """The provider answered and said no. status is the number of HTTP."""

    def __init__(self, path, status, reason):
        super().__init__(f"Hetzner refused {path}: {status} {reason}")
        self.status = status


def ask(path, method=None, **fields):
    """GET without fields, POST with them, or the given method. Errors never show the access data."""
    secret = book.CONFIG / "hetzner.json"
    if not secret.exists():
        raise SystemExit(f"The access data are missing: {secret}")
    if secret.stat().st_mode & 0o077:
        raise SystemExit(f"Others can read {secret}, run: chmod 600 {secret}")
    access = json.loads(secret.read_text())
    request = urllib.request.Request(ADDRESS + path, urllib.parse.urlencode(fields, doseq=True).encode() if fields else None,
                                     method=method)
    token = base64.b64encode(f"{access['user']}:{access['password']}".encode()).decode()
    request.add_header("Authorization", "Basic " + token)
    try:
        with urllib.request.urlopen(request, timeout=30) as answer:
            return json.loads(answer.read() or b"null")
    except urllib.error.HTTPError as error:
        try:
            reason = json.load(error)["error"]["code"]
        except (ValueError, KeyError, TypeError):
            reason = error.reason
        raise Refused(path, error.code, reason) from None
    except urllib.error.URLError as error:
        raise SystemExit(f"Hetzner cannot be reached: {error.reason}") from None


def server(number):
    return ask(f"/server/{int(number)}")["server"]


def offer(product):
    """An offer of the auction with its prices without VAT, IPv4 included"""
    found = ask(f"/order/server_market/product/{int(product)}")["product"]
    address = next(a for a in found["orderable_addons"] if a["id"] == "primary_ipv4")["prices"]
    if found["price_hourly"] is None or any(a["price"]["hourly_net"] is None for a in address):
        raise SystemExit("This offer is not charged by the hour")
    return {"cpu": found["cpu"], "text": found["description"],
            "hour": float(found["price_hourly"]) + max(float(a["price"]["hourly_net"]) for a in address),
            "setup": float(found["price_setup"]) + max(float(a["price_setup"]["net"]) for a in address)}


def fingerprint(public):
    """Of our key at Hetzner, which gets it now if it is not there"""
    try:
        for entry in ask("/key"):
            if entry["key"]["data"].split()[:2] == public.split()[:2]:
                return entry["key"]["fingerprint"]
    except Refused as error:
        if error.status != 404:
            raise
    return ask("/key", name="anyos-lab", data=public)["key"]["fingerprint"]


def order(product, key, buy):
    """Send the order. Without `buy` Hetzner only checks it."""
    fields = {"product_id": int(product), "authorized_key[]": key, "addon[]": "primary_ipv4"}
    if not buy:
        fields["test"] = "true"
    return ask("/order/server_market/transaction", **fields)["transaction"]


def ordered(transaction):
    return ask(f"/order/server_market/transaction/{transaction}")["transaction"]


def cancel(number, day):
    """Cancel for a day or "now". False if the end on that day was not confirmed:
    Hetzner's help says that dedicated computers can only be cancelled at once,
    the description of the web service knows a day. A computer that already has a day
    has to be taken back before it can end at once. If that fails, the day is set again."""
    path = f"/server/{int(number)}/cancellation"
    state = ask(path)["cancellation"]
    fields = {"cancellation_date": day}
    if state.get("reservation_possible"):
        fields["reserve_location"] = "false"
    if day == "now":
        planned = state["cancellation_date"] if state["cancelled"] else None
        if planned:
            ask(path, method="DELETE")
        try:
            # The computer may be gone from the list afterwards, so nothing to ask.
            ask(path, **fields)
        except SystemExit:
            if planned:
                ask(path, **fields | {"cancellation_date": planned})
            raise
        return True
    try:
        ask(path, **fields)
    except SystemExit as error:
        print(error)
        return False
    state = ask(path)["cancellation"]
    return bool(state["cancelled"]) and state["cancellation_date"] == day


def ends(number):
    """If the end of the computer is fixed for a day"""
    return bool(ask(f"/server/{int(number)}/cancellation")["cancellation"]["cancelled"])


def restart(number):
    """The hardware reset of the computer"""
    offered = ask(f"/reset/{int(number)}")["reset"]["type"]
    if "hw" not in offered:
        raise SystemExit(f"This computer has no hardware reset, only {', '.join(offered)}")
    ask(f"/reset/{int(number)}", type="hw")


def mine():
    """The IPv4 address from which this computer reaches the provider"""
    said = subprocess.run(["curl", "-4", "-s", "-m", "20", MINE], capture_output=True, text=True).stdout.strip()
    try:
        return str(ipaddress.IPv4Address(said))
    except ValueError:
        raise SystemExit("The address of this computer is not known, the firewall stays as it is") from None


def firewall(number, closed=False):
    """Only this computer reaches the rented one, with closed nobody does. The new rules
    replace the old ones. Answers to connections of the rented computer still arrive,
    and Hetzner's own services, which the rescue system needs. IPv6 is shut."""
    rules = [] if closed else [{"name": "lab", "ip_version": "ipv4", "src_ip": mine() + "/32", "action": "accept"}]
    rules += [{"name": "answers", "ip_version": "ipv4", "protocol": "tcp", "tcp_flags": "ack",
               "dst_port": "32768-65535", "action": "accept"}]
    fields = {f"rules[input][{i}][{key}]": value for i, rule in enumerate(rules) for key, value in rule.items()}
    path = f"/firewall/{int(number)}"
    ask(path, status="active", filter_ipv6="true", whitelist_hos="true", **fields,
        **{"rules[output][0][name]": "all", "rules[output][0][action]": "accept"})
    for _ in range(60):
        now = ask(path)["firewall"]
        if now["status"] != "in process":
            break
        time.sleep(float(os.environ.get("ANYOS_LAB_PAUSE", 5)))
    names = [rule["name"] for rule in now["rules"]["input"]]
    if now["status"] != "active" or not now["filter_ipv6"] or names != [rule["name"] for rule in rules]:
        raise SystemExit("The firewall does not have the new rules, do not start anyOS there")


def rescue(number, key):
    """The next start goes into the rescue system, once and within an hour."""
    ask(f"/boot/{int(number)}/rescue", **{"os": "linux", "authorized_key[]": key})


def install(ssh, name, disk=None):
    """Linux from the rescue system. The first disk is erased for it, NVMe before SATA,
    or the named one. The others stay as they are. The computer restarts then. False if it does not run the
    rescue system, so an installed Linux is never erased."""
    installer = "/root/.oldroot/nfs/install/installimage"
    if ssh(f"test -x {installer}", check=False).returncode:
        return False
    disks = json.loads(ssh("lsblk -J -d -b -o NAME,TYPE,TRAN,SIZE").stdout)["blockdevices"]
    disks = [d for d in disks if d["type"] == "disk" and d["tran"] in ("nvme", "sata")]
    if not disks:
        raise SystemExit("The computer has no disk that is known here")
    if disk and disk not in [d["name"] for d in disks]:
        raise SystemExit(f"The computer has no disk {disk}")
    disk = disk or min(disks, key=lambda d: (d["tran"] != "nvme", d["name"]))["name"]
    images = ssh("ls /root/images/Ubuntu-2404-*-amd64-base.tar.*").stdout.split()
    image = [i for i in images if not i.endswith(".sig")][-1]
    print(f"Linux goes to {disk}")
    ssh(f"export TERM=xterm; {installer} -a -n {name} -r no -f no -t yes -d {disk} -i {image} "
        "-p /boot:ext4:1G,/:ext4:all > /root/install.log 2>&1 || { tail -20 /root/install.log >&2; exit 1; }")
    ssh("systemctl reboot || reboot", check=False)
    return True
