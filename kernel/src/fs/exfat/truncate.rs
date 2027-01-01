//! Change the length of a file by its name.
use super::*;

impl ExFatFs {
    /// Truncate/extend a file to an arbitrary length.
    pub fn truncate_file_to(
        &mut self,
        parent_cluster: u32,
        name: &str,
        new_size: u64,
    ) -> Result<(), FsError> {
        let raw = self.read_dir_raw(parent_cluster)?;
        let found = self
            .find_entry_in_buf(&raw, name)
            .ok_or(FsError::NotFound)?
            .plain()?;
        if found.attributes & ATTR_DIRECTORY != 0 {
            return Err(FsError::IsADirectory);
        }
        self.validate_found_entry_cluster(&found, name)?;
        let old_size = found.data_length;
        let inode = encode_inode(found.first_cluster, found.contiguous);
        self.truncate_open_file_to(parent_cluster, name, inode, old_size, new_size)?;
        Ok(())
    }

    /// Truncate a file to zero length.
    pub fn truncate_file(&mut self, parent_cluster: u32, name: &str) -> Result<(), FsError> {
        self.truncate_file_to(parent_cluster, name, 0)
    }
}
