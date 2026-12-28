//! libzip_client — Safe Rust wrapper for the libzip shared library.
//!
//! Loads `libzip.so` via `dl_open`/`dl_sym` and provides ergonomic Rust types
//! (`ZipReader`, `ZipWriter`) for archive operations.
//!
//! # Usage
//! ```no_run
//! libzip_client::init();
//! let unpacker = libzip_client::unpack::Unpacker::new("folder");
//! let reader = libzip_client::ZipReader::open("/path/to/file.zip").unwrap();
//! for i in 0..reader.entry_count() {
//!     let name = reader.entry_name(i);
//!     unpacker.file(&name, |path| reader.extract_to_file(i, path));
//! }
//! ```

#![no_std]

extern crate alloc;
pub mod names;
pub mod squashfs;
pub mod unpack;
#[cfg(feature = "host")]
extern crate std;

use alloc::string::String;
#[cfg(not(feature = "host"))]
use alloc::vec;
use alloc::vec::Vec;

pub const GZIP_STATUS_OK: u32 = 0;
pub const GZIP_ERR_TOO_SHORT: u32 = 1;
pub const GZIP_ERR_BAD_MAGIC: u32 = 2;
pub const GZIP_ERR_BAD_METHOD: u32 = 3;
pub const GZIP_ERR_BAD_FLAGS: u32 = 4;
pub const GZIP_ERR_BAD_HEADER: u32 = 5;
pub const GZIP_ERR_TOO_LARGE: u32 = 6;
pub const GZIP_ERR_INFLATE: u32 = 7;
pub const GZIP_ERR_BAD_CRC: u32 = 8;
pub const GZIP_ERR_BAD_SIZE: u32 = 9;
pub const GZIP_ERR_READ_FILE: u32 = 10;
pub const GZIP_ERR_WRITE_FILE: u32 = 11;

#[cfg(feature = "host")]
mod host {
    use super::*;

    pub fn init() -> bool {
        true
    }

    pub struct ZipReader;
    impl ZipReader {
        pub fn open(_path: &str) -> Option<ZipReader> {
            None
        }
        pub fn entry_count(&self) -> u32 {
            0
        }
        pub fn entry_name(&self, _index: u32) -> String {
            String::new()
        }
        pub fn entry_size(&self, _index: u32) -> u32 {
            0
        }
        pub fn entry_compressed_size(&self, _index: u32) -> u32 {
            0
        }
        pub fn entry_method(&self, _index: u32) -> u32 {
            0
        }
        pub fn entry_is_dir(&self, _index: u32) -> bool {
            false
        }
        pub fn extract(&self, _index: u32) -> Option<alloc::vec::Vec<u8>> {
            None
        }
        pub fn extract_to_file(&self, _index: u32, _path: &str) -> bool {
            false
        }
    }

    pub struct ZipWriter;
    impl ZipWriter {
        pub fn new() -> Option<ZipWriter> {
            None
        }
        pub fn add_file(&self, _name: &str, _data: &[u8], _compress: bool) -> bool {
            false
        }
        pub fn add_dir(&self, _name: &str) -> bool {
            false
        }
        pub fn write_to_file(self, _path: &str) -> bool {
            false
        }
    }

    pub fn gzip_compress_file(_in_path: &str, _out_path: &str) -> bool {
        false
    }
    pub fn gzip_decompress_file(_in_path: &str, _out_path: &str) -> bool {
        false
    }
    pub fn gzip_decompress_file_status(_in_path: &str, _out_path: &str) -> u32 {
        GZIP_ERR_READ_FILE
    }

    pub fn gzip(data: &[u8]) -> Option<Vec<u8>> {
        Some(libzip::gzip::gzip_compress(data))
    }

