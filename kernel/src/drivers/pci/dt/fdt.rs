//! Read a version 17 FDT without dereferencing any addresses from it.
//! Keep property slices only for the duration of discovery. Bound both
//! scratch space and the work done for a malformed tree.
use alloc::{collections::BTreeMap, vec::Vec};

const MAX_NODES: usize = 4096;
const MAX_DEPTH: usize = 32;
const MAX_PROPERTIES: usize = 16384;

pub(crate) fn take<'a>(buf: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (value, rest) = buf.split_at_checked(len)?;
    *buf = rest;
    Some(value)
}

pub(crate) fn cell(buf: &mut &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(take(buf, 4)?.try_into().ok()?))
}

pub(super) fn number(buf: &mut &[u8], count: u32) -> Option<u64> {
    match count {
        1 => Some(u64::from(cell(buf)?)),
        2 => Some(u64::from_be_bytes(take(buf, 8)?.try_into().ok()?)),
        _ => None,
    }
}

pub(crate) fn string(buf: &[u8]) -> Option<&[u8]> {
    let len = buf.iter().take(256).position(|&b| b == 0)?;
    Some(&buf[..len])
}

pub(super) struct Node<'a> {
    pub parent: Option<usize>,
    props: Vec<(&'a [u8], &'a [u8])>,
}

impl<'a> Node<'a> {
    pub fn get(&self, name: &[u8]) -> Option<&'a [u8]> {
        self.props.iter().find(|p| p.0 == name).map(|p| p.1)
    }

    pub fn word(&self, name: &[u8], default: u32) -> Option<u32> {
        match self.get(name) {
            None => Some(default),
            Some(bytes) => Some(u32::from_be_bytes(bytes.try_into().ok()?)),
        }
    }

    pub fn compatible(&self, value: &[u8]) -> bool {
        self.get(b"compatible").is_some_and(|s| {
            s.len() <= 4096 && s.ends_with(&[0]) && s.split(|&v| v == 0).any(|s| s == value)
        })
    }

    pub fn flag(&self, name: &[u8]) -> bool {
        self.get(name) == Some(&[])
    }

    pub fn address_cells(&self) -> Option<u32> {
        self.word(b"#address-cells", 2)
    }

    pub fn size_cells(&self) -> Option<u32> {
        self.word(b"#size-cells", 1)
    }
}

pub(super) struct Tree<'a> {
    pub nodes: Vec<Node<'a>>,
    handles: BTreeMap<u32, usize>,
}

impl<'a> Tree<'a> {
    pub fn resolve(&self, handle: u32) -> Option<&Node<'a>> {
        let node = &self.nodes[*self.handles.get(&handle)?];
        self.enabled(node).then_some(node)
    }

    pub fn enabled<'b>(&'b self, mut node: &'b Node<'a>) -> bool {
        loop {
            if !matches!(node.get(b"status"), None | Some(b"ok\0") | Some(b"okay\0")) {
                return false;
            }
            let Some(i) = node.parent else { return true };
            node = &self.nodes[i];
        }
    }

    // Only physical addresses or identity buses. Never use an untranslated
    // bus address as a physical ECAM, MMIO window or ITS base.
    pub fn bus(&self, node: &Node<'a>) -> Option<&Node<'a>> {
        let bus = &self.nodes[node.parent?];
        let mut current = bus;
        while let Some(i) = current.parent {
            if !current.flag(b"ranges") {
                return None;
            }
            current = &self.nodes[i];
        }
        Some(bus)
    }

    pub fn read(blob: &'a [u8]) -> Option<Self> {
        let (mut data, strings) = sections(blob)?;
        let mut nodes: Vec<Node> = Vec::new();
        let mut stack = Vec::<usize>::new();
        let mut props = 0;
        let mut handles = BTreeMap::new();
        loop {
            match cell(&mut data)? {
                1 => {
                    let name = string(data)?;
                    if stack.len() >= MAX_DEPTH || nodes.len() >= MAX_NODES
                        || name.is_empty() != nodes.is_empty()
                        || (stack.is_empty() && !nodes.is_empty())
                    {
                        return None;
                    }
                    take(&mut data, (name.len() + 1).next_multiple_of(4))?;
                    let parent = stack.last().copied();
                    stack.push(nodes.len());
                    nodes.push(Node { parent, props: Vec::new() });
                }
                2 => {
                    let i = stack.pop()?;
                    let node = &nodes[i];
                    if node.get(b"phandle").is_some() || node.get(b"linux,phandle").is_some() {
                        let legacy = node.word(b"linux,phandle", 0)?;
                        let handle = node.word(b"phandle", legacy)?;
                        if matches!(handle, 0 | u32::MAX) || (legacy != 0 && legacy != handle)
                            || handles.insert(handle, i).is_some()
                        {
                            return None;
                        }
                    }
                }
                3 => {
                    let i = *stack.last()?;
                    // Properties must precede all child nodes.
                    if i + 1 != nodes.len() || props == MAX_PROPERTIES { return None; }
                    let node = &mut nodes[i];
                    let size = cell(&mut data)? as usize;
                    let off = cell(&mut data)? as usize;
                    let name = string(strings.get(off..)?)?;
                    if name.is_empty() || node.props.len() >= 256 || node.get(name).is_some() {
                        return None;
                    }
                    let value = take(&mut data, size)?;
                    take(&mut data, (4 - size % 4) % 4)?;
                    node.props.push((name, value));
                    props += 1;
                }
                4 => (),
                9 if stack.is_empty() && !nodes.is_empty() && data.is_empty() => {
                    return Some(Self { nodes, handles });
                }
                _ => return None,
            }
        }
    }
}

/// Also used by the allocation-free RAM probe before the heap exists.
pub(crate) fn sections(blob: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut header = blob;
    if cell(&mut header)? != 0xd00d_feed { return None; }
    let total = cell(&mut header)? as usize;
    let begin = cell(&mut header)? as usize;
    let names = cell(&mut header)? as usize;
    let reserve = cell(&mut header)? as usize;
    let version = cell(&mut header)?;
    let compatible = cell(&mut header)?;
    let _boot_cpu = cell(&mut header)?;
    let strings_len = cell(&mut header)? as usize;
    let len = cell(&mut header)? as usize;
    if total > 4 << 20 || version < 17 || compatible > 17
        || reserve < 40 || reserve % 8 != 0 || reserve.checked_add(16)? > begin
        || begin % 4 != 0 || begin.checked_add(len)? > names
    {
        return None;
    }
    let blob = blob.get(..total)?;
    let strings = blob.get(names..names.checked_add(strings_len)?)?;
    let data = blob.get(begin..begin + len)?;
    Some((data, strings))
}
