# SPDX-License-Identifier: MIT
"""Serial host model of installation changes, with no live package or IPC calls.

The fixture supplies verified targets and simulates atomic persistent snapshots.
Only a committed installation can be restored. Generation numbers distinguish
replacements and confer no authority.
"""
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Package:
    name: str
    version: str
    path: str
    targets: tuple[tuple[str, str, str], ...]


@dataclass
class State:
    serial: int = 0
    committed: dict[str, tuple[str, Package]] = field(default_factory=dict)
    blocked: set[str] = field(default_factory=set)


class Installer:
    def __init__(self, catalog, state):
        self.catalog = catalog
        self.state = state

    def restore(self, package, verified):
        """Load once into a fresh catalog. Logins reuse that shared catalog."""
        if any(item.package == package for item in self.catalog.installed.values()):
            raise ValueError('package already loaded')
        row = self.state.committed.get(package)
        self.catalog.block_package(package)
        if (package in self.state.blocked or not row or row[1] != verified
                or verified.name != package or not verified.path
                or not isinstance(row[0], str) or not row[0].isascii()
                or not row[0].isdecimal() or row[0].startswith('0')
                or len(row[0]) > len(str(self.state.serial))
                or int(row[0]) > self.state.serial):
            return False
        return self.catalog.publish_install(package, row[0], verified.targets)

    def change(self, name, replace, save, verify, *, prepare=True):
        """An empty resolver plan has no callbacks. Removal returns no package."""
        if replace is None:
            return 'unchanged'
        if not prepare:
            return 'aborted'
        self.state.blocked.add(name)
        self.catalog.block_package(name)
        package = replace()
        if not save(package):
            return 'blocked'
        if package is None:
            if not self.catalog.remove_package(name):
                return 'blocked'
            self.state.committed.pop(name, None)
            self.state.blocked.remove(name)
            return 'removed'
        if package.name != name or not package.path or package != verify():
            return 'blocked'
        # A failed uninstall still owns its IDs, including on cold start
        # when the blocked package is absent from the live catalog.
        ids = {app for app, _, _ in package.targets}
        if any(app in ids for owner, (_, installed) in self.state.committed.items()
               if owner != name for app, _, _ in installed.targets):
            return 'blocked'
        self.state.serial += 1
        generation = str(self.state.serial)
        # Package data has been saved. Only promote the ID reservation after
        # the catalog accepts the entire target set. In this serial model no
        # other operation can observe the two assignments separately.
        if not self.catalog.publish_install(name, generation, package.targets):
            return 'blocked'
        self.state.committed[name] = (generation, package)
        self.state.blocked.remove(name)
        return 'installed'
