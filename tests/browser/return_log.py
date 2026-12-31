"""Check serial evidence from the single-tab synthetic callback fixtures."""
import re
from urllib.parse import unquote_to_bytes

MARKER = "SampleReturn2523"
CALLBACK_STATUSES = (200,) * 9 + (503, 200, 200)
RETRY_STATUSES = (200, 503, 503, 200, 503, 200, 502, 200, 404, 200, 503)

# The network worker follows redirects. Only the final response for each
# top-level navigation appears in the UI's completion log.
PREFIX = rb"^\[surf \+\d+ms @\d+ms\] \[surf\] "
# The three dots look like an address to the filter for private data.
START = re.compile(PREFIX + rb"(?:starting\.\.\.|\[address\])\r?$", re.MULTILINE)
DONE = re.compile(PREFIX + rb"nav done: tab=(\d+) status=(\d+) bytes=\d+ gen=(\d+)\r?$", re.MULTILINE)


def check_return_log(log, statuses):
    """Require the startup and every expected navigation before checking privacy."""
    starts = list(START.finditer(log))
    done = list(DONE.finditer(log))
    if len(starts) != 1 or not done or done[0].start() < starts[0].end():
        raise AssertionError("Missing or ambiguous Surf startup and navigation evidence")
    if len(done) != len(statuses):
        raise AssertionError("Unexpected number of Surf navigation completions")
    for generation, (event, status) in enumerate(zip(done, statuses), 1):
        if tuple(map(int, event.groups())) != (0, status, generation):
            raise AssertionError(f"Unexpected navigation at step {generation}")
    if MARKER.encode().lower() in unquote_to_bytes(log).lower():
        raise AssertionError("Synthetic callback marker in serial log")


def check_form_log(log):
    """Match each retained phase and traversal to its own failed submission."""
    check_return_log(log, (200, 503, 503, 200, 502, 502, 200))
    done = list(DONE.finditer(log))
    phase = re.compile(PREFIX + rb"state: tab=0 reason=retained_response phase=(\w+) loading=(\w+) ", re.M)
    event = re.compile(rb"\[surf-js\] form-history-event (/\w+)\r?$", re.M)
    if log.count(b"reason=retained_response ") != 2 or log.count(b"form-history-event") != 2:
        raise AssertionError("Missing or repeated form evidence")
    refusal = re.compile(PREFIX + rb"state: tab=0 reason=http_error_view phase=failed loading=false ", re.M)
    for index, path in [(1, b"/first"), (4, b"/second")]:
        control = log[done[index + 1].end():done[index + 2].start()]
        if len(refusal.findall(control)) != 1:
            raise AssertionError("GET retry view missing its failed phase")
        segment = log[done[index].end():done[index + 1].start()]
        state = phase.search(segment)
        if not state or state.groups() != (b"interactive", b"false"):
            raise AssertionError("Retained document not interactive")
        if event.findall(segment[state.end():]) != [path]:
            raise AssertionError("Unexpected history after POST")
