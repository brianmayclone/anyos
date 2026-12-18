//! Built-in, read-only MCP views. These identifiers never come from the client.
//! The catalog is checked against the configured image by bundle_inventory.py.
use crate::{ConfClient, ConfError, ConfValueRef, DefaultEntry, RegistryManifest, RegistryScope};

pub const NAMESPACE: &str = "mcp/providers/bundles";
pub struct Bundle {
    pub id: &'static str,
    pub path: &'static str,
    pub tool: &'static str,
    pub roles: &'static str,
    pub description: &'static str,
}

pub fn catalog() -> impl Iterator<Item = Bundle> {
    include_str!("bundles.tsv").lines().filter_map(|row| {
        let mut f = row.split('\t');
        f.next()?;
        Some(Bundle {
            id: f.next()?,
            path: f.next()?,
            tool: f.next()?,
            roles: f.next()?,
            description: f.next()?,
        })
    })
}

/// A single manifest keeps the boot-time transaction bounded. Administrators
/// may turn off individual views. Upgrades never reset existing values.
pub fn register() -> Result<(u32, u32), ConfError> {
    let entries: alloc::vec::Vec<_> = catalog()
        .map(|b| DefaultEntry {
            path: b.tool,
            value: ConfValueRef::Bool(true),
        })
        .collect();
    ConfClient::connect("svc")?.register_manifest(&RegistryManifest {
        namespace: NAMESPACE,
        scope: RegistryScope::System,
        version: 1,
        directories: &[],
        defaults: &entries,
        migrations: &[],
    })
}
