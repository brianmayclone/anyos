"""A fresh installation opens no port that nobody asked for: python3 tests/network_services.py"""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Started without asking. A new name here must not accept connections by itself.
STARTED = {"apkgd", "certd", "contactsd", "crond", "dnsd", "domain-sync", "keyringd", "logd", "lxed", "networkd", "ntpd", "rdpd",
           "spoold", "vdagent"}
OFF = {"ftpd", "httpd", "vncd"}


def switches(path, key):
    text = (ROOT / path).read_text()
    return dict(re.findall(rf'default_bool\("{key}", (true|false)\)', text))


services = switches("system/svc/src/defaults.rs", r"([a-z-]+)/config/enabled")
assert {n for n, on in services.items() if on == "true"} == STARTED, services
assert {n for n, on in services.items() if on == "false"} == OFF, services
# Without an entry above, `svc` starts a service from this folder.
assert {p.name for p in (ROOT / "sysroot/System/etc/svc").iterdir()} == STARTED | OFF

# The daemon and its settings register the same values. The first one wins.
for daemon, settings in [("ftpd", "ftp-settings"), ("vncd", "vnc-settings")]:
    ours = switches(f"system/daemons/{daemon}/src/config.rs", "(config/[a-z_]+)")
    assert ours == switches(f"apps/{settings}/src/main.rs", "(config/[a-z_]+)"), daemon
    assert ours["config/accept_connections"] == "false", daemon
ftp = switches("system/daemons/ftpd/src/config.rs", "(config/[a-z_]+)")
assert ftp["config/allow_anonymous"] == "false" and ftp["config/chroot_users"] == "true"
print("network services: ok")
