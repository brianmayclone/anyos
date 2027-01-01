//! Shapes of Automation interfaces for the marshalling code of the callers.
use super::{query_registry, receive, send, FAILED, INVALID};
use alloc::{format, string::String, vec, vec::Vec};

// Resolve through the PE caller's registry view. Only the caller may open
// the registered file. The server independently supplies its local type library.

// Operation 12 consumes only the loaded PE's embedded SLTG resource. The
// outer length is shared with operations 6/7/11. All sizes exclude framing.
fn local_type_info(lib: &[u8], iid: &[u8; 16]) -> Option<Vec<u8>> {
    let (id, major, minor, count) = crate::sltg::library_summary(lib)?;
    let mut payload = id.to_vec();
    payload.extend_from_slice(&major.to_le_bytes());
    payload.extend_from_slice(&minor.to_le_bytes());
    if *iid == [0; 16] {
        payload.extend_from_slice(&count.to_le_bytes());
    } else {
        let abi = crate::automation_abi::encode_sltg_typeinfo(iid, lib)?;
        let shape = crate::sltg::lookup_local(lib, iid)?;
        payload.extend_from_slice(&(abi.len() as u32).to_le_bytes());
        payload.extend_from_slice(&abi);
        // lookup_local flattens inherited members and sorts them by slot.
        // The ABI encoder has already verified a complete, contiguous table.
        for (i, method) in shape.info.methods.iter().enumerate() {
            if method.slot? as usize != shape.first as usize + i {
                return None;
            }
            append_method_name(&mut payload, method.name)?;
        }
    }
    Some(payload)
}

// For win32/typelib_own.h. Slot zero marks a method whose signature is not
// supported there, which leaves the other methods usable.
fn msft_type_info(lib: &[u8], iid: &[u8; 16]) -> Option<Vec<u8>> {
    let (id, major, minor, count) = crate::msft::library_summary(lib)?;
    let mut payload = id.to_vec();
    payload.extend_from_slice(&major.to_le_bytes());
    payload.extend_from_slice(&minor.to_le_bytes());
    if *iid == [0; 16] {
        payload.extend_from_slice(&count.to_le_bytes());
        return Some(payload);
    }
    let (mut info, results) = crate::msft::lookup_local(lib, iid)?;
    payload.extend_from_slice(&(info.methods.len() as u32).to_le_bytes());
    for m in &mut info.methods {
        // A typed result is an interface pointer that the caller releases.
        if let Some(p) = m.arguments.last_mut() {
            if (p.vt, p.pointers, p.flags) == (29, 2, 10) {
                let target = results.iter().find(|r| Some(r.0) == m.slot)?.1;
                let dispatch = crate::msft::lookup(lib, &target)
                    .is_some_and(|i| i.kind == 4 || i.flags & 0x1040 != 0);
                (p.vt, p.pointers) = (if dispatch { 9 } else { 13 }, 1);
            }
        }
        let known = m.callconv == 4
            && (m.result.vt, m.result.pointers) == (25, 0)
            && m.arguments.len() <= 12
            && m.arguments.iter().all(|p| match p.pointers {
                0 | 1 if p.vt & 0x2000 != 0 => {
                    matches!(p.vt & 0xfff, 2..=13 | 16..=23) && (p.pointers == 1 || p.flags & 2 == 0)
                }
                0 => matches!(p.vt, 2 | 3 | 6 | 8..=13 | 16..=23) && p.flags & 2 == 0,
                1 => matches!(p.vt, 2..=13 | 16..=23),
                _ => false,
            });
        let slot = m.slot.filter(|s| known && (7..=255).contains(s)).unwrap_or(0);
        let arguments: &[_] = if known { &m.arguments } else { &[] };
        payload.extend_from_slice(&m.dispid.to_le_bytes());
        payload.extend_from_slice(&[slot as u8, m.invoke, arguments.len() as u8, 0]);
        for p in arguments {
            let words = p.stack_bytes.map_or(0, |b| b / 4) as u8;
            let array = if p.vt & 0x2000 != 0 { 0x80 } else { 0 };
            payload.extend_from_slice(&[p.vt as u8, p.flags as u8, p.pointers | array, words]);
        }
        append_method_name(&mut payload, m.name)?;
    }
    Some(payload)
}

fn append_method_name(payload: &mut Vec<u8>, name: &str) -> Option<()> {
    if name.is_empty()
        || !name.as_bytes().iter().all(u8::is_ascii_graphic)
        || payload.len().checked_add(name.len())? >= 8192
    {
        return None;
    }
    payload.extend_from_slice(name.as_bytes());
    payload.push(0);
    Some(())
}

