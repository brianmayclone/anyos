"""A picture for every session, also while it has no virtual machine.

It is the last picture of its desktop, or a newer one that the session looked at.
Nothing here asks a virtual machine for a picture.
"""
import hashlib
import re
import time

PAUSE = 5  # seconds between two copies of the picture of a running desktop
QUIET = 86400  # seconds after which a session is not listed any more
OTHER = {"master": "drivers"}  # another name that a session gives its desktops


class Resting:
    def __init__(self, chat):
        self.chat = chat
        self.kept = {}  # group of a desktop: (time, bytes, content type)
        self.shown = {}  # id of a card: the picture it names

    def keep(self, items, root):
        for item in items:
            if not item["running"] or not item["frame"]:
                continue
            taken, group = time.time() - item["age"], item["group"].lower()
            if taken < self.kept.get(group, (0,))[0] + PAUSE:
                continue
            frame = root / item["frame"].partition("?")[0].partition("/")[2]
            try:
                self.kept[group] = (taken, frame.read_bytes(), "image/jpeg" if frame.suffix == ".jpg" else "image/png")
            except OSError:
                continue  # just ended

    def cards(self, items):
        """One for each session without a running desktop"""
        busy = {item["group"].lower() for item in items if item["running"]}
        newest = {}
        for path, session in list(self.chat.sessions.items()):
            if session.team == "codex" and not session.name.startswith("Codex "):
                continue  # not one of the team
            if time.time() - session.last < QUIET and session.last > newest.get(session.place, (0,))[0]:
                newest[session.place] = session.last, session
        looked = self.chat.looked_at()
        cards, now = [], time.time()
        for folder, (_, session) in newest.items():
            name = re.sub(r"^anyOS\s+(?=.)", "", self.chat.clean(session.name), flags=re.I)
            # Desktops are named after the session or after its folder.
            groups = {name.lower(), folder.rpartition("-anyos-")[2].lower()}
            groups |= {OTHER[group] for group in groups if group in OTHER}
            # A visit of Remote Driver Assistance has its own tab.
            if groups & busy or name.startswith("Ticket "):
                continue
            key = hashlib.sha256(folder.encode()).hexdigest()[:20]
            found = [self.kept[group] for group in groups if group in self.kept]
            if session.id in looked:
                found.append(looked[session.id])
            best = max(found, key=lambda picture: picture[0], default=None)
            self.shown[key] = best
            cards.append(dict(id=key, name=name, group="", uptime=0, running=False, live=False, resting=True,
                              age=max(0, now - best[0]) if best else None,
                              frame=f"resting/{key}?v={int(best[0] * 1000)}" if best else None))
        return sorted(cards, key=lambda card: card["name"].lower())

    def picture(self, key):
        """(bytes, content type) or None"""
        best = self.shown.get(key)
        if not best:
            return None
        return best[1:] if len(best) == 3 else self.chat.picture(best[1], small=True)
