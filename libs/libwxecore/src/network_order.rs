// SPDX-License-Identifier: MIT
//! The list of network providers in the registry. The layer brings none, see
//! win32/network_places.c, so it starts empty. Programs add themselves to it.
use crate::registry_store as store;

const KEY: &str = "800000026/KSYSTEM/KCurrentControlSet/KControl/KNetworkProvider/KOrder";
const VALUE: &str = "800000026/KSYSTEM/KCurrentControlSet/KControl/KNetworkProvider/KOrder/VProviderOrder";

pub(crate) fn present(drive: &str) -> bool {
    store::exists(drive, VALUE)
}

pub(crate) fn seed(drive: &str) -> bool {
    // REG_SZ and an empty text
    present(drive) || store::create(drive, KEY) && store::write(drive, VALUE, &[1, 0, 0, 0, 0, 0])
}