// Both endpoints derive the callback identity and layout independently.
// Never accept a callback IID or a second type library from the peer.
fn callback_info(lib: &[u8], iid: &[u8; 16], [slot, index]: [u8; 2]) -> Option<Vec<u8>> {
    let target = crate::sltg::parameter_iid(lib, iid, slot, usize::from(index))?;
    let shape = crate::sltg::lookup_local(lib, &target)?;
    let abi = crate::automation_abi::encode(&target, &shape.info)?;
    let mut payload = target.to_vec();
    payload.extend_from_slice(&abi);
    Some(payload)
}

pub(super) fn automation(response: &mut Vec<u8>, size: usize, op: u16) -> Result<(), u32> {
    // Only 7 and 14 may request a registered client file. Callback operations
    // 13 and 14 add a slot and parameter index after the parent IID.
    let server = !matches!(op, 7 | 14);
    let mut iid = [0u8; 16];
    receive(&mut iid)?;
    let mut selector = [0; 2];
    let callback = matches!(op, 13 | 14);
    if callback {
        receive(&mut selector)?;
    }
    let len = if server {
        if !(32..=1024 * 1024).contains(&size) {
            return Err(INVALID);
        }
        size
    } else {
        if size != 0 {
            return Err(INVALID);
        }
        let guid = crate::typelib::iid_text(&iid);
        let path = crate::typelib::registered_path(&guid, |key, name| {
            let full = format!(r"Software\Classes\{key}");
            for (root, path) in [(1, full.as_str()), (0, key), (2, full.as_str())] {
                let Some((kind, data)) = query_registry(root, path, name).ok()? else {
                    continue;
                };
                if kind != 1 || data.len() % 2 != 0 {
                    return None;
                }
                let units: Vec<_> = data
                    .chunks_exact(2)
                    .map(|w| u16::from_le_bytes([w[0], w[1]]))
                    .collect();
                return String::from_utf16(units.strip_suffix(&[0])?).ok();
            }
            None
        })
        .ok_or(FAILED)?;
        let units: Vec<_> = path.encode_utf16().collect();
        if units.len() >= 260 {
            return Err(INVALID);
        }
        let mut query = 0x544c4201u32.to_le_bytes().to_vec();
        query.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for u in units {
            query.extend_from_slice(&u.to_le_bytes());
        }
        send(&query)?;
        let mut n = [0; 4];
        receive(&mut n)?;
        let len = u32::from_le_bytes(n) as usize;
        if !(32..=16 * 1024 * 1024).contains(&len) {
            return Err(INVALID);
        }
        len
    };
    let mut data = vec![0; len];
    receive(&mut data)?;
    let lib = if server || data.starts_with(b"SLTG") || data.starts_with(b"MSFT") {
        data.as_slice()
    } else {
        crate::typelib::resource(&data).ok_or(INVALID)?
    };
    let abi = if callback {
        callback_info(lib, &iid, selector)
    } else if op == 12 {
        local_type_info(lib, &iid)
    } else if op == 15 {
        msft_type_info(lib, &iid)
    } else if op == 16 {
        crate::msft::lookup_apartment(lib, &iid)
            .and_then(|(info, targets)| crate::apartment_abi::encode(&iid, &info, &targets))
    } else if op == 11 && lib.starts_with(b"SLTG") {
        crate::automation_abi::encode_sltg_local(&iid, lib)
    } else if op == 11 && lib.starts_with(b"MSFT") {
        crate::msft::lookup_local(lib, &iid)
            .and_then(|(info, results)| crate::automation_abi::encode_local(&iid, &info, &results))
    } else {
        let info = if lib.starts_with(b"MSFT") {
            crate::msft::lookup(lib, &iid)
        } else {
            crate::sltg::lookup(lib, &iid)
        }
        .ok_or(INVALID)?;
        crate::automation_abi::encode(&iid, &info)
    }
    .ok_or(INVALID)?;
    response.extend_from_slice(&(abi.len() as u32).to_le_bytes());
    response.extend_from_slice(&abi);
    Ok(())
}

#[cfg(test)]
#[test]
fn type_info_names_fit_payload_with_terminators() {
    let mut payload = vec![0; 8187];
    for bad in ["", "A\0B", "A B", "é", "ABCDE"] {
        assert!(append_method_name(&mut payload, bad).is_none());
        assert_eq!(payload.len(), 8187);
    }
    assert_eq!(append_method_name(&mut payload, "Read"), Some(()));
    assert_eq!(&payload[8187..], b"Read\0");
    assert!(append_method_name(&mut payload, "x").is_none());
}
