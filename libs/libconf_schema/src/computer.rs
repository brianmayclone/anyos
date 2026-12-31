//! The name of the computer. init gives it to the kernel at every start.
use crate::{default_string, manifest, RegistryManifest, RegistryScope, ServiceSchema};

pub const NAME: &str = "name";

pub fn schema(client: &str) -> ServiceSchema<'_> {
    const COMPUTER: RegistryManifest<'static> =
        manifest("computer", RegistryScope::System, 1, &[], &[default_string(NAME, "anyOS")], &[]);
    ServiceSchema::new(client, &COMPUTER)
}

include!("computer_name.rs");
