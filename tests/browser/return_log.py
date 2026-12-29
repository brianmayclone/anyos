"""Check serial evidence from the single-tab synthetic callback fixtures."""
import re
from urllib.parse import unquote_to_bytes

MARKER = "SampleReturn2523"
CALLBACK_STATUSES = (200,) * 9 + (503, 200, 200)
RETRY_STATUSES = (200, 503, 503, 200, 503, 200, 502, 200, 404, 200, 503)

# The network worker follows redirects. Only the final response for each
# top-level navigation appears in the UI's completion log.
PREFIX = rb"^\[surf \+\d+ms @\d+ms\] \[surf\] "
START = re.compile(PREFIX + rb"starting\.\.\.\r?$", re.MULTILINE)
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
