//! Single byte-range responses for streaming Fetch. Multipart bodies and
//! suffix requests keep the normal whole-response path.
use super::{find_header_value, MAX_STREAM_BODY};

fn decimal(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Check the representation offsets separately from the transfer length.
/// The offsets may exceed 32 bits even though this one slice is bounded.
pub(super) fn length(range: &str, headers: &str) -> Option<usize> {
    let (unit, request) = range.split_once('=')?;
    let (start, end) = request.split_once('-')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let mut fields = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("content-range"));
    let (_, value) = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    let (unit, response) = value.trim().split_once(' ')?;
    let (span, total) = response.split_once('/')?;
    let (first, last) = span.split_once('-')?;
    let first = decimal(first)?;
    let last = decimal(last)?;
    if !unit.eq_ignore_ascii_case("bytes")
        || first != decimal(start)?
        // An arbitrarily large requested end may be clamped by the server.
        || !end.bytes().all(|b| b.is_ascii_digit())
        || end.parse::<u64>().is_ok_and(|bound| last > bound)
        || (total != "*" && last >= decimal(total)?)
    {
        return None;
    }
    let length = usize::try_from(last.checked_sub(first)?.checked_add(1)?).ok()?;
    if length > MAX_STREAM_BODY {
        return None;
    }
    if let Some(value) = find_header_value(headers, "content-length") {
        if decimal(value.split(',').next()?.trim())? != length as u64 {
            return None;
        }
    }
    Some(length)
}

#[cfg(test)]
mod tests {
    use super::length;
    #[test]
    fn checks_offsets_and_lengths_without_truncating_the_resource_size() {
        let range = "bytes=4294967296-4294967305";
        let header = "Content-Range: bytes 4294967296-4294967300/4294967301\r\n";
        assert_eq!(length(range, header), Some(5));
        assert_eq!(length("bytes=4294967296-", header), Some(5));
        assert_eq!(length("bytes=0-1", "Content-Range: bytes 0-1/*"), Some(2));
        assert_eq!(
            length("bytes=0-18446744073709551616", "Content-Range: bytes 0-4/5"),
            Some(5)
        );
        for value in [
            "Content-Range: bytes 0-1/1",
            "Content-Range: items 0-1/2",
            "Content-Range: bytes 0-2/3",
            "Content-Range: bytes 1-1/2",
            "Content-Range: bytes 0-1/2\r\nContent-Range: bytes 0-1/2",
            "Content-Range: bytes 0-1/2\r\nContent-Length: 1",
        ] {
            assert_eq!(length("bytes=0-1", value), None);
        }
        assert_eq!(
            length("bytes=0-", "Content-Range: bytes 0-18446744073709551615/*"),
            None
        );
    }
}
