# confd — Central Configuration Registry

`confd` is the central configuration daemon for anyOS. It is started directly
by the kernel, immediately after `amid`, and before the compositor or text-mode
stack. That makes it available to both early-boot services and user-space apps
without routing configuration through `init` or loose files in `/System/etc`.

## Design Goals

- Registry-like, but not chaotic
- Strong separation between machine-wide and per-user settings
- Auditable writes
- Watchable keys and folders
- Predictable namespace ownership
- Migration path away from ad-hoc config files

## Hives

`confd` deliberately exposes only two first-class hives:

- `system/<path>`
- `user/<path>` — resolved by `confd` against the caller's `uid`

Internally, user paths are canonicalized as `user/<uid>/<path>`, so each user
gets an isolated virtual tree while clients still program against a clean
two-scope API.

Examples:

- `system/network/interfaces/default`
- `system/services/networkd/policy`
- `user/shell/theme`
- `user/apps/finder/sidebar_width`

## System MCP

The [application registry](mcp-registry.md) uses versioned system manifests
at `system/mcp/providers/<app>`. Only the system installer or a system
service writes these records. The local model preference lives separately
at `user/mcp/model/enabled` and defaults to true.

## Current Protocol Surface

The daemon currently supports:

- `HELLO`
- `PING`
- `REGISTER`
- `MKDIR`
- `SET`
- `SETALL`: several values of one hive, all or none, with one write to the disk
- `GET`
- `DEL`
- `LIST`
- `WATCH`
- `UNWATCH`
- `REFRESH`: read the [file types](file-types.md) of an application again

Transport is named-pipe request/reply with a per-client reply pipe:

- request pipe: `confd`
- reply pipe: `confd-<tid>`

## Persistence Model

`confd` persists into `/System/sysdb/config.db` via `libdb`.

After a power failure, the last change is there completely or not at all, see
the journal of `libdb`. If the file is damaged nevertheless, `confd` puts it
aside as `config.db.damaged` and starts with `config.db.good`, a copy that it
makes 30 seconds after each start. Without a usable copy it starts with the
default settings. `notifyd` tells the user which of the two happened.

Current tables:

- `registry`
- `audit`
- `schemas`

`registry` stores canonical path, logical path, scope, owner, node kind,
typed value, version, timestamps, and last writer metadata.

`audit` stores append-only write history with:

- sequence number
- actor uid
- actor name
- tid
- action
- scope
- logical path
- status
- detail
- version
- timestamp

`schemas` stores the declared namespace manifests for services and apps:

- scope
- owner uid
- namespace root
- declared schema version
- applied migration version
- manifest payload
- writer metadata
- timestamp

## Programmatic Registration Model

Clients do not rely on loose sysroot templates anymore. Instead, they register
their configuration contract on startup through `libconf`.

The intended pattern is:

1. Embed the manifest in the binary.
2. Connect to `confd` during early startup.
3. Call `register_manifest(...)`.
4. Read effective values back from `confd`.
5. Keep file-based parsing only as a temporary fallback while migrating.

That means the source of truth for defaults and patch steps lives with the
owning binary or bundle resource, not in a disconnected `/System/etc` file.

For common service/app use, anyOS now provides `libconf_schema` as a thin
declarative layer on top of `libconf`. It supplies:

- const-friendly manifest builders
- typed default and migration helpers
- a `ServiceSchema` helper for registration and typed reads

### Manifest Contents

A manifest declares:

- `namespace`
- `scope`
- `schema version`
- directory nodes
- default key/value pairs
- versioned migration steps

`confd` applies it idempotently:

- directories are ensured
- defaults are written only if missing
- migrations are applied once when the registered schema version advances
- a registration that changes nothing is answered without writing to the database or
  to the audit log, so programs can register at every start

### Payload Semantics

Current manifest operations:

- `D` — ensure directory
- `K` — ensure default key if missing
- `M` — apply versioned migration write
- `X` — delete a key or subtree
- `R` — rename a key or subtree
- `C` — copy a key or subtree to carry an older setting over; skipped when the
  namespace is registered for the first time, so new installations keep the defaults

This stays intentionally declarative: safe, deterministic, easy to audit, and
shipped together with the owning binary or bundle resource.

## Compatibility `/etc` View

A virtual `/etc` projection is a good compatibility layer, but it should not be
the source of truth.

Recommended model:

- `confd` remains authoritative
- a synthetic read-only filesystem view is mounted at `/etc`
- legacy readers can still consume generated config files
- writes are rejected at the VFS boundary and must go through `confd`

That gives us Unix-style discoverability without reopening the old problem of
disconnected mutable files in the sysroot.

For anyOS, the best implementation is likely a small pseudo filesystem or
FUSE-like projection that renders selected namespaces from `confd` on demand:

