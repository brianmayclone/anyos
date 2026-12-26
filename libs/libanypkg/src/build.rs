//! Makes packages and lists of publishers. The same input gives the same file.
use crate::content::{BLOCK, PLAIN};
use crate::{Item, Manifest, Result, MAGIC, MANIFEST_MAX, SEAL, START};
use alloc::vec::Vec;
use libtls::crypto::{ed25519, sha256};

/// Collects the items of an application, folders before their content.
#[derive(Default)]
pub struct Content {
    pub items: Vec<Item>,
    open: Vec<u8>,
    blocks: Vec<u8>,
}
impl Content {
    pub fn folder(&mut self, path: &str) {
        self.items.push(Item::Folder(path.into()));
    }
    pub fn file(&mut self, path: &str, mut data: &[u8], program: bool) {
        let sha256 = sha256::sha256(data);
        self.items.push(Item::File { path: path.into(), size: data.len() as u64, sha256, program });
        while !data.is_empty() {
            let (part, rest) = data.split_at(data.len().min(BLOCK - self.open.len()));
            self.open.extend_from_slice(part);
            data = rest;
            if self.open.len() == BLOCK {
                self.close();
            }
        }
    }
    fn close(&mut self) {
        let packed = libzip::deflate::deflate(&self.open);
        let (mark, data) = if packed.len() < self.open.len() { (0, &packed) } else { (PLAIN, &self.open) };
        self.blocks.extend_from_slice(&(data.len() as u32 | mark).to_le_bytes());
        self.blocks.extend_from_slice(data);
        self.open.clear();
    }
}

/// `manifest` without items. They come from `content`.
pub fn package(mut manifest: Manifest, mut content: Content, seed: &[u8; 32]) -> Result<Vec<u8>> {
    if !content.open.is_empty() {
        content.close();
    }
    manifest.items = content.items;
    manifest.check()?;
    let text = manifest.text();
    if text.len() > MANIFEST_MAX {
        return Err("The package has too many files.");
    }
    let mut out = Vec::with_capacity(START + text.len() + SEAL + content.blocks.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&(content.blocks.len() as u64).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    let sign = ed25519::sign(seed, &out);
    out.extend_from_slice(&ed25519::public_key(seed));
    out.extend_from_slice(&sign);
    out.extend_from_slice(&content.blocks);
    Ok(out)
}
/// Signs the text of a list, see `publishers`.
pub fn publishers(text: &str, root: &[u8; 32]) -> Result<Vec<u8>> {
    crate::publishers::List::parse(text)?;
    let mut out = ed25519::public_key(root).to_vec();
    out.extend_from_slice(&ed25519::sign(root, text.as_bytes()));
    out.extend_from_slice(text.as_bytes());
    Ok(out)
}
