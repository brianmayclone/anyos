//! Packing and unpacking for `CompressionStream` and `DecompressionStream`.

use alloc::vec::Vec;

use libjs::{JsValue, Vm};

use super::super::http::buffer_bytes;
use super::super::fetch::snapshot_buffer;

/// A small input may stand for an enormous output.
const LARGEST: usize = 256 << 20;

/// `__compression(pack, format, bytes)`: a buffer, or null for damaged input.
pub(in crate::js) fn native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let packs = args.first().is_some_and(JsValue::to_boolean);
    let format = args.get(1).map(JsValue::to_js_string).unwrap_or_default();
    let data = args.get(2).and_then(buffer_bytes).unwrap_or_default();
    let result = if packs { pack(&format, &data) } else { unpack(&format, &data) };
    result.map_or(JsValue::Null, |bytes| snapshot_buffer(vm, &bytes))
}

fn pack(format: &str, data: &[u8]) -> Option<Vec<u8>> {
    match format {
        "gzip" => Some(libzip::gzip::gzip_compress(data)),
        "deflate" => Some(libzip::zlib::zlib_compress(data)),
        "deflate-raw" => Some(libzip::deflate::deflate(data)),
        _ => None,
    }
}

fn unpack(format: &str, data: &[u8]) -> Option<Vec<u8>> {
    match format {
        "gzip" => libzip::gzip::gzip_decompress_with_limit(data, LARGEST).ok(),
        "deflate" => libzip::zlib::zlib_decompress_with_limit(data, LARGEST),
        "deflate-raw" => libzip::inflate::inflate_with_limit(data, LARGEST),
        _ => None,
    }
}
