//! Files and folders on the share. An open file keeps its handle on the
//! server, so a name is looked up only once and cannot be mistaken later.
use super::*;

const FILE_READ_ATTRIBUTES: u32 = 0x80;
const FILE_SHARE_DELETE: u32 = 4;
const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
const FILE_OPEN_IF: u32 = 3;
const SMB2_FLUSH: u16 = 7;
const SMB2_QUERY_INFO: u16 = 16;

// Kinds of file information
const RENAME: u8 = 10;
const DISPOSITION: u8 = 13;
const STANDARD: u8 = 5;
const END_OF_FILE: u8 = 20;

/// What the server says about a file
#[derive(Clone, Copy, PartialEq)]
pub struct Node {
    pub directory: bool,
    pub size: u64,
    /// Seconds since 1970
    pub modified: u32,
    /// Read-only, hidden, system and archive
    pub dos: u8,
}

pub(super) struct Created {
    pub id: [u8; 16],
    /// Exact time of the last change, to compare.
    written: u64,
    pub node: Node,
}

#[derive(Clone, Copy)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    pub create: bool,
    pub truncate: bool,
}

/// An open file
pub(super) struct Handle {
    path: String,
    id: [u8; 16],
    /// The session that `id` belongs to
    session: u32,
    access: u32,
    size: u64,
    written: u64,
    /// This handle has changed the file.
    dirty: bool,
    /// An error that no call has returned yet
    failed: Option<FsError>,
}

/// Seconds since 1970 from 100 ns since 1601
pub(super) fn seconds(time: u64) -> u32 {
    (time / 10_000_000).checked_sub(11_644_473_600).and_then(|s| u32::try_from(s).ok()).unwrap_or(0)
}

pub(super) fn error(status: u32) -> FsError {
    match status {
        // Missing file, name or folder, a link to another server, being deleted
        0xC000_000F | 0xC000_0034 | 0xC000_003A | 0xC000_0257 | 0xC000_0056 => FsError::NotFound,
        0xC000_0035 => FsError::AlreadyExists,
        0xC000_0022 | 0xC000_0121 => FsError::PermissionDenied,
        0xC000_00A2 => FsError::ReadOnly,
        0xC000_0043 | 0xC000_0054 => FsError::Busy,
        0xC000_007F | 0xC000_0044 => FsError::NoSpace,
        0xC000_00BA => FsError::IsADirectory,
        0xC000_0103 => FsError::NotADirectory,
        0xC000_0101 => FsError::DirectoryNotEmpty,
        0xC000_0033 => FsError::InvalidPath,
        0xC000_00BB | 0xC000_00D4 => FsError::NotSupported,
        _ => FsError::IoError,
    }
}

/// The name for the server. A colon would lead to a hidden part of another
/// file and a backslash into another folder.
fn name(path: &str) -> Result<String, FsError> {
    if path.chars().any(|c| c < ' ' || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err(FsError::InvalidPath);
    }
    let mut result = String::new();
    for part in path.split('/').filter(|part| !part.is_empty()) {
        if !result.is_empty() {
            result.push('\\');
        }
        result.push_str(part);
    }
    Ok(result)
}

impl SmbFs {
    fn expect(response: &[u8]) -> Result<(), FsError> {
        match Self::response_status(response) {
            STATUS_SUCCESS => Ok(()),
            status => Err(error(status)),
        }
    }

    /// Open `name`, which uses backslashes, on the server.
    pub(super) fn smb2_create(
        &mut self, name: &str, access: u32, disposition: u32, options: u32,
    ) -> Result<Created, FsError> {
        let name = to_utf16le(name);
        let length = u16::try_from(name.len()).map_err(|_| FsError::InvalidPath)?;
        let mut body = vec![0u8; 56];
        put_u16_le(&mut body[0..2], 57); // StructureSize
        put_u32_le(&mut body[4..8], 2); // ImpersonationLevel
        put_u32_le(&mut body[24..28], access);
        put_u32_le(&mut body[28..32], FILE_ATTRIBUTE_NORMAL);
        put_u32_le(&mut body[32..36], SHARE_ALL);
        put_u32_le(&mut body[36..40], disposition);
        put_u32_le(&mut body[40..44], options);
        put_u16_le(&mut body[44..46], 120); // NameOffset
        put_u16_le(&mut body[46..48], length);
        body.extend_from_slice(&name);
        // CREATE requires a byte here even for the top folder.
        if name.is_empty() {
            body.push(0);
        }
        let header = self.build_header(SMB2_CREATE);
        let response = self.transact(&header, &body)?;
        Self::expect(&response)?;
        let body = &response[SMB2_HEADER_SIZE..];
        if body.len() < 88 {
            return Err(FsError::IoError);
        }
        let written = get_u64_le(&body[24..32]);
        let attributes = get_u32_le(&body[56..60]);
        let mut id = [0u8; 16];
        id.copy_from_slice(&body[64..80]);
        Ok(Created {
            id,
            written,
            node: Node {
                directory: attributes & FILE_ATTRIBUTE_DIRECTORY != 0,
                size: get_u64_le(&body[48..56]),
                modified: seconds(written),
                dos: attributes as u8 & 0x27,
            },
        })
    }

