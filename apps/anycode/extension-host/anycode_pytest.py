"""Writes what pytest finds out to a file, one line of JSON each time."""
import json
import os

_root = os.getcwd()
_results = open(os.environ["ANYCODE_TESTS"], "a", encoding="utf-8")


def _tell(kind, name, **more):
    _results.write(json.dumps({"kind": kind, "id": name, **more}) + "\n")
    _results.flush()


def _own(file):
    """The full path of a file of the project, or None."""
    file = os.path.join(_root, file)
    inside = file.startswith(_root + os.sep) and f"{os.sep}.venv{os.sep}" not in file
    return file if inside else None


def _failure(report):
    """What went wrong, and where in the project."""
    what = report.longrepr
    crash = getattr(what, "reprcrash", None)
    if crash is None:
        return {"text": str(what)}
    places = [(crash.path, crash.lineno)]
    # A library may have failed. Then the line that called it counts.
    for entry in reversed(getattr(what.reprtraceback, "reprentries", [])):
        place = getattr(entry, "reprfileloc", None)
        if place:
            places.append((place.path, place.lineno))
    about = {"text": crash.message}
    for file, line in places:
        if _own(file):
            about.update(file=_own(file), line=line)
            break
    return about


def pytest_runtest_logstart(nodeid):
    _tell("start", nodeid)


def pytest_runtest_logreport(report):
    if report.failed:
        _tell("fail", report.nodeid, millis=report.duration * 1000, **_failure(report))
    elif report.skipped:
        _tell("skip", report.nodeid)
    elif report.when == "call":
        _tell("pass", report.nodeid, millis=report.duration * 1000)


def pytest_collectreport(report):
    if report.failed:
        _tell("broken", report.nodeid, **_failure(report))