- system services from `system/services/<name>/...`
- user-readable app settings from `user/apps/<app-id>/...`
- optional policy-controlled exports for diagnostics

Important constraint: the compatibility mount should be read-only, generated,
and explicitly scoped. Two-way sync would make schema ownership, audit trails,
and migrations much messier again.

## Current Adopters

The following components already use the embedded registration path:

- `/System/init` for `profile/power` and early `kernel` policy
- `svc`
- `dnsd`
- `networkd`

Each of them:

1. embeds its registry manifest in code,
2. registers it with `confd` during startup,
3. reads effective values from `confd`,
4. uses `/System/etc/...` only as a migration fallback.

## Namespace Conventions

To keep the registry predictable, clients should reserve a clear subtree:

- system daemons: `system/services/<name>/...`
- system components: `system/platform/<component>/...`
- user apps: `user/apps/<bundle-or-app-id>/...`
- shared user features: `user/profile/<feature>/...`

In the current protocol the client passes only the logical namespace root
without the leading hive token because the scope is supplied separately.

Examples:

- `services/networkd`
- `services/dnsd`
- `kernel`
- `apps/finder`
- `profile/shell`

## Kernel Policy Namespace

Kernel-adjacent machine policy is represented in the system-scope `kernel`
namespace, but it is still owned and applied by userspace. `/System/init`
registers this manifest after `confd` is ready, then calls kernel syscalls to
apply the effective values.

Current keys:

| Path | Type | Default | Applied by |
|------|------|---------|------------|
| `system/kernel/swap/enabled` | bool | `true` | `/System/init` |
| `system/kernel/swap/path` | string | `/swap` | `/System/init` |
| `system/kernel/swap/size_mb` | int | `256` | `/System/init` |

The kernel does not read this namespace directly. It only receives explicit
requests such as `SYS_SWAPON` and `SYS_SWAPOFF`.

See [Kernel Configuration](kernel-config.md) for the boot behavior and
responsibility split.

## Binary-Embedded Defaults

The preferred implementation style is:

- Rust constants in code for small manifests
- `include_str!()` or `include_bytes!()` for larger attached resources

Either way, the owning package ships its defaults and migrations together with
the binary. Sysroot files may still exist during the migration window, but they
are fallback input only, not the long-term configuration authority.

## Security Model

Current baseline:

- `system/*` is writable only by `uid 0`
- `user/*` resolves to the caller's own user hive
- reads are scoped by canonical path resolution

This is intentionally simple for v1 and keeps services on the system plane
while applications live on the user plane.

## Why This Is Only “Enterprise Foundation” Today

The current implementation is structured like an enterprise service, but it is
not yet feature-complete enterprise configuration management. The next steps are:

1. Namespace ACLs beyond root-vs-user, for delegated admin and service tenancy.
2. Schema/policy validation per subtree, so services can reject malformed writes.
3. Transaction support for multi-key updates.
4. Audit query/export API for admin tooling and Event Viewer integration.
5. Replication/import/export tooling for backup, imaging, and profile roaming.
6. Change journals and startup replay support for deterministic migrations.
7. Explicit `user@<uid>` admin access for diagnostics and management tools.
8. Conditional patching and validation hooks on top of the richer migration actions.

## Intended Migration Path

1. Keep legacy files in `/System/etc` as boot defaults.
2. Move service-specific parsing into each service's initialization code.
3. On first start, each service imports its legacy file into `confd`.
4. New writes go to `confd` only.
5. Legacy file readers are retired once migration is stable.

That gives anyOS a controlled move from file-centric configuration to a real
central registry without a risky flag day.

## Desktop preferences and login

The compositor records the authenticated account name in the system key
`system/login/state/last_user` before changing its identity. When a personal
administrator exists, a rescue sign-in leaves this key unchanged. On systems
where root is still offered in the picker, its selection is saved as before.
The compositor then reads the selected account's preferences through
`libconf_schema::profile`. The user hive is resolved by ConfD.

| User key | Consumer |
|---|---|
| `profiles/avatar` | Settings and the login picker. The picker explicitly reads the account UID. An empty path restores initials. |
| `profiles/language` | The compositor sets LANG before launching session applications. |
| `profiles/accent` | Settings and LibAnyUI look up the accent by style name. |
| `profiles/wallpaper` | The compositor records the file name only after decoding the image successfully. |
| `profile/dock_settings/config/*` | Position, size, auto-hide and magnification of the dock. |

An older language.conf, current_style or UID entry in /System/users/wallpapers
serves as a migration source if the corresponding key is missing. Profile
files and artwork stay on disk. A per-user custom picture must remain
readable at login. The login screen uses initials when the image disappears.
