"""Diagnose interrupted LXE status records without guessing a process result."""
import re

# Only strip a whole, independently recognizable line. A second timestamp
# inside it can mean that the first writer lost bytes before the newline.
_COMMIT = re.compile(
    rb"\[\d+\] \[exfat-commit\] path=/[^\r\n\[\]]+ size=\d+ "
    rb"entry_dirty=(?:true|false) durable=(?:true|false)\r?\n"
)
_INTERRUPTED = re.compile(rb"lxe exit: tid=(\d+) [a-z0-9_= ]{0,80}(?=\[\d+\] )")
_TAIL = re.compile(rb"[a-z0-9_= ]{1,100}\r?\n")


def interrupted_exit(data, finished, log):
    """Return (status, raw end offset) for one intact, interrupted exit."""
    record = re.compile(finished + rb"waiter=\d+ children_killed=\d+\r?\n")
    found = None
    interrupted = 0
    fragments = []
    for prefix in _INTERRUPTED.finditer(data):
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
    parent = re.search(rb"parent=(\d+) ", match[0])[1]
    for prefix in _INTERRUPTED.finditer(data, 0, match.start()):
        if prefix[1] == tid or b"parent=" + parent + b" " in prefix[0]:
            raise TimeoutError(f"ambiguous launcher exits in {log}")
