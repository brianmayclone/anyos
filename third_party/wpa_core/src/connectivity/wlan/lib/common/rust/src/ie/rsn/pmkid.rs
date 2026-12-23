// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::Error;

pub type Pmkid = [u8; 16];

pub fn new(pmkid: &[u8]) -> Result<&Pmkid, Error> {
    pmkid.try_into().map_err(|_| Error::InvalidPmkidLength(pmkid.len()))
}
