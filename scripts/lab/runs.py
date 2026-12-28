"""What the lab has tried, for the page of the agents (scripts/vm-live).

Every run has a folder in ~/.local/state/anyos-lab/runs with run.json and the
pictures. The file stays locked while the run goes on, so one that was broken
off is recognized without its help.
"""
from contextlib import contextmanager
import fcntl
import json
from pathlib import Path
import shutil

import book

KEPT = 60


def folder():
    return book.STATE / "runs"


def write(path, run):
    path.seek(0)
    path.truncate()
    path.write(json.dumps(run, indent=1) + "\n")
    path.flush()


@contextmanager
def recorded(job, path, on, output):
    """Keep a record of the run. Its results come from the folders of the tests."""
    names = [test["name"] for test in job["tests"]]
    for name in names:
        (output / name / "test.json").unlink(missing_ok=True)
    start = book.now()
    here = folder() / start.strftime("%Y%m%d-%H%M%S-%f")
    here.mkdir(parents=True, mode=0o700)
    manifest = Path(job["image"]).parent / "manifest.json"
    try:
        commit = str(json.loads(manifest.read_text())["commit"])[:40]
    except (OSError, ValueError, KeyError, TypeError):
        commit = None
    run = {"title": str(job.get("title") or path.stem), "on": on, "commit": commit, "begin": start.isoformat(),
           "output": str(output), "tests": names}
    with (here / "run.json").open("w") as file:
        fcntl.flock(file, fcntl.LOCK_EX)
        write(file, run)
        try:
            yield
        except BaseException as error:
            run["trouble"] = (str(error) or type(error).__name__).strip()[:600]
            raise
        finally:
            run["results"] = [result(output, name) for name in names]
            for number, name in enumerate(names):
                picture = output / name / "screen.png"
                if run["results"][number].get("result") and picture.is_file():
                    shutil.copyfile(picture, here / f"{number}.png")
            write(file, run | {"ended": book.now().isoformat()})
    for old in sorted(p for p in folder().iterdir() if p.is_dir())[:-KEPT]:
        shutil.rmtree(old, ignore_errors=True)


def result(output, name):
    try:
        found = json.loads((Path(output) / name / "test.json").read_text())
        return {key: found[key] for key in ("result", "seconds", "end", "reason") if key in found}
    except (OSError, ValueError, TypeError):
        return {}


def listed():
    """All runs, the newest first"""
    found = []
    for path in sorted(folder().glob("*/run.json"), reverse=True):
        try:
            with path.open() as file:
                run = json.loads(file.read())
                try:
                    fcntl.flock(file, fcntl.LOCK_SH | fcntl.LOCK_NB)
                    going = False
                except BlockingIOError:
                    going = True
            results = run.get("results") or [result(run["output"], name) for name in run["tests"]]
            tests = [{"name": name, "picture": (path.parent / f"{number}.png").is_file()} | results[number]
                     for number, name in enumerate(run["tests"])]
            state = "going" if going else "ended" if run.get("ended") else "broken off"
            found.append({"id": path.parent.name, "state": state, "tests": tests} |
                         {key: run.get(key) for key in ("title", "on", "commit", "begin", "ended", "trouble")})
        except (OSError, ValueError, KeyError, TypeError, IndexError):
            continue
    return found
