//! What a new process inherits from its creator. A standard stream can be an
//! object, such as the client end of a named pipe. The child has it under the
//! same handle and finds that in its process parameters, as in Windows.
use super::{handles, WXE_PROCESSES};
use crate::task::scheduler::InheritedFiles;

/// The x86-64 libraries do not read the process parameters yet. A program with
/// such a stream would write to the console instead, without an error.
pub(super) const OBJECTS: bool = cfg!(target_arch = "aarch64");

pub(crate) struct Inherited<'a> {
    pub files: InheritedFiles,
    /// Only these objects cross over, if the creator gave a list.
    pub selected: Option<&'a [u64]>,
    objects: [u64; 3],
}

impl<'a> Inherited<'a> {
    /// The list is sorted, descriptors come before objects.
    pub(super) fn capture(streams: [u32; 3], list: Option<&'a [u64]>) -> Option<Self> {
        let mut objects = [0; 3];
        let mut descriptors = streams.map(Some);
        for (stream, object) in descriptors.iter_mut().zip(&mut objects) {
            if let Some(handle) = stream.filter(|s| OBJECTS && handles::is_object_handle(u64::from(*s))) {
                *object = u64::from(handle);
                *stream = None;
            }
        }
        let (files, selected) = match list {
            Some(list) => {
                let (files, objects) = list.split_at(list.partition_point(|h| *h < handles::BASE32));
                (Some(files), Some(objects))
            }
            None => (None, None),
        };
        Some(Self { files: InheritedFiles::capture(descriptors, files)?, selected, objects })
    }

    /// StandardInput, StandardOutput and StandardError of the child, zero for
    /// a descriptor. None if there is no object, an error if the child did
    /// not get one of them.
    pub(crate) fn parameters(&self, child: u64) -> Result<Option<[u8; 24]>, &'static str> {
        if !OBJECTS || self.objects == [0; 3] {
            return Ok(None);
        }
        let processes = WXE_PROCESSES.lock();
        let table = &processes.iter().find(|p| p.pd == child).ok_or("wxe: no child handle table")?.handles;
        let mut fields = [0; 24];
        for (object, field) in self.objects.iter().zip(fields.chunks_exact_mut(8)) {
            if *object != 0 && !table.has(*object) {
                return Err("wxe: standard stream is not inherited");
            }
            field.copy_from_slice(&object.to_le_bytes());
        }
        Ok(Some(fields))
    }
}
