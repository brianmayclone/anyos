// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::organization::Oui;
use arrayvec::ArrayVec;
use nom::bytes::complete::take;
use nom::error::{Error, ErrorKind};
use nom::number::complete::le_u16;
use nom::{IResult, Parser};

pub const OUI: Oui = Oui::DOT11;

pub trait Factory {
    type Suite;

    fn new(oui: Oui, suite_type: u8) -> Self::Suite;
}

// Both RSNE and WPA IEs use the same length-prefixed list of selectors.
// Bound the count before parsing entries. nom's length_count allocates a Vec.
pub const MAX_SUITES: usize = 16;
pub type SuiteList<T> = ArrayVec<T, MAX_SUITES>;

pub fn read_suite_selector<T>(input: &[u8]) -> IResult<&[u8], T>
where
    T: Factory<Suite = T>,
{
    let (i1, bytes) = take(4usize).parse(input)?;
    let oui = Oui::new([bytes[0], bytes[1], bytes[2]]);
    Ok((i1, T::new(oui, bytes[3])))
}

pub fn read_suite_list<T>(input: &[u8]) -> IResult<&[u8], SuiteList<T>>
where
    T: Factory<Suite = T>,
{
    let (mut input, count) = le_u16(input)?;
    let mut suites = SuiteList::new();
    if !(1..=suites.capacity()).contains(&usize::from(count)) {
        return Err(nom::Err::Error(Error::new(input, ErrorKind::LengthValue)));
    }
    for _ in 0..count {
        let (rest, suite) = read_suite_selector(input)?;
        suites.push(suite);
        input = rest;
    }
    Ok((input, suites))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ie::rsn::cipher::{CIPHER_TKIP, Cipher};

    #[test]
    fn selector_count_is_bounded_even_with_enough_input() {
        let mut input = [0; 2 + 4 * 17];
        for selector in input[2..].as_chunks_mut::<4>().0 {
            selector.copy_from_slice(&[0, 15, 172, 2]);
        }
        for count in [0u16, 17, u16::MAX] {
            input[..2].copy_from_slice(&count.to_le_bytes());
            assert!(read_suite_list::<Cipher>(&input).is_err());
        }
        input[..2].copy_from_slice(&16u16.to_le_bytes());
        let (rest, selectors) = read_suite_list::<Cipher>(&input).unwrap();
        assert_eq!(selectors.as_slice(), [CIPHER_TKIP; 16]);
        assert_eq!(rest, &input[2 + 4 * 16..]);
    }
}