    pub fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
        libzip::gzip::gzip_decompress(data)
    }

    pub fn deflate(data: &[u8]) -> Option<Vec<u8>> {
        Some(libzip::zlib::zlib_compress(data))
    }

    pub fn inflate(data: &[u8]) -> Option<Vec<u8>> {
        libzip::zlib::zlib_decompress(data)
    }

    pub fn deflate_raw(data: &[u8]) -> Option<Vec<u8>> {
        Some(libzip::deflate::deflate(data))
    }

    pub fn inflate_raw(data: &[u8]) -> Option<Vec<u8>> {
        libzip::inflate::inflate(data)
    }

    pub fn unzip(data: &[u8]) -> Option<Vec<u8>> {
        if libzip::gzip::is_gzip(data) {
            return gunzip(data);
        }
        inflate(data).or_else(|| inflate_raw(data))
    }

    pub fn unxz(data: &[u8]) -> Option<Vec<u8>> {
        libzip::xz::xz_decompress(data)
    }

    pub fn unxz_bounded(data: &[u8], limit: usize) -> Option<Vec<u8>> {
        libzip::xz::xz_decompress_with_limit(data, limit)
    }

    pub fn inflate_bounded(data: &[u8], limit: usize) -> Option<Vec<u8>> {
        libzip::zlib::zlib_decompress_with_limit(data, limit)
    }

    pub fn xz_decompress_file(_in_path: &str, _out_path: &str) -> bool {
        false
    }

    pub struct TarReader {
        inner: libzip::tar::TarReader,
    }
    impl TarReader {
        pub fn open(path: &str) -> Option<TarReader> {
            let data = std::fs::read(path).ok()?;
            libzip::tar::TarReader::parse(data).map(|inner| TarReader { inner })
        }
        pub fn from_bytes(data: &[u8]) -> Option<TarReader> {
            libzip::tar::TarReader::parse(data.to_vec()).map(|inner| TarReader { inner })
        }
        pub fn entry_count(&self) -> u32 {
            self.inner.entry_count() as u32
        }
        pub fn entry_name(&self, index: u32) -> String {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.name.clone())
                .unwrap_or_default()
        }
        pub fn entry_size(&self, index: u32) -> u32 {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.size.min(u32::MAX as u64) as u32)
                .unwrap_or(0)
        }
        pub fn entry_is_dir(&self, index: u32) -> bool {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.is_dir)
                .unwrap_or(false)
        }
        pub fn entry_typeflag(&self, index: u32) -> u32 {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.typeflag as u32)
                .unwrap_or(0)
        }
        pub fn entry_mode(&self, index: u32) -> u32 {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.mode)
                .unwrap_or(0)
        }
        pub fn entry_uid(&self, index: u32) -> u32 {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.uid)
                .unwrap_or(0)
        }
        pub fn entry_gid(&self, index: u32) -> u32 {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.gid)
                .unwrap_or(0)
        }
        pub fn entry_link_name(&self, index: u32) -> String {
            self.inner
                .entries
                .get(index as usize)
                .map(|entry| entry.link_name.clone())
                .unwrap_or_default()
        }
        pub fn extract(&self, index: u32) -> Option<alloc::vec::Vec<u8>> {
            self.inner.extract(index as usize)
        }
        pub fn extract_to_file(&self, index: u32, path: &str) -> bool {
            let Some(data) = self.extract(index) else {
                return false;
            };
            if let Some(parent) = std::path::Path::new(path).parent() {
                if std::fs::create_dir_all(parent).is_err() {
                    return false;
                }
            }
            std::fs::write(path, data).is_ok()
        }
    }

    pub struct TarWriter;
    impl TarWriter {
        pub fn new() -> Option<TarWriter> {
            None
        }
        pub fn add_file(&self, _name: &str, _data: &[u8]) -> bool {
            false
        }
        pub fn add_dir(&self, _name: &str) -> bool {
            false
        }
        pub fn write_to_file(self, _path: &str, _compress: bool) -> bool {
            false
        }
    }
}

#[cfg(feature = "host")]
pub use host::*;

#[cfg(not(feature = "host"))]
mod imp {
    use super::*;

