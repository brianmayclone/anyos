//! The anyUI file dialog for OPENFILENAMEW of 64-bit programs.
use super::*;
use crate::fs::{file::FileType, vfs};

const INIT: u32 = 2;
const INVALID_NAME: u32 = 0x3002;
const TOO_SMALL: u32 = 0x3003;
const ALLOW_MULTISELECT: u32 = 0x200;
const OVERWRITE_PROMPT: u32 = 2;
const EXPLORER: u32 = 0x8_0000;
const FORCE_SHOW_HIDDEN: u32 = 0x1000_0000;
/// All file types of one dialog together, in characters.
const TYPES: usize = 65536;
/// Room for the paths of several files.
const ANSWER: usize = 128 * 1024;

fn is_folder(path: &str) -> bool {
    vfs::stat(path).is_ok_and(|s| s.file_type == FileType::Directory)
}

/// The folder to begin in: that of the file name, otherwise the wish of the program.
fn first_folder(initial: &str, wish: u64) -> String {
    let of_name = initial.rfind(['/', '\\']).map(|at| String::from(&initial[..=at]));
    let wish = || (wish != 0).then(|| read_user_utf16_z(wish, 512)).flatten().filter(|w| !w.is_empty());
    [of_name, wish()].into_iter().flatten()
        .filter_map(|folder| dos_path_to_native(&folder))
        .map(|folder| if folder.len() > 1 { folder.trim_end_matches('/').into() } else { folder })
        .find(|folder: &String| is_folder(folder))
        .unwrap_or_default()
}

/// The labels and the patterns of the file types.
fn patterns(mut addr: u64) -> Option<(Vec<String>, Vec<String>)> {
    let (mut labels, mut list) = (Vec::new(), Vec::new());
    let mut room = TYPES;
    if addr == 0 {
        return Some((labels, list));
    }
    // Each entry is a display string and a wildcard pattern, both terminated.
    for _ in 0..=256 {
        // Qt includes the complete list of media extensions in the label.
        // Count its terminator against the same UTF-16 budget as the pattern.
        let label = files::terminated(addr, room.max(1) * 2, true)?;
        if label.len() == 2 {
            return Some((labels, list));
        }
        addr = addr.checked_add(label.len() as u64)?;
        let units: Vec<u16> = label.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        labels.push(String::from_utf16_lossy(&units));
        // An editor names the endings of all its languages in one type.
        room = room.checked_sub(label.len() / 2)?;
        let pattern = read_user_utf16_z(addr, room.min(8 * MAX_WXE_STRING))?;
        let length = pattern.encode_utf16().count() + 1;
        room = room.checked_sub(length)?;
        addr = addr.checked_add(length as u64 * 2)?;
        list.push(pattern);
    }
    None
}

