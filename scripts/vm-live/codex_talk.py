"""The transcripts of Codex sessions, read like those of Claude Code in chat.py.

Codex writes one file for each thread below ~/.codex/sessions/YEAR/MONTH/DAY and the
names of the threads into session_index.jsonl. Nothing here changes them.
"""
import hashlib
import json
from pathlib import Path

HOME = Path.home() / ".codex"
MARK = "[anyOS team]"  # scripts/team/team.py: from a colleague, not from the owner


def transcripts(home=HOME):
    return home.glob("sessions/*/*/*/rollout-*.jsonl")


def thread(path):
    """The id of the thread is the end of the file name."""
    return path.stem[-36:]


def names(home=HOME):
    found = {}
    try:
        lines = (home / "session_index.jsonl").read_text().splitlines()
    except OSError:
        return found
    for line in lines:
        try:
            entry = json.loads(line)
            found[entry["id"]] = entry["thread_name"]
        except (ValueError, KeyError):
            continue
    return found


def wanted(line):
    """Most lines are large and hold nothing for the chat."""
    head = line[:600]
    return b'"role":"assistant"' in head or b'"task_complete"' in head or b'"item_completed"' in head and b'"UserMessage"' in head \
        or b"call_output" in head and b'"input_image"' in line


def entry(chat, session, at, entry, time_of, question_in):
    """Messages and pictures of one line"""
    values = entry.get("payload") or {}
    kind, when = values.get("type"), time_of(entry["timestamp"])
    session.last = session.last or when
    if kind == "item_completed":
        text = "".join(part.get("text", "") for part in values["item"].get("content", []))
        if values["item"]["type"] == "UserMessage" and not text.startswith((MARK, "<")):
            session.question = None
    elif kind == "message" and values.get("role") == "assistant":
        text = chat.clean("".join(part.get("text", "") for part in values["content"]).strip())
        if text:
            session.heard(text, when)
            yield dict(agent=session.id, time=when, text=text)
    elif kind == "task_complete":
        asked = question_in(values.get("last_agent_message") or "")
        if asked:
            key = hashlib.sha256(f"{session.id}/{values['turn_id']}".encode()).hexdigest()[:20]
            session.question = dict(id=key, agent=session.id, time=when, text=chat.clean(asked))
    elif isinstance(values.get("output"), list):
        for number, part in enumerate(values["output"]):
            url = part.get("image_url") if part.get("type") == "input_image" else None
            if isinstance(url, str) and url.startswith("data:image/"):
                key = hashlib.sha256(f"{session.id}/{values['call_id']}/{number}".encode()).hexdigest()[:20]
                shown = chat.shows(key, session, at, values["call_id"], number, url.partition(",")[2], when, "")
                if shown:
                    yield shown


def picture(entry, number):
    """(base64, content type)"""
    head, _, data = entry["payload"]["output"][number]["image_url"].partition(",")
    return data, head.removeprefix("data:").partition(";")[0]
