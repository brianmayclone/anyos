# WXE Installer inventory

PE32 and PE32+ clients can query the WXE Windows Installer inventory.
It records locally registered file components and patches. A missing inventory represents
an empty installation. A malformed inventory reports a configuration error.

The separate WXE installer for declarative file packages writes a package
receipt for removal. It does not publish component or upgrade registrations
to this inventory. A downloaded MSI, its ProductCode property, or a file
on disk alone does not count as a registered product. Advertised products,
registry key paths, repairs and remote sources remain unsupported.

| Entry point | Ordinal | Coverage |
| --- | ---: | --- |
| `MsiEnumClientsW` | 37 | Enumerate products that register a component |
| `MsiGetProductCodeW` | 66 | Return the first registered client of a component |
| `MsiEnumRelatedProductsW` | 205 | Enumerate distinct products with an explicit matching upgrade code |
| `MsiEnumProductsW` | 45 | Enumerate distinct registered product GUIDs |
| `MsiEnumComponentQualifiersW` | 39 | Enumerate qualifiers and application data for a published group |
| `MsiGetComponentPathW` | 173 | Resolve the registered product and component and check its key path |
| `MsiGetPatchInfoW` | 179 | Query the registered local package path of a patch |
| `MsiProvideQualifiedComponentExW` | 203 | Query existing components in existing, no-detection and no-source-resolution modes |

The inventory file is `C:\Windows\Installer\wxe-components.tsv` within the
WXE drive. It contains UTF-16LE text with a byte order mark, up to 1 MiB or
4096 rows. Each row has six required tab-separated fields
and an optional seventh field.

1. Braced product GUID
2. Braced component GUID
3. Absolute file path on drive C
4. Published component group GUID
5. Qualifier
6. Application data
7. Braced upgrade GUID from the product's UpgradeCode property

Older six-field rows remain readable. An absent or empty seventh field
records no upgrade relationship. All rows for a product must agree on
the upgrade code, ignoring ASCII case. A published component group
identifies a qualifier group and cannot substitute for an upgrade code.
`MsiEnumRelatedProductsW` uses a zero-based product index. It returns
each matching product once and reports `ERROR_NO_MORE_ITEMS` at the end.

Sort by product GUID ignoring ASCII case. Leave fields four through six
empty for components without a published qualifier. A row registers a
component. The key path must also exist for an existing-file query to
succeed. Removing the key file changes the component's state to absent.

Patch registrations use a separate `C:\Windows\Installer\wxe-patches.tsv`
with the same encoding and size limits. Each row contains a patch GUID,
a tab and an absolute local package path on drive C. Sort by patch GUID
ignoring ASCII case. Duplicate codes invalidate the inventory.
`MsiGetPatchInfoW` returns the registered `LocalPackage` path or
`ERROR_UNKNOWN_PRODUCT` for an unregistered patch. This query does
not verify the cached file. WXE has no automatic patch registration yet.

The compatibility suite builds `tests/compat/windows_msi.c` into the x64
`hello.exe` fixture. Run it in the suite's disposable guest with a fresh
WXE drive. It checks sparse ordinal lookup and an empty catalog, creates
a small payload and its registration with exclusive file creation, checks
UTF-16 lengths and invalid parameters, then removes the payload and index.
It also exercises a corrupt index. An existing inventory is never replaced.


Build standalone PE32 and PE32+ inventory probes with
`bash tests/compat/build-pe-msi.sh /tmp/msi32.exe /tmp/msi64.exe`.
Run them sequentially in a disposable WXE drive. They additionally
exercise static ordinals 179 and 205, patch path length queries,
short buffers and invalid upgrade or patch registrations.
