// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

pub mod akm;
pub mod cipher;
pub(crate) mod pmkid;
pub mod rsne;
pub mod suite_selector;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid PMKID length; expected 16 bytes but received {}", _0)]
    InvalidPmkidLength(usize),
}
