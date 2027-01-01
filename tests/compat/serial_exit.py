"""Diagnose interrupted LXE status records without guessing a process result."""
import re
import shlex

# Only strip a whole, independently recognizable line. A second timestamp
# inside it can mean that the first writer lost bytes before the newline.
_COMMIT = re.compile(
    rb"\[\d+\] \[exfat-commit\] path=/[^\r\n\[\]]+ size=\d+ "
    rb"entry_dirty=(?:true|false) durable=(?:true|false)\r?\n"
)
_INTERRUPTED = re.compile(rb"lxe exit: tid=(\d+) [a-z0-9_= ]{0,80}(?=\[\d+\] )")
_TAIL = re.compile(rb"[a-z0-9_= ]{1,100}\r?\n")


def interrupted_exit(data, finished, log, tid):
    """Return (status, raw end offset) for one intact, interrupted exit."""
    record = re.compile(finished + rb"waiter=\d+ children_killed=\d+\r?\n")
    found = None
    interrupted = 0
    fragments = []
    for prefix in _INTERRUPTED.finditer(data):
        if prefix[1] != tid:
            continue
        interrupted += 1
        inserted = _COMMIT.match(data, prefix.end())
        suffix = inserted and _TAIL.match(data, inserted.end())
        if suffix:
            line = prefix[0] + suffix[0]
            match = record.fullmatch(line)
            if match:
                if found is not None:
                    raise TimeoutError(f"ambiguous launcher exits in {log}")
                found = int(match[1]), suffix.end()
                continue
        if len(fragments) < 4:
            fragments.append(prefix[1].decode())
    if found and (interrupted != 1 or re.search(finished, data)):
        raise TimeoutError(f"ambiguous launcher exits in {log}")
    if found is None and fragments:
        raise TimeoutError(f"missing launcher status, incomplete or unrelated LXE exits "
                           f"at tid={', '.join(fragments)} in {log}")
    return found


def check_prior_exit(data, finished, log):
    """A later intact exit cannot disambiguate a torn one for this launcher."""
    match = re.search(finished, data)
    if not match:
        return
    tid = re.search(rb"tid=(\d+) ", match[0])[1]
    for prefix in _INTERRUPTED.finditer(data, 0, match.start()):
        if prefix[1] == tid:
            raise TimeoutError(f"ambiguous launcher exits in {log}")


# Terminal executes these itself, without a child exit. A typed control
# block, on the other hand, runs as one sh -c (libshellcommon/typed.rs).
_BUILTINS = frozenset("""
    help echo clear true false uname cd pwd set export unset shift alias
    unalias eval source . jobs profile theme opacity bg
""".split())
_BLOCKS = {"for", "while", "until", "if", "case"}


# Match quoted parts and redirections before looking for actual separators.
# shlex with punctuation_chars alone also splits 2>&1 and x="a&b".
_PARTS = re.compile(r"""\\.|'[^']*'|"(?:\\.|[^"\\])*"|(>&[12]|&>|[<>])|(&&|\|\||[;&|])""")


def launcher(command):
    """Return the line to submit and the program whose exit reports its status."""
    stages = []
    start, end = 0, len(command)
    for part in _PARTS.finditer(command):
        if part[1]:
            end = min(end, part.start())  # Redirects can touch the program name.
            continue
        if not part[2]:
            continue
        if part[2] == "&":
            if stages or command[part.end():].strip():
                raise ValueError("ambiguous background command: submit each command separately")
            end = min(end, part.start())  # A lone background program has its own TID.
            break
        stages.append(command[start:min(end, part.start())])
        start, end = part.end(), len(command)
    stages.append(command[start:end])
    names = [shlex.split(stage)[0] for stage in stages if stage.strip()]
    if not names:
        raise ValueError("missing launch command")
    name = names[0]
    if name in _BLOCKS:
        return command, "sh"
    if len(stages) > 1:
        # A shell stage could be mistaken for our status reporter. Wrapping
        # the chain in another shell would lose Terminal's cd and exports.
        for stage in names:
            program = stage.lower().rsplit("/", 1)[-1]
            if program == "sh" or program.endswith(".sh") or stage in _BLOCKS:
                raise ValueError("ambiguous shell chain: submit each command separately")
    elif name not in _BUILTINS and not re.match(r"^[A-Za-z_]\w*=", name):
        return command, executable(name)
    # Terminal keeps the changed directory or environment, handles skipped
    # stages and forwards its final status through an observable child.
    return command + '; /System/bin/sh -c "exit $?"', "/System/bin/sh"


def executable(name):
    if name.endswith(".sh"):
        name = "sh"
    elif name.lower().endswith(".exe"):
        name = "wxe"
    return name


def launches(name):
    """Match the executable, not an arbitrary spawn from another application."""
    path = re.escape(name.encode())
    if not name.startswith("/"):
        path = rb"(?:[^'\r\n]*/)?" + re.escape(name.removeprefix("./").encode())
    return re.compile(rb"\bspawn: '(?i:" + path + rb")' -> T([1-9]\d*) ")


def bound_exit(data, spawn, finished, log, *, recover=False):
    """Only pair a launcher with a later exit of that TID and this shell."""
    for start in spawn.finditer(data):
        exact = finished.replace(rb"tid=\d+ ", b"tid=" + start[1] + b" ")
        if b"tid=" + start[1] + b" " not in exact:
            continue
        found = re.compile(exact).search(data, start.end())
        if found:
            check_prior_exit(data, exact, log)
            return int(found[1]), found.end(), start.start()
        if recover:
            match = interrupted_exit(data[start.end():], exact, log, start[1])
            if match:
                status, end = match
                return status, start.end() + end, start.start()
    return None