    pub(super) fn smb2_close(&mut self, id: &[u8; 16]) -> Result<(), FsError> {
        self.on_handle(SMB2_CLOSE, id)
    }

    /// CLOSE and FLUSH look the same.
    fn on_handle(&mut self, command: u16, id: &[u8; 16]) -> Result<(), FsError> {
        let mut body = [0u8; 24];
        put_u16_le(&mut body[0..2], 24);
        body[8..24].copy_from_slice(id);
        let header = self.build_header(command);
        Self::expect(&self.transact(&header, &body)?)
    }

    /// Open, do something and close. The first error counts.
    fn with<T>(
        &mut self, path: &str, access: u32, disposition: u32, options: u32,
        work: impl FnOnce(&mut Self, &Created) -> Result<T, FsError>,
    ) -> Result<T, FsError> {
        let created = self.smb2_create(path, access, disposition, options)?;
        let result = work(self, &created);
        if self.link != Link::Up {
            return result.and(Err(FsError::IoError));
        }
        let closed = self.smb2_close(&created.id);
        result.and_then(|value| closed.map(|_| value))
    }

    fn set_info(&mut self, id: &[u8; 16], class: u8, data: &[u8]) -> Result<(), FsError> {
        let mut body = vec![0u8; 32];
        put_u16_le(&mut body[0..2], 33); // StructureSize
        body[2] = 1; // About a file
        body[3] = class;
        put_u32_le(&mut body[4..8], data.len() as u32);
        put_u16_le(&mut body[8..10], 96); // BufferOffset
        body[16..32].copy_from_slice(id);
        body.extend_from_slice(data);
        let header = self.build_header(SMB2_SET_INFO);
        Self::expect(&self.transact(&header, &body)?)
    }

    /// `about`: 1 for a file, 2 for its volume
    pub(super) fn query_info(&mut self, id: &[u8; 16], about: u8, class: u8, length: usize) -> Result<Vec<u8>, FsError> {
        let mut body = vec![0u8; 40];
        put_u16_le(&mut body[0..2], 41);
        body[2] = about;
        body[3] = class;
        put_u32_le(&mut body[4..8], length as u32);
        body[24..40].copy_from_slice(id);
        let header = self.build_header(SMB2_QUERY_INFO);
        let reply = self.transact(&header, &body)?;
        Self::expect(&reply)?;
        if reply.len() < 72 {
            return Err(FsError::IoError);
        }
        let offset = get_u16_le(&reply[66..68]) as usize;
        let len = get_u32_le(&reply[68..72]) as usize;
        if len < length || offset < 72 {
            return Err(FsError::IoError);
        }
        reply.get(offset..offset + length).map(Vec::from).ok_or(FsError::IoError)
    }

    pub fn stat(&mut self, path: &str) -> Result<Node, FsError> {
        self.authorize()?;
        let name = name(path)?;
        self.again(|fs| fs.with(&name, FILE_READ_ATTRIBUTES, FILE_OPEN, 0, |_, file| Ok(file.node)))
    }

    pub fn read_dir(&mut self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        self.authorize()?;
        let name = name(path)?;
        self.again(|fs| {
            fs.with(&name, FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES, FILE_OPEN, FILE_DIRECTORY_FILE,
                |fs, folder| fs.smb2_query_directory(&folder.id))
        })
    }

