#!/usr/bin/env python3
"""Verify a local Fuchsia release checkout before porting. Requires Python 3.11+ and Git."""

import argparse
import subprocess
import tomllib
from pathlib import Path

WLAN = "src/connectivity/wlan/lib"
SOURCES = [f"{WLAN}/{path}" for path in (
    "common/rust/src", "eapol/src", "fcg-crypto/src", "rsn/src", "sme/src/client",
)]
NOTICES = ("LICENSE", "PATENTS")


class CheckoutParser(argparse.ArgumentParser):
    def error(self, message):
        # argparse can echo the caller's paths in invalid arguments.
        super().error("provide exactly one Fuchsia checkout directory")


def main():
    parser = CheckoutParser(prog="check_upstream.py", description=__doc__)
    parser.add_argument("checkout", metavar="CHECKOUT", help="root of the Fuchsia Git checkout")
    path = parser.parse_args().checkout
    checkout = Path(path)
    if not path or not checkout.is_dir():
        raise SystemExit("The Fuchsia checkout must be an existing directory.")
    root = Path(__file__).resolve().parent.parent
    try:
        with (root / "Cargo.toml").open("rb") as manifest:
            pin = tomllib.load(manifest)["package"]["metadata"]["fuchsia"]
        branch = "releases/" + pin["release"]
        revision = pin["revision"]
        if not isinstance(revision, str):
            raise ValueError
    except (OSError, KeyError, TypeError, ValueError):
        raise SystemExit("Cannot read the Fuchsia release pin in Cargo.toml.") from None

    def git(*args):
        # Git diagnostics, status records and exception text can contain local paths.
        try:
            return subprocess.check_output(
                ["git", "--no-optional-locks", *args], cwd=checkout, stderr=subprocess.DEVNULL
            ).rstrip(b"\r\n")
        except (OSError, ValueError):
            raise SystemExit("Cannot run Git in the checkout directory.") from None
        except subprocess.CalledProcessError:
            raise SystemExit(f"Git {args[0]} failed while checking the checkout.") from None

    # At the worktree root the prefix is empty, so no absolute path is needed.
    if git("rev-parse", "--is-inside-work-tree", "--show-prefix") != b"true":
        raise SystemExit("Supply the root of the Fuchsia Git checkout.")
    if git("rev-parse", "HEAD") != revision.encode():
        raise SystemExit("Checkout HEAD differs from the revision pinned in Cargo.toml.")
    # A detached checkout at the pin is fine even after the release branch advances.
    if not git("for-each-ref", "--contains=HEAD", "--format=%(refname)",
               f"refs/heads/{branch}", f"refs/remotes/*/{branch}"):
        raise SystemExit("No local or remote-tracking release branch contains the pinned revision.")
    for path in SOURCES:
        if not (checkout / path).is_dir():
            raise SystemExit(f"Missing upstream source directory {path}.")
    if git("status", "--porcelain", "--untracked-files=normal", "--", *SOURCES, *NOTICES):
        raise SystemExit("Upstream WLAN sources or notices have local changes.")
    for name in NOTICES:
        if (root / name).read_bytes() != (checkout / name).read_bytes():
            raise SystemExit(f"{name} differs from the pinned release.")
    print(f"Verified Fuchsia {branch} at {revision}, clean WLAN sources and matching notices.")


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        raise SystemExit(130) from None
    except (OSError, RuntimeError):
        raise SystemExit("Cannot read the project or upstream files.") from None
