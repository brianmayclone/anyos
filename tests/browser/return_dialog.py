# SPDX-License-Identifier: MIT
"""In-memory system-side model for the synthetic app return tests.

Dialogs share an installation catalog across logins. The fixture supplies
verified installations and non-reused instance IDs. No OS identity, IPC,
browser integration, program launch or persistent storage is implemented.
"""
from dataclasses import dataclass, field
from itertools import count
from weakref import WeakSet


@dataclass(frozen=True)
class Session:
    uid: int
    generation: int


@dataclass(frozen=True)
class Install:
    package: str
    app: str
    generation: str
    label: str
    target: str


@dataclass(frozen=True)
class RecipientRow:
    label: str
    package: str
    app: str

    @classmethod
    def from_install(cls, item):
        return cls(item.label, item.package, item.app)


class Picker:
    """One user decision over the installations shown when the picker opened."""

    def __init__(self, dialog, target):
        self._dialog = dialog
        self._target = target
        self._shown = dialog.choices(target)

    @property
    def rows(self):
        if self._dialog._session is None:
            return ()
        return tuple(RecipientRow.from_install(item) for item in self._shown)

    def decide(self, index, approved):
        shown, self._shown = self._shown, ()
        if type(index) is not int or not 0 <= index < len(shown):
            return None
        return self._dialog.confirm(shown[index], self._target, approved)


@dataclass
class _Operation:
    install: Install
    instance: int | None
    deadline: int
    phase: str = "confirmed"
    data: bytes = field(default=b"", repr=False)


class _Login:
    """One running instance per app. Each browser retains its own operations."""

    def __init__(self):
        self.running: dict[str, tuple[Install, int]] = {}
        self.dialogs = WeakSet()

    def starting(self, install, caller):
        for dialog in self.dialogs:
            if dialog is not caller:  # _current already checked its clock.
                dialog.expire()
            if any(op.phase == "starting" and op.install == install
                   for op in dialog._pending.values()):
                return True
        return False


class Installations:
    """Shared installer facts, independent of user and browser lifetimes."""

    def __init__(self):
        self.installed: dict[str, Install] = {}
        self._logins: dict[Session, _Login] = {}
        self._blocked: set[str] = set()
        self._retired: set[tuple[str, str]] = set()

    def block_package(self, package):
        """Before replacing any files, revoke all choices for this package."""
        self._blocked.add(package)
        for login in self._logins.values():
            for dialog in login.dialogs:
                dialog.revoke(package)
        for item in self.installed.values():
            if item.package == package:
                self._retired.add((package, item.generation))

    def remove_package(self, package):
        """Release app IDs only after the installer saved the removal."""
        if not package or package not in self._blocked:
            return False
        self.installed = {app: item for app, item in self.installed.items()
                          if item.package != package}
        self._blocked.remove(package)
        return True

    def publish_install(self, package, generation, targets):
        """The installer calls this only after saving and verifying all targets."""
        if (not package or package not in self._blocked
                or not isinstance(generation, str) or not generation
                or (package, generation) in self._retired):
            return False
        updated = {app: item for app, item in self.installed.items()
                   if item.package != package}
        for app, label, target in targets:
            if not all((app, label, target)) or app in updated:
                return False
            updated[app] = Install(package, app, generation, label, target)
        self.installed = updated
        self._blocked.remove(package)
        return True

    def choices(self, target):
        """Show only currently verified recipients for this exact destination."""
        return tuple(item for app, item in self.installed.items()
                     if item.package not in self._blocked
                     and item.app == app and item.target == target
                     and all((item.package, app, item.generation, item.label, target)))


class Dialog:
    _numbers = count(1)

    def __init__(self, session: Session, browser: int, *, catalog: Installations, lifetime: int, clock):
        if session.uid < 0 or session.generation <= 0 or browser <= 0:
            raise ValueError("missing login or browser")
        if lifetime <= 0:
            raise ValueError("expected a positive lifetime in monotonic ticks")
        self._clock = clock
        self._lifetime = lifetime
        self._session = session
        self._browser = browser
        self.catalog = catalog
        self._login = catalog._logins.setdefault(session, _Login())
        self._login.dialogs.add(self)
        self.running = self._login.running
        self._pending: dict[int, _Operation] = {}

    def revoke(self, package):
        for op, pending in list(self._pending.items()):
            if pending.install.package == package:
                self.cancel(op)

    def choices(self, target):
        return self.catalog.choices(target) if self._session else ()

    def picker(self, target):
        return Picker(self, target)

    def bindings(self):
        """Test observer snapshot. Deliberately omit the return bytes."""
        return {op: (pending.install, pending.instance)
                for op, pending in self._pending.items()}

    def confirm(self, install, target, approved):
        """Confirm the exact installation shown in the dialog."""
        if approved is not True or install not in self.choices(target):
            return None
        live = self.running.get(install.app)
        if live and (live[0] != install or live[1] <= 0):
            return None
        op = next(self._numbers)
        self._pending[op] = _Operation(
            install, live[1] if live else None, self._clock() + self._lifetime
        )
        return op

    def expire(self):
        """Drop expired operations even if no further messages arrive."""
        now = self._clock()
        expired = [op for op, item in self._pending.items() if now >= item.deadline]
        for op in expired:
            self.cancel(op)
        return len(expired)

    def _current(self, op, phase):
        self.expire()
        pending = self._pending.get(op)
        if not pending or pending.phase != phase:
            return None
        item = pending.install
        expected = (item, pending.instance) if pending.instance else None
        if item not in self.choices(item.target) or self.running.get(item.app) != expected:
            self.cancel(op)
            return None
        return pending

    def complete(self, browser, op, target, data):
        if browser != self._browser:
            return None
        pending = self._current(op, "confirmed")
        if not pending:
            return None
        if pending.install.target != target or not isinstance(data, bytes):
            self.cancel(op)
            return None
        if pending.instance is None and self._login.starting(pending.install, self):
            self.cancel(op)
            return None
        pending.data = data
        pending.phase = "bound" if pending.instance else "starting"
        return ("activate" if pending.instance else "start", pending.install)

    def started(self, op, instance):
        """Only the trusted launcher reports the instance it actually created."""
        pending = self._current(op, "starting")
        if not pending:
            return False
        if instance <= 0 or any(i == instance for _, i in self.running.values()):
            self.cancel(op)
            return False
        self.running[pending.install.app] = (pending.install, instance)
        pending.instance = instance
        pending.phase = "bound"
        return True

    def ready(self, op, instance):
        pending = self._current(op, "bound")
        if not pending or pending.instance != instance:
            return False
        pending.phase = "ready"
        return True

    def take(self, op, instance):
        pending = self._current(op, "ready")
        if not pending or pending.instance != instance:
            return None
        return self._pending.pop(op).data

    def cancel(self, op):
        self._pending.pop(op, None)

    def logout(self):
        if self._session is None:
            return
        login = self.catalog._logins.pop(self._session)
        login.running.clear()
        for dialog in login.dialogs:
            dialog._pending.clear()
            dialog._session = None
        login.dialogs.clear()