    dynlink::dll_exports! {
        lib_path: "/Libraries/libzip.so",
        lib_struct: LibZip,
        symbols: {
            // Zip functions
            libzip_open(path: *const u8, len: u32) -> u32,
            libzip_create() -> u32,
            libzip_close(handle: u32) -> (),
            libzip_entry_count(handle: u32) -> u32,
            libzip_entry_name(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32,
            libzip_entry_size(handle: u32, index: u32) -> u32,
            libzip_entry_compressed_size(handle: u32, index: u32) -> u32,
            libzip_entry_method(handle: u32, index: u32) -> u32,
            libzip_entry_is_dir(handle: u32, index: u32) -> u32,
            libzip_extract(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32,
            libzip_extract_to_file(handle: u32, index: u32, path: *const u8, path_len: u32) -> u32,
            libzip_add_file(handle: u32, name: *const u8, name_len: u32, data: *const u8, data_len: u32, compress: u32) -> u32,
            libzip_add_dir(handle: u32, name: *const u8, name_len: u32) -> u32,
            libzip_write_to_file(handle: u32, path: *const u8, path_len: u32) -> u32,
            // Gzip functions
            libzip_gzip_compress(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_gzip_decompress(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_zlib_compress(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_zlib_decompress(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_deflate_raw(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_inflate_raw(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_unzip(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_xz_decompress(data: *const u8, data_len: u32, out: *mut u8, out_len: u32) -> u32,
            libzip_gzip_compress_file(in_path: *const u8, in_len: u32, out_path: *const u8, out_len: u32) -> u32,
            libzip_gzip_decompress_file(in_path: *const u8, in_len: u32, out_path: *const u8, out_len: u32) -> u32,
            libzip_xz_decompress_file(in_path: *const u8, in_len: u32, out_path: *const u8, out_len: u32) -> u32,
            // Tar functions
            libzip_tar_open(path: *const u8, len: u32) -> u32,
            libzip_tar_open_bytes(data: *const u8, data_len: u32) -> u32,
            libzip_tar_create() -> u32,
            libzip_tar_close(handle: u32) -> (),
            libzip_tar_entry_count(handle: u32) -> u32,
            libzip_tar_entry_name(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32,
            libzip_tar_entry_size(handle: u32, index: u32) -> u32,
            libzip_tar_entry_is_dir(handle: u32, index: u32) -> u32,
            libzip_tar_entry_typeflag(handle: u32, index: u32) -> u32,
            libzip_tar_entry_mode(handle: u32, index: u32) -> u32,
            libzip_tar_entry_uid(handle: u32, index: u32) -> u32,
            libzip_tar_entry_gid(handle: u32, index: u32) -> u32,
            libzip_tar_entry_link_name(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32,
            libzip_tar_extract(handle: u32, index: u32, buf: *mut u8, buf_len: u32) -> u32,
            libzip_tar_extract_to_file(handle: u32, index: u32, path: *const u8, path_len: u32) -> u32,
            libzip_tar_add_file(handle: u32, name: *const u8, name_len: u32, data: *const u8, data_len: u32) -> u32,
            libzip_tar_add_dir(handle: u32, name: *const u8, name_len: u32) -> u32,
            libzip_tar_write_to_file(handle: u32, path: *const u8, path_len: u32, compress: u32) -> u32,
            libzip_xz_decompress_bounded(data: *const u8, len: u32, out: *mut u8, limit: u32) -> u32,
            libzip_zlib_decompress_bounded(data: *const u8, len: u32, out: *mut u8, limit: u32) -> u32,
        }
    }

    // ── ZipReader ───────────────────────────────────────────────────────────────

    /// An open ZIP archive for reading.
    pub struct ZipReader {
        handle: u32,
    }

    impl ZipReader {
        /// Open a ZIP archive for reading.
        pub fn open(path: &str) -> Option<ZipReader> {
            let h = (lib().libzip_open)(path.as_ptr(), path.len() as u32);
            if h == 0 {
                None
            } else {
                Some(ZipReader { handle: h })
            }
        }

        /// Number of entries in the archive.
        pub fn entry_count(&self) -> u32 {
            (lib().libzip_entry_count)(self.handle)
        }

        /// Get entry name by index.
        pub fn entry_name(&self, index: u32) -> String {
            let mut buf = [0u8; 256];
            let n = (lib().libzip_entry_name)(self.handle, index, buf.as_mut_ptr(), 256);
            let s = core::str::from_utf8(&buf[..n as usize]).unwrap_or("");
            String::from(s)
        }

        /// Get uncompressed size of an entry.
        pub fn entry_size(&self, index: u32) -> u32 {
            (lib().libzip_entry_size)(self.handle, index)
        }

        /// Get compressed size of an entry.
        pub fn entry_compressed_size(&self, index: u32) -> u32 {
            (lib().libzip_entry_compressed_size)(self.handle, index)
        }

        /// Get compression method (0=stored, 8=deflate).
        pub fn entry_method(&self, index: u32) -> u32 {
            (lib().libzip_entry_method)(self.handle, index)
        }

        /// Check if entry is a directory.
        pub fn entry_is_dir(&self, index: u32) -> bool {
            (lib().libzip_entry_is_dir)(self.handle, index) == 1
        }

        /// Extract an entry to a byte vector.
        pub fn extract(&self, index: u32) -> Option<alloc::vec::Vec<u8>> {
            let size = self.entry_size(index);
            if size == 0 {
                return Some(alloc::vec::Vec::new());
            }
            let mut buf = vec![0u8; size as usize];
            let n = (lib().libzip_extract)(self.handle, index, buf.as_mut_ptr(), size);
            if n == u32::MAX {
                None
            } else {
                buf.truncate(n as usize);
                Some(buf)
            }
        }

        /// Extract an entry directly to a file.
        pub fn extract_to_file(&self, index: u32, path: &str) -> bool {
            (lib().libzip_extract_to_file)(self.handle, index, path.as_ptr(), path.len() as u32)
                == 0
        }
    }

    impl Drop for ZipReader {
        fn drop(&mut self) {
            if self.handle != 0 {
                (lib().libzip_close)(self.handle);
            }
        }
    }

    // ── ZipWriter ───────────────────────────────────────────────────────────────

    /// A ZIP archive being created.
    pub struct ZipWriter {
        handle: u32,
    }

    impl ZipWriter {
        /// Create a new empty ZIP archive.
        pub fn new() -> Option<ZipWriter> {
            let h = (lib().libzip_create)();
            if h == 0 {
                None
            } else {
                Some(ZipWriter { handle: h })
            }
        }

        /// Add a file with data. `compress` = true uses DEFLATE.
        pub fn add_file(&self, name: &str, data: &[u8], compress: bool) -> bool {
            (lib().libzip_add_file)(
                self.handle,
                name.as_ptr(),
                name.len() as u32,
                data.as_ptr(),
                data.len() as u32,
                if compress { 1 } else { 0 },
            ) == 0
        }

        /// Add a directory entry (name should end with '/').
        pub fn add_dir(&self, name: &str) -> bool {
            (lib().libzip_add_dir)(self.handle, name.as_ptr(), name.len() as u32) == 0
        }

        /// Finalize and write the archive to a file.
        /// Consumes the writer handle.
        pub fn write_to_file(self, path: &str) -> bool {
            let result =
                (lib().libzip_write_to_file)(self.handle, path.as_ptr(), path.len() as u32) == 0;
            core::mem::forget(self); // Handle already freed by write_to_file
            result
        }
    }

    impl Drop for ZipWriter {
        fn drop(&mut self) {
            if self.handle != 0 {
                (lib().libzip_close)(self.handle);
            }
        }
    }

    // ── Gzip ────────────────────────────────────────────────────────────────────

    /// Compress a file with gzip. Returns true on success.
    pub fn gzip_compress_file(in_path: &str, out_path: &str) -> bool {
        (lib().libzip_gzip_compress_file)(
            in_path.as_ptr(),
            in_path.len() as u32,
            out_path.as_ptr(),
            out_path.len() as u32,
        ) == 0
    }

    /// Decompress a gzip file. Returns true on success.
    pub fn gzip_decompress_file(in_path: &str, out_path: &str) -> bool {
        gzip_decompress_file_status(in_path, out_path) == GZIP_STATUS_OK
    }

    /// Decompress a gzip file and return the libzip gzip status code.
    pub fn gzip_decompress_file_status(in_path: &str, out_path: &str) -> u32 {
        (lib().libzip_gzip_decompress_file)(
            in_path.as_ptr(),
            in_path.len() as u32,
            out_path.as_ptr(),
            out_path.len() as u32,
        )
    }

    fn decode_bounded(
        data: &[u8],
        limit: usize,
        decode: extern "C" fn(*const u8, u32, *mut u8, u32) -> u32,
    ) -> Option<Vec<u8>> {
        let len = u32::try_from(data.len()).ok()?;
        if limit >= u32::MAX as usize {
            return None;
        }
        let mut out = vec![0; limit];
        let count = decode(data.as_ptr(), len, out.as_mut_ptr(), limit as u32) as usize;
        if count > limit {
            return None;
        }
        out.truncate(count);
        Some(out)
    }

    pub fn unxz_bounded(data: &[u8], limit: usize) -> Option<Vec<u8>> {
        decode_bounded(data, limit, lib().libzip_xz_decompress_bounded)
    }

    pub fn inflate_bounded(data: &[u8], limit: usize) -> Option<Vec<u8>> {
        decode_bounded(data, limit, lib().libzip_zlib_decompress_bounded)
    }

    fn transform_bytes(
        input: &[u8],
        initial_capacity: usize,
        f: extern "C" fn(*const u8, u32, *mut u8, u32) -> u32,
    ) -> Option<Vec<u8>> {
        let mut capacity = initial_capacity.max(64);
        loop {
            let mut out = vec![0u8; capacity];
            let needed = f(
                input.as_ptr(),
                input.len() as u32,
                out.as_mut_ptr(),
                out.len() as u32,
            );
            if needed == u32::MAX {
                return None;
            }
            let needed = needed as usize;
            if needed <= out.len() {
                out.truncate(needed);
                return Some(out);
            }
            capacity = needed;
        }
    }

    pub fn gzip(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(data, data.len() + 64, lib().libzip_gzip_compress)
    }

    pub fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(
            data,
            data.len().saturating_mul(4) + 1024,
            lib().libzip_gzip_decompress,
        )
    }

    pub fn deflate(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(data, data.len() + 64, lib().libzip_zlib_compress)
    }

    pub fn inflate(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(
            data,
            data.len().saturating_mul(4) + 1024,
            lib().libzip_zlib_decompress,
        )
    }

    pub fn deflate_raw(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(data, data.len() + 64, lib().libzip_deflate_raw)
    }

    pub fn inflate_raw(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(
            data,
            data.len().saturating_mul(4) + 1024,
            lib().libzip_inflate_raw,
        )
    }

    pub fn unzip(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(
            data,
            data.len().saturating_mul(4) + 1024,
            lib().libzip_unzip,
        )
    }

    pub fn unxz(data: &[u8]) -> Option<Vec<u8>> {
        transform_bytes(
            data,
            data.len().saturating_mul(8) + 1024,
            lib().libzip_xz_decompress,
        )
    }

    /// Decompress an XZ file. Returns true on success.
    pub fn xz_decompress_file(in_path: &str, out_path: &str) -> bool {
        (lib().libzip_xz_decompress_file)(
            in_path.as_ptr(),
            in_path.len() as u32,
            out_path.as_ptr(),
            out_path.len() as u32,
        ) == 0
    }

    // ── TarReader ───────────────────────────────────────────────────────────────

    /// An open tar archive for reading.
    pub struct TarReader {
        handle: u32,
    }

    impl TarReader {
        /// Open a tar (or .tar.gz) archive for reading.
        pub fn open(path: &str) -> Option<TarReader> {
            let h = (lib().libzip_tar_open)(path.as_ptr(), path.len() as u32);
            if h == 0 {
                None
            } else {
                Some(TarReader { handle: h })
            }
        }

        /// Open a tar (or .tar.gz) archive from bytes already in memory.
        pub fn from_bytes(data: &[u8]) -> Option<TarReader> {
            let h = (lib().libzip_tar_open_bytes)(data.as_ptr(), data.len() as u32);
            if h == 0 {
                None
            } else {
                Some(TarReader { handle: h })
            }
        }

        /// Number of entries in the archive.
        pub fn entry_count(&self) -> u32 {
            (lib().libzip_tar_entry_count)(self.handle)
        }

        /// Get entry name by index.
        pub fn entry_name(&self, index: u32) -> String {
            let mut buf = [0u8; 512];
            let n = (lib().libzip_tar_entry_name)(self.handle, index, buf.as_mut_ptr(), 512);
            let s = core::str::from_utf8(&buf[..n as usize]).unwrap_or("");
            String::from(s)
        }

        /// Get size of an entry.
        pub fn entry_size(&self, index: u32) -> u32 {
            (lib().libzip_tar_entry_size)(self.handle, index)
        }

        /// Check if entry is a directory.
        pub fn entry_is_dir(&self, index: u32) -> bool {
            (lib().libzip_tar_entry_is_dir)(self.handle, index) == 1
        }

        /// Get tar typeflag.
        pub fn entry_typeflag(&self, index: u32) -> u32 {
            (lib().libzip_tar_entry_typeflag)(self.handle, index)
        }

        /// Get POSIX mode bits from the tar header.
        pub fn entry_mode(&self, index: u32) -> u32 {
            (lib().libzip_tar_entry_mode)(self.handle, index)
        }

        /// Get uid from the tar header.
        pub fn entry_uid(&self, index: u32) -> u32 {
            (lib().libzip_tar_entry_uid)(self.handle, index)
        }

        /// Get gid from the tar header.
        pub fn entry_gid(&self, index: u32) -> u32 {
            (lib().libzip_tar_entry_gid)(self.handle, index)
        }

        /// Get link target for symlink/hardlink entries.
        pub fn entry_link_name(&self, index: u32) -> String {
            let mut buf = [0u8; 512];
            let n = (lib().libzip_tar_entry_link_name)(self.handle, index, buf.as_mut_ptr(), 512);
            let s = core::str::from_utf8(&buf[..n as usize]).unwrap_or("");
            String::from(s)
        }

        /// Extract an entry to a byte vector.
        pub fn extract(&self, index: u32) -> Option<alloc::vec::Vec<u8>> {
            let size = self.entry_size(index);
            if size == 0 {
                return Some(alloc::vec::Vec::new());
            }
            let mut buf = vec![0u8; size as usize];
            let n = (lib().libzip_tar_extract)(self.handle, index, buf.as_mut_ptr(), size);
            if n == u32::MAX {
                None
            } else {
                buf.truncate(n as usize);
                Some(buf)
            }
        }

        /// Extract an entry directly to a file.
        pub fn extract_to_file(&self, index: u32, path: &str) -> bool {
            (lib().libzip_tar_extract_to_file)(self.handle, index, path.as_ptr(), path.len() as u32)
                == 0
        }
    }

    impl Drop for TarReader {
        fn drop(&mut self) {
            if self.handle != 0 {
                (lib().libzip_tar_close)(self.handle);
            }
        }
    }

    // ── TarWriter ───────────────────────────────────────────────────────────────

    /// A tar archive being created.
    pub struct TarWriter {
        handle: u32,
    }

    impl TarWriter {
        /// Create a new empty tar archive.
        pub fn new() -> Option<TarWriter> {
            let h = (lib().libzip_tar_create)();
            if h == 0 {
                None
            } else {
                Some(TarWriter { handle: h })
            }
        }

        /// Add a file with data.
        pub fn add_file(&self, name: &str, data: &[u8]) -> bool {
            (lib().libzip_tar_add_file)(
                self.handle,
                name.as_ptr(),
                name.len() as u32,
                data.as_ptr(),
                data.len() as u32,
            ) == 0
        }

        /// Add a directory entry.
        pub fn add_dir(&self, name: &str) -> bool {
            (lib().libzip_tar_add_dir)(self.handle, name.as_ptr(), name.len() as u32) == 0
        }

        /// Finalize and write the archive to a file.
        /// If `compress` is true, output is gzip-compressed (.tar.gz).
        /// Consumes the writer handle.
        pub fn write_to_file(self, path: &str, compress: bool) -> bool {
            let result = (lib().libzip_tar_write_to_file)(
                self.handle,
                path.as_ptr(),
                path.len() as u32,
                if compress { 1 } else { 0 },
            ) == 0;
            core::mem::forget(self);
            result
        }
    }

    impl Drop for TarWriter {
        fn drop(&mut self) {
            if self.handle != 0 {
                (lib().libzip_tar_close)(self.handle);
            }
        }
    }
}

#[cfg(not(feature = "host"))]
pub use imp::*;
