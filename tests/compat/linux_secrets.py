#!/usr/bin/env python3
"""Test the Secret Service of LXE on the host with the real libsecret.

Run without arguments. It builds the service with a folder instead of the
anyOS keyring and starts it through a private bus, as LXE does.
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parent.parent / "bin/lxe/linux/secrets"


def client(step):
    import gi
    gi.require_version("Secret", "1")
    from gi.repository import GLib, Secret
    schema = Secret.Schema.new("org.anyos.Test", Secret.SchemaFlags.NONE,
                               {"account": Secret.SchemaAttributeType.STRING,
                                "server": Secret.SchemaAttributeType.STRING})
    anna = {"account": "anna", "server": "one"}
    find = lambda attributes: Secret.password_lookup_sync(schema, attributes, None)
    if step == "write":
        assert find(anna) is None
        assert Secret.password_store_sync(schema, anna, Secret.COLLECTION_DEFAULT, "Mail", "gehéim 1", None)
        assert Secret.password_store_sync(schema, anna, Secret.COLLECTION_DEFAULT, "Mail", "geheim 2", None)
        assert Secret.password_store_sync(schema, {"account": "ben", "server": "one"}, None, "Ben", "", None)
        assert find(anna) == "geheim 2" and find({"account": "ben"}) == ""
        assert find({"account": "nobody"}) is None
        try:
            Secret.password_store_sync(schema, {"account": "big"}, None, "Big", "x" * 20000, None)
            raise AssertionError("a secret beyond the limit was accepted")
        except GLib.Error as error:
            assert "keyring" in error.message, error.message
        assert find(anna) == "geheim 2"
    elif step == "unreadable":
        # Neither missing nor replaced: a second record would hide the first.
        for ask in (lambda: find(anna), lambda: Secret.password_store_sync(schema, anna, None, "Mail", "second", None)):
            try:
                ask()
                raise AssertionError("an unreadable record counts as missing")
            except GLib.Error as error:
                assert "does not answer" in error.message, error.message
    else:
        service = Secret.Service.get_sync(Secret.ServiceFlags.LOAD_COLLECTIONS, None)
        login, = service.get_collections()
        assert not login.get_locked() and login.get_label() == "Login"
        flags = Secret.SearchFlags.ALL | Secret.SearchFlags.LOAD_SECRETS | Secret.SearchFlags.UNLOCK
        found = service.search_sync(schema, {"server": "one"}, flags, None)
        assert sorted((i.get_label(), i.get_secret().get_text()) for i in found) == [("Ben", ""), ("Mail", "geheim 2")]
        mail = next(i for i in found if i.get_label() == "Mail")
        assert mail.get_attributes() == {**anna, "xdg:schema": "org.anyos.Test"}
        assert mail.get_created() > 0 and mail.get_schema_name() == "org.anyos.Test"
        assert mail.set_label_sync("Post", None)
        assert mail.set_secret_sync(Secret.Value.new("neu", -1, "text/plain"), None)
        assert find(anna) == "neu"
        assert Secret.password_clear_sync(schema, anna, None)
        assert find(anna) is None and find({"account": "ben"}) == ""
    print("PASS", step)


def main():
    if len(sys.argv) > 1:
        return client(sys.argv[1])
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        services = work / "share/dbus-1/services"
        services.mkdir(parents=True)
        (work / "store").mkdir()
        subprocess.run(["cc", "-std=c11", "-g", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
                        SOURCE / "service.c", HERE / "secrets_files.c", "-l:libsystemd.so.0",
                        "-o", work / "service"], check=True)
        (services / "org.freedesktop.secrets.service").write_text(
            f"[D-BUS Service]\nName=org.freedesktop.secrets\nExec={work}/service\n")
        env = {**os.environ, "XDG_DATA_DIRS": f"{work}/share", "XDG_DATA_HOME": f"{work}/home",
               "SECRETS_DIR": str(work / "store"), "ASAN_OPTIONS": f"log_path={work}/asan"}
        # Two buses in turn: the second one finds what the first one stored.
        def run(step):
            subprocess.run(["dbus-run-session", "--", sys.executable, __file__, step], env=env, check=True, timeout=60)

        run("write")
        records = sorted((work / "store").iterdir())
        for record in records:
            record.chmod(0)
        run("unreadable")
        assert sorted((work / "store").iterdir()) == records
        for record in records:
            record.chmod(0o600)
        # A damaged one does not hide the others.
        (work / "store/99").write_bytes(b"cut")
        run("read")
        reports = [p.read_text() for p in work.glob("asan*")]
        if any("ERROR" in r for r in reports):
            sys.exit("\n".join(reports))


if __name__ == "__main__":
    main()
