"""Acceptance cases for a future guest adapter. Only synthetic identifiers enter the trace."""
from dataclasses import dataclass


@dataclass(frozen=True)
class Observation:
    # Browser, session, launcher, then the two independent test applications.
    navigation: str = "none"
    choice: str = "none"
    outcome: str = "none"
    launches: tuple[str, ...] = ()
    ready: tuple[str, ...] = ()
    receipts_a: tuple[str, ...] = ()
    receipts_b: tuple[str, ...] = ()
    # Independent ordered observations. Instance labels follow actual lifetimes.
    timeline: tuple[str, ...] = ()


@dataclass(frozen=True)
class Step:
    action: str
    expected: Observation = Observation()


# A and B advertise the same scheme. A is running, B is cold. Operations
# 1 and 2 originate in tabs T1 and T2. T3 has no return operation.
# "return 1 T2" presents operation 1's reference from T2. The browser
# never infers which operation owns a value by inspecting its contents.
A = Step("choose A T1", Observation(choice="A", timeline=("bound A1",)))
B = Step("choose B T2", Observation(choice="B"))
REFUSED = Observation(navigation="refused")
RETURN_A = Step("return 1 T1", Observation(
    "submitted", outcome="acknowledged", launches=("activate A",), ready=("A",),
    receipts_a=("match 1",), timeline=("ready A1", "received A1")))
RETURN_B = Step("return 2 T2", Observation(
    "submitted", outcome="acknowledged", launches=("start B",), ready=("B",),
    receipts_b=("match 2",), timeline=("started B1", "ready B1", "received B1")))

CASES = {
    "parallel": (
        A, B,
        Step("return 1 T2", REFUSED),
        Step("return 2 T1", REFUSED),
        RETURN_B, RETURN_A,
        Step("return 2 T2", REFUSED),
        Step("return 1 T1", REFUSED),
    ),
    "unrelated": (
        A, Step("open T3"), Step("reload T3"),
        Step("return 1 T3", REFUSED), RETURN_A,
    ),
    "shifted": (
        Step("open preceding tab"), A, Step("hold redirect 1 T1"),
        Step("close preceding tab"), RETURN_A,
    ),
    "superseded": (A, Step("hold redirect 1 T1"), Step("replace navigation T1"), Step("return 1 T1", REFUSED)),
    "cancel": (A, Step("cancel 1"), Step("return 1 T1", REFUSED)),
    "expire": (A, Step("expire 1"), Step("return 1 T1", REFUSED)),
    "uninstall": (A, Step("uninstall A"), Step("return 1 T1", Observation("submitted", outcome="refused"))),
    "lost acknowledgement": (
        A, Step("drop reply after A receives"),
        Step("return 1 T1", Observation("submitted", outcome="unknown",
                                       launches=("activate A",), ready=("A",), receipts_a=("match 1",),
                                       timeline=("ready A1", "received A1"))),
        Step("return 1 T1", REFUSED),
    ),
    "reinstall": (
        A, Step("uninstall A"), Step("install A same ID and path"),
        Step("return 1 T1", Observation("submitted", outcome="refused")),
    ),
    "logout": (A, B, Step("end session"), Step("return 1 T1", REFUSED), Step("return 2 T2", REFUSED)),
    "exit before ready": (
        B, Step("stop B after start before ready"),
        Step("return 2 T2", Observation("submitted", outcome="failed", launches=("start B",),
                                       timeline=("started B1", "exited B1"))),
        Step("return 2 T2", REFUSED),
    ),
    "replacement instance": (
        A, Step("stop A", Observation(timeline=("exited A1",))),
        Step("restart A same installation", Observation(launches=("start A",), timeline=("started A2",))),
        Step("return 1 T1", Observation("submitted", outcome="refused")),
        Step("return 1 T1", REFUSED),
    ),
    "launch failure": (
        B, Step("fail next start B"),
        Step("return 2 T2", Observation("submitted", outcome="failed", launches=("failed B",))),
        Step("return 2 T2", REFUSED),
    ),
}


def check_case(name, observed):
    """Compare one observation per action plus a final drain after the last action."""
    steps = (*CASES[name], Step("drain"))
    if len(observed) != len(steps):
        raise AssertionError(f"{name}: incomplete or extra observations")
    for index, (step, actual) in enumerate(zip(steps, observed), 1):
        if not isinstance(actual, Observation):
            raise AssertionError(f"{name} step {index}: missing observation")
        for field in Observation.__dataclass_fields__:
            if getattr(actual, field) != getattr(step.expected, field):
                # Never echo data supplied by a guest.
                raise AssertionError(f"{name} step {index} ({step.action}): {field}")