    pub fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        self.authorize()?;
        let name = name(path)?;
        self.change(|fs| fs.with(&name, FILE_READ_ATTRIBUTES, FILE_CREATE, FILE_DIRECTORY_FILE, |_, _| Ok(())))
    }

    /// Delete a file or an empty folder.
    pub fn delete(&mut self, path: &str) -> Result<(), FsError> {
        self.authorize()?;
        let name = name(path)?;
        if name.is_empty() {
            return Err(FsError::PermissionDenied);
        }
        // Asking for it when opening would hide why it fails.
        self.change(|fs| {
            fs.with(&name, DELETE | FILE_READ_ATTRIBUTES, FILE_OPEN, 0,
                |fs, file| fs.set_info(&file.id, DISPOSITION, &[1]))
        })
    }

    /// Rename or move. A file in the way is replaced, a folder is not.
    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.authorize()?;
        let (from_name, to_name) = (name(from)?, name(to)?);
        if from_name.is_empty() || to_name.is_empty() {
            return Err(FsError::PermissionDenied);
        }
        let target = to_utf16le(&to_name);
        let mut data = vec![0u8; 20];
        data[0] = 1; // Replace
        put_u32_le(&mut data[16..20], target.len() as u32);
        data.extend_from_slice(&target);
        // Some servers want a whole structure even for a short name.
        data.resize(data.len().max(24), 0);
        self.change(|fs| {
            fs.with(&from_name, DELETE | FILE_READ_ATTRIBUTES, FILE_OPEN, 0,
                |fs, file| fs.set_info(&file.id, RENAME, &data))
        })?;
        // Open files are found under their new name after an interruption.
        for file in self.files.values_mut() {
            let rest = match file.path.strip_prefix(from_name.as_str()) {
                Some(rest) if rest.is_empty() || rest.starts_with('\\') => rest,
                _ => continue,
            };
            file.path = alloc::format!("{to_name}{rest}");
        }
        Ok(())
    }

    /// Change the size of a file that need not be open.
    pub fn truncate(&mut self, path: &str, size: u64) -> Result<(), FsError> {
        self.authorize()?;
        let name = name(path)?;
        self.again(|fs| {
            fs.with(&name, GENERIC_WRITE | FILE_READ_ATTRIBUTES, FILE_OPEN, FILE_NON_DIRECTORY_FILE,
                |fs, file| fs.set_info(&file.id, END_OF_FILE, &size.to_le_bytes()))
        })
    }

    /// Open a file and return its number here. A folder has number 0 and is
    /// not kept open.
    pub fn open(&mut self, path: &str, access: Access) -> Result<(u32, Node), FsError> {
        self.authorize()?;
        let name = name(path)?;
        let changes = access.write || access.truncate;
        let mask = FILE_READ_ATTRIBUTES
            | if access.read || !changes { GENERIC_READ } else { 0 }
            | if changes { GENERIC_WRITE } else { 0 };
        let disposition = if access.create { FILE_OPEN_IF } else { FILE_OPEN };
        let mut opened = self.again(|fs| {
            let mut file = fs.smb2_create(&name, mask, disposition, 0)?;
            // Keeps the attributes, unlike the way to do it when opening.
            if access.truncate && !file.node.directory && file.node.size != 0 {
                if let Err(error) = fs.set_info(&file.id, END_OF_FILE, &[0; 8]) {
                    if fs.link == Link::Up {
                        let _ = fs.smb2_close(&file.id);
                    }
                    return Err(error);
                }
                file.node.size = 0;
            }
            Ok(file)
        })?;
        if opened.node.directory {
            opened.node.size = 0;
            let _ = self.smb2_close(&opened.id);
            return if changes { Err(FsError::IsADirectory) } else { Ok((0, opened.node)) };
        }
        self.last_file = self.last_file.wrapping_add(1).max(1);
        while self.files.contains_key(&self.last_file) {
            self.last_file = self.last_file.wrapping_add(1).max(1);
        }
        self.files.insert(self.last_file, Handle {
            path: name,
            id: opened.id,
            session: self.session,
            access: mask,
            size: opened.node.size,
            written: opened.written,
            dirty: access.truncate,
            failed: None,
        });
        Ok((self.last_file, opened.node))
    }

    /// The handle on the server. After an interruption the file is opened
    /// again, but only if it is certainly still the same.
    fn handle(&mut self, file: u32) -> Result<[u8; 16], FsError> {
        let open = self.files.get(&file).ok_or(FsError::BadFd)?;
        if open.session == self.session {
            return Ok(open.id);
        }
        if open.dirty {
            // Nobody knows what the server has kept.
            return Err(FsError::IoError);
        }
        let (path, access, before) = (open.path.clone(), open.access, (open.size, open.written));
        let found = self.smb2_create(&path, access, FILE_OPEN, FILE_NON_DIRECTORY_FILE)?;
        if (found.node.size, found.written) != before {
            let _ = self.smb2_close(&found.id);
            return Err(FsError::IoError);
        }
        let session = self.session;
        let open = self.files.get_mut(&file).ok_or(FsError::BadFd)?;
        open.id = found.id;
        open.session = session;
        Ok(found.id)
    }

    /// Fill `buf` from `offset`. Less only at the end of the file.
    pub fn read(&mut self, file: u32, offset: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        self.authorize()?;
        let mut done = 0;
        while done < buf.len() {
            let want = (buf.len() - done).min(self.max_read_size as usize);
            let at = offset.checked_add(done as u64).ok_or(FsError::InvalidPath)?;
            let data = match self.again(|fs| {
                let id = fs.handle(file)?;
                fs.smb2_read(&id, at, want as u32)
            }) {
                Ok(data) => data,
                Err(_) if done > 0 => break,
                Err(error) => return Err(error),
            };
            if data.is_empty() {
                break;
            }
            let n = data.len().min(want);
            buf[done..done + n].copy_from_slice(&data[..n]);
            done += n;
        }
        Ok(done)
    }

    /// Read a whole file.
    pub fn read_all(&mut self, path: &str) -> Result<Vec<u8>, FsError> {
        let (file, node) = self.open(path, Access { read: true, write: false, create: false, truncate: false })?;
        if node.directory {
            return Err(FsError::IsADirectory);
        }
        let result = (|| {
            let size = usize::try_from(node.size).map_err(|_| FsError::NoSpace)?;
            let mut data = Vec::new();
            data.try_reserve_exact(size).map_err(|_| FsError::NoSpace)?;
            data.resize(size, 0);
            if self.read(file, 0, &mut data)? != size {
                return Err(FsError::IoError);
            }
            Ok(data)
        })();
        let _ = self.close(file);
        result
    }

    /// Write at `offset`. An error that comes after some of the data is
    /// returned with the next call, at the latest when closing.
    pub fn write(&mut self, file: u32, offset: u64, data: &[u8]) -> Result<usize, FsError> {
        self.authorize()?;
        let mut done = 0;
        while done < data.len() {
            let at = offset.checked_add(done as u64).ok_or(FsError::InvalidPath)?;
            let result = self.write_part(file, at, &data[done..]);
            let open = self.files.get_mut(&file).ok_or(FsError::BadFd)?;
            match result {
                Ok(n) => {
                    done += n;
                    open.failed = None;
                }
                Err(error) if done > 0 => {
                    open.failed = Some(error);
                    break;
                }
                Err(error) => {
                    open.failed = None;
                    return Err(error);
                }
            }
        }
        Ok(done)
    }

    fn write_part(&mut self, file: u32, offset: u64, data: &[u8]) -> Result<usize, FsError> {
        self.ready()?;
        let id = self.handle(file)?;
        if let Some(open) = self.files.get_mut(&file) {
            open.dirty = true;
        }
        let part = &data[..data.len().min(self.max_write_size as usize)];
        match self.smb2_write(&id, offset, part)? as usize {
            n if n == 0 || n > part.len() => Err(FsError::IoError),
            n => Ok(n),
        }
    }

    /// The size as the server knows it now
    pub fn size(&mut self, file: u32) -> Result<u64, FsError> {
        self.authorize()?;
        self.again(|fs| {
            let id = fs.handle(file)?;
            Ok(get_u64_le(&fs.query_info(&id, 1, STANDARD, 24)?[8..16]))
        })
    }

    /// Returns when the server has the data on its disk.
    pub fn flush(&mut self, file: u32) -> Result<(), FsError> {
        self.authorize()?;
        let open = self.files.get_mut(&file).ok_or(FsError::BadFd)?;
        if let Some(error) = open.failed.take() {
            return Err(error);
        }
        if !open.dirty {
            return Ok(());
        }
        self.ready()?;
        let id = self.handle(file)?;
        self.on_handle(SMB2_FLUSH, &id)
    }

    /// Close a file. Never waits for a new connection: without the old one
    /// there is nothing to close.
    pub fn close(&mut self, file: u32) -> Result<(), FsError> {
        let open = self.files.remove(&file).ok_or(FsError::BadFd)?;
        let closed = if self.link == Link::Up && open.session == self.session {
            self.smb2_close(&open.id)
        } else {
            Err(FsError::IoError)
        };
        match open.failed {
            Some(error) => Err(error),
            None if open.dirty => closed,
            None => Ok(()),
        }
    }
}
