"""Jobs that a session leaves with the team: it registers one and rests, and the result
wakes it. Nobody has to ask again and again whether a build or a test has ended."""
import fcntl
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

START = 60  # seconds until a job that nobody holds counts as gone
SECRET = re.compile(r"TOKEN|SECRET|PASSW|_KEY$|CREDENTIAL", re.I)
SENDER = "the queue"


def register(state, name, command, run=subprocess.run, logs=None):
    """The command starts in the folder and environment of the caller, but outlives the caller."""
    folder = state / "jobs"
    folder.mkdir(parents=True, exist_ok=True, mode=0o700)
    file = folder / f"{time.time_ns()}.json"
    logs = Path(logs or folder)  # outputs can be large and belong on the drive of the sessions
    logs.mkdir(parents=True, exist_ok=True, mode=0o700)
    log = logs / f"{file.stem}.log"
    file.write_text(json.dumps(dict(name=name, command=command, log=str(log), time=time.time())))
    keep = [f"--setenv={key}" for key in os.environ if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key) and not SECRET.search(key)]
    done = run(["systemd-run", "--user", "--collect", "--quiet", f"--unit=anyos-job-{file.stem}", f"--working-directory={os.getcwd()}",
                f"--property=StandardOutput=append:{log}", f"--property=StandardError=append:{log}", *keep,
                sys.executable, str(Path(__file__).with_name("team.py").resolve()), "job", str(file)])
    if done.returncode:
        file.unlink()
        return None
    return log


def pending(state, name, now=time.time):
    """Jobs of a session that wait or run."""
    found = []
    for path in sorted((state / "jobs").glob("*.json")):
        try:
            with path.open() as file:
                job = json.load(file)
                try:
                    fcntl.flock(file, fcntl.LOCK_SH | fcntl.LOCK_NB)
                    held = False
                except BlockingIOError:
                    held = True
        except (FileNotFoundError, ValueError):
            continue
        if not held and now() - job["time"] > START:
            path.unlink(missing_ok=True)  # its program is gone, after a restart for example
        elif job["name"] == name:
            found.append(job)
    return found


def carry_out(path, heavy, send):
    """Runs a registered job and posts the result to its session."""
    path = Path(path)
    with path.open() as file:
        fcntl.flock(file, fcntl.LOCK_EX)
        job = json.load(file)
        start = time.time()
        try:
            code = heavy(job["name"], job["command"])
        except Exception as why:  # the session must hear of it in any case
            code = f"not started, {why}"
        lines = Path(job["log"]).read_text(errors="replace").splitlines() if Path(job["log"]).exists() else []
        path.unlink(missing_ok=True)
    text = "\n".join(line[-300:] for line in lines[-25:])
    send(SENDER, job["name"], f"Your job has ended with exit code {code} after {(time.time() - start) / 60:.0f} minutes: "
         f"{' '.join(job['command'])[:200]}\nComplete output: {job['log']}\nLast lines:\n\n{text}")
    return code