pub(super) fn choose(s: WindowState, surface: &Surface, ptr: u64, op: u32) -> Result<bool, u32> {
    if super::super::background::refuses_question() {
        return Err(INIT);
    }
    let save = op == SAVE_FILE_W;
    // Snapshot the shared prefix once, before entering the native event loop.
    let bytes = helpers::copy_user_bytes(ptr, 112, 112).ok_or(INIT)?;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let addr = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    let folders = !save && word(0) == FOLDER_REQUEST;
    if !folders && !matches!(word(0), 136 | 152) {
        return Err(1);
    }
    let file = addr(48);
    let capacity = word(56) as usize;
    let flags = word(96);
    if (addr(8) != 0 && addr(8) != s.shm as u64)
        || file == 0
        || capacity == 0
        || (save && surface.incomplete_edit.load(Ordering::Acquire) != 0)
    {
        return Err(INIT);
    }
    let initial = read_user_utf16_z(file, capacity.min(MAX_WXE_STRING)).ok_or(INVALID_NAME)?;
    let name = initial
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.contains(['*', '?']))
        .unwrap_or("");
    let extension = if addr(104) != 0 {
        read_user_utf16_z(addr(104), 32).ok_or(INVALID_NAME)?
    } else {
        String::new()
    };
    let (labels, filters) = patterns(addr(24)).ok_or(INIT)?;
    // 0 is a type of the user, which anyOS does not have.
    let first_type = word(44).max(1);
    surface
        .dialog_result
        .store(DIALOG_PENDING, Ordering::Relaxed);
    let title = if addr(88) != 0 {
        read_user_utf16_z(addr(88), 256).unwrap_or_default()
    } else {
        String::new()
    };
    // Programs that do not know OFN_EXPLORER expect short names between spaces.
    let several = !save && !folders && flags & (ALLOW_MULTISELECT | EXPLORER) == ALLOW_MULTISELECT | EXPLORER;
    let kind = if folders { DIALOG_FOLDERS } else { DIALOG_FILES }
        | if several { DIALOG_MANY } else { 0 }
        | if save && !extension.is_empty() { DIALOG_COMPLETE } else { 0 }
        | if flags & FORCE_SHOW_HIDDEN != 0 { DIALOG_HIDDEN } else { 0 };
    // A folder to begin in may itself be the choice, and has no name here.
    let folder = first_folder(&initial, addr(80));
    let types = if folders { String::new() } else { filename::types(&labels, &filters) };
    let mut wishes = kind.to_string();
    for field in [&*folder, if folders { "" } else { name }, &*title, "", "", WXE_DRIVE_C_ROOT] {
        wishes.push(DIALOG_FIELD);
        wishes.extend(field.chars().map(|c| if c.is_control() { ' ' } else { c }));
    }
    // The types contain separators of their own.
    wishes.push(DIALOG_FIELD);
    wishes.push_str(&types);
    wishes.push(DIALOG_FIELD);
    wishes.push_str(&first_type.to_string());
    if surface.command.op.load(Ordering::Acquire) != 0 {
        return Err(INIT);
    }
    if request(surface, s.shm, op, &[], &wishes).unwrap_or(0) == 0 {
        return Err(INIT);
    }
    match wait_dialog(s, surface) {
        Some(0) => return Ok(false),
        Some(1) => (),
        _ => return Err(INIT),
    }
    let mut buf = alloc::vec![0; if several { ANSWER } else { 1024 }];
    let answer = surface.command.read_text(&mut buf).ok_or(INVALID_NAME)?;
    let (answer, chosen_type) = answer.split_once(DIALOG_FIELD).unwrap_or((answer, ""));
    let chosen_type = chosen_type.parse::<u32>().ok().filter(|n| (1..=filters.len() as u32).contains(n));
    if several && answer.contains(DIALOG_NEXT) {
        return give_several(answer, ptr, file, capacity, chosen_type);
    }
    let extension = filename::extension_of(&filters, chosen_type.unwrap_or(first_type), &extension);
    let chosen = answer;
    let path =
        filename::selected_path(chosen, if save { &extension } else { "" }).ok_or(INVALID_NAME)?;
    // The dialog can also reach the folders of the user through drive C.
    let path = dos_path_to_native(&path).ok_or(INVALID_NAME)?;
    let matching = chosen_type.or_else(|| filename::select_filter(&path, &filters, word(44)));
    // EM_STREAMOUT has no rich text yet. A program may empty the file before it
    // finds out, so do not hand out the name. The chosen type decides as well
    // as the name. Other formats are the program's own.
    let rich = path.to_ascii_lowercase().ends_with(".rtf")
        || extension.trim_start_matches('.').eq_ignore_ascii_case("rtf");
    if save && surface.command.args()[0] != 0 && rich {
        let _ = dialog(
            s.shm as u64,
            0,
            "Save As",
            "Text with formatting cannot be saved as .rtf yet. Choose another file type.",
        );
        return Ok(false);
    }
    match vfs::stat(&path) {
        Ok(info) if folders && info.file_type == FileType::Directory => (),
        Ok(_) if folders => return Err(INVALID_NAME),
        Ok(info) if info.file_type == FileType::Regular => {
            // The dialog has asked already, but not with the extension added here.
            if save
                && path != chosen
                && flags & OVERWRITE_PROMPT != 0
                && dialog(
                    s.shm as u64,
                    0x104,
                    "Confirm Save As",
                    &alloc::format!("Replace the existing file {}?", path),
                ) != Some(6)
            {
                return Ok(false);
            }
        }
        Err(vfs::FsError::NotFound) if save => {
            let parent = path.rsplit_once('/').ok_or(INVALID_NAME)?.0;
            if !vfs::stat(if parent.is_empty() { "/" } else { parent })
                .is_ok_and(|s| s.file_type == FileType::Directory)
            {
                return Err(INVALID_NAME);
            }
        }
        _ => return Err(INVALID_NAME),
    }
    let title = filename::wide_bytes(path.rsplit('/').next().ok_or(INVALID_NAME)?);
    let path = crt::native_to_dos_path(&path);
    let mut wide = filename::wide_bytes(&path);
    if several {
        wide.extend([0; 2]); // the list of names ends with an empty one
    }
    let has_title = addr(64) != 0 && word(72) != 0;
    if wide.len() / 2 > capacity || (has_title && title.len() / 2 > word(72) as usize) {
        let required = (wide.len() / 2) as u16;
        if !helpers::copy_to_user_bytes(file, &required.to_le_bytes(), 2) {
            return Err(INIT);
        }
        return Err(TOO_SMALL);
    }
    let (offset, ext) = filename::offsets(&path);
    if !helpers::is_user_range_accessible(file, wide.len() as u64)
        || (has_title && !helpers::is_user_range_accessible(addr(64), title.len() as u64))
        || !helpers::is_user_range_accessible(ptr, 112)
        || !helpers::copy_to_user_bytes(file, &wide, wide.len())
        || (has_title && !helpers::copy_to_user_bytes(addr(64), &title, 512))
        || !write_user_u32(ptr + 100, offset as u32 | ((ext as u32) << 16))
        || !write_user_u32(ptr + 44, matching.unwrap_or(word(44).max(1)))
    {
        return Err(INIT);
    }
    Ok(true)
}

/// Writes the folder and the names of several files, see `filename::many`.
fn give_several(answer: &str, ptr: u64, file: u64, capacity: usize, chosen_type: Option<u32>) -> Result<bool, u32> {
    let mut paths = Vec::new();
    for path in answer.split(DIALOG_NEXT) {
        let path = filename::selected_path(path, "").ok_or(INVALID_NAME)?;
        let path = dos_path_to_native(&path).ok_or(INVALID_NAME)?;
        if !vfs::stat(&path).is_ok_and(|s| s.file_type == FileType::Regular)
        {
            return Err(INVALID_NAME);
        }
        paths.push(crt::native_to_dos_path(&path));
    }
    let (bytes, first) = filename::many(&paths).ok_or(INVALID_NAME)?;
    if bytes.len() / 2 > capacity {
        let required = (bytes.len() / 2).min(0xffff) as u16;
        return Err(if helpers::copy_to_user_bytes(file, &required.to_le_bytes(), 2) { TOO_SMALL } else { INIT });
    }
    let written = helpers::copy_to_user_bytes(file, &bytes, bytes.len())
        && write_user_u32(ptr + 100, first as u32)
        && chosen_type.is_none_or(|n| write_user_u32(ptr + 44, n));
    if written { Ok(true) } else { Err(INIT) }
}
