# WXE Installer inventory

The Win64 runtime provides read-only Windows Installer queries. The inventory
records local file components. Package execution, feature installation,
registry key paths, repairs and remote sources remain unsupported.
A missing inventory represents an empty installation. A malformed inventory
reports an error.

| Entry point | Ordinal | Coverage |
| --- | ---: | --- |
| `MsiEnumProductsW` | 45 | Enumerate distinct registered product GUIDs |
| `MsiEnumComponentQualifiersW` | 39 | Enumerate qualifiers and application data for a published group |
| `MsiGetComponentPathW` | 173 | Resolve the registered product and component and check its key path |
| `MsiProvideQualifiedComponentExW` | 203 | Query existing components in existing, no-detection and no-source-resolution modes |

The inventory file is `C:\Windows\Installer\wxe-components.tsv` within the
WXE drive. It contains UTF-16LE text with a byte order mark, up to 1 MiB or
4096 rows. Each row has six tab-separated fields in this order.

1. Braced product GUID
2. Braced component GUID
3. Absolute file path on drive C
4. Published component group GUID
5. Qualifier
6. Application data

Sort by product GUID ignoring ASCII case. Leave fields four through six
empty for components without a published qualifier. A row registers a
component. The key path must also exist for an existing-file query to
succeed. Removing the key file changes the component's state to absent.

The compatibility suite builds `tests/compat/windows_msi.c` into the x64
`hello.exe` fixture. Run it in the suite's disposable guest with a fresh
WXE drive. It checks sparse ordinal lookup and an empty catalog, creates
a small payload and its registration with exclusive file creation, checks
UTF-16 lengths and invalid parameters, then removes the payload and index.
It also exercises a corrupt index. An existing inventory is never replaced.
