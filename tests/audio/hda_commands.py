# SPDX-License-Identifier: MIT
"""Observe the synchronous rings of the QEMU single-codec HDA fixture."""
import re

HEX = r"(0x[0-9a-fA-F]+)"
REGISTER = re.compile(r"(write CORBWP|write RIRBCTL|read +RIRBWP|write RIRBSTS) *: " + HEX)
VERB = re.compile(r"\[rp " + HEX + r"\] verb " + HEX)
REPLY = re.compile(r"\[wp " + HEX + r"\] response " + HEX + ", extra " + HEX)


def check_power(lines, *, queried):
    """After ring validation, check the single-codec fixture's power verbs.

    The controller may post the reply even when the fault-injection kernel
    deliberately leaves it unread. Check that reply independently of the
    guest's own log. This fixture advertises no group power states.
    """
    pending = None
    replies = 0
    for line in lines:
        verb = VERB.search(line)
        if verb:
            if pending is not None:
                raise ValueError("missing power reply before next verb")
            value = int(verb[2], 16)
            if value == 0x001f000f:
                pending = int(verb[1], 16)
            if (value >> 8) & 0xfff == 0x705 and value & 0xff:
                raise ValueError(f"unexpected power request {value:#010x}")
        elif pending is not None and "[wp " in line:
            reply = REPLY.search(line)
            if not reply or tuple(int(x, 16) for x in reply.groups()) != (pending, 0, 0):
                raise ValueError("unexpected power reply")
            replies += 1
            pending = None
    if pending is not None or replies != int(queried):
        raise ValueError("wrong number of power exchanges")


def completed(lines, *, stream=4):
    """Count complete command exchanges and verbs after the selected stream stops.

    The guest uses 256 entries and one solicited reply per command. A status
    clear is evidence of consumption here, not of ring DMA being disabled.
    """
    step = -1
    count = 0
    tail = None
    for line in lines:
        if f"st #{stream}: stop " in line:
            tail = []
        reg = REGISTER.search(line)
        if reg and reg[1] == "write RIRBCTL":
            if int(reg[2], 16) == 3 and step == -1:
                step = 0
            elif step >= 0:
                raise ValueError("unexpected response ring restart")
            continue
        if step < 0:
            continue
        index = (count + 1) % 256
        if reg:
            op, value = reg[1], int(reg[2], 16)
            if step == 0 and op == "write CORBWP" and value == index:
                step = 1
            elif step == 3 and op.endswith("RIRBWP") and value == index:
                step = 4
            elif step == 4 and op == "write RIRBSTS" and value == 5:
                count += 1
                step = 0
            else:
                raise ValueError(f"unexpected {op} at command {count + 1}")
        elif "[rp " in line:
            verb = VERB.search(line)
            if step != 1 or not verb or int(verb[1], 16) != index or int(verb[2], 16) >> 28:
                raise ValueError("unexpected command or codec")
            if tail is not None:
                tail.append(int(verb[2], 16))
            step = 2
        elif "[wp " in line:
            reply = REPLY.search(line)
            if step != 2 or not reply or int(reply[1], 16) != index or int(reply[3], 16):
                raise ValueError("unexpected response or codec")
            step = 3
    if not count or step:
        raise ValueError("empty or incomplete HDA exchange")
    return count, tail or []


def recovered(lines, *, stream=4):
    """Check a fixture kernel that returns None after submitting GET_PARAM 0x0f.

    QEMU has already put the reply on the ring. Require a confirmed link
    reset before any other command and a fresh enumeration from slot one.
    """
    starts = [i for i, line in enumerate(lines) if "verb 0x001f000f" in line]
    if len(starts) != 1:
        raise ValueError("expected exactly one power query")
    query, = starts
    start = max(i for i in range(query) if "write CORBWP" in lines[i])
    before, _ = completed(lines[:start])
    slot = (before + 1) % 256
    events = []
    for i in range(start, len(lines)):
        line = lines[i]
        reg = REGISTER.search(line)
        if reg and reg[1] == "write RIRBCTL" and int(reg[2], 16) == 3:
            break
        if "[rp " in line or "[wp " in line:
            match = VERB.search(line) or REPLY.search(line)
            if not match:
                raise ValueError("broken ring entry")
            events.append(tuple(int(v, 16) for v in match.groups()))
        elif reg or "GCTL " in line or "CORBCTL" in line or "RIRBCTL" in line:
            match = reg or re.search(r"(read +GCTL|write GCTL|write CORBCTL|read +CORBCTL|read +RIRBCTL) *: " + HEX, line)
            if not match:
                raise ValueError("broken controller trace")
            events.append((" ".join(match[1].split()), int(match[2], 16)))
    else:
        raise ValueError("missing response ring restart")
    if events[:5] != [("write CORBWP", slot), (slot, 0x001f000f), (slot, 0, 0),
                      ("write CORBCTL", 0), ("write RIRBCTL", 0)]:
        raise ValueError("unexpected command or ring stop sequence")
    pos = 5
    for _ in range(1000):
        pair = events[pos:pos + 2]
        if [event[0] for event in pair] != ["read CORBCTL", "read RIRBCTL"]:
            raise ValueError("missing ring stop readback")
        pos += 2
        if not (pair[0][1] | pair[1][1]) & 2:
            break
    else:
        raise ValueError("ring stop timed out")
    if events[pos:] != [("write RIRBSTS", 5), ("write GCTL", 0), ("read GCTL", 0),
                        ("write GCTL", 1), ("read GCTL", 1), ("write CORBCTL", 0),
                        ("write CORBWP", 0), ("write CORBCTL", 2), ("write RIRBCTL", 0)]:
        raise ValueError("unexpected power query recovery")
    after, tail = completed(lines[i:], stream=stream)
    first = next(VERB.search(line) for line in lines[i:] if "[rp " in line)
    if int(first[2], 16) != 0x000f0000:
        raise ValueError("missing codec rediscovery")
    return before + after, tail
