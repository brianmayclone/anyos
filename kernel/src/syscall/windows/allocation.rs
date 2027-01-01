//! Private virtual memory allocation and release for NT system calls.
use super::{
    current_process_pd, page_protection, placeholders, read_user_u64, restrict, stack_arg,
    write_user_u64, SyscallRegs, NT_CURRENT_PROCESS, PAGE_SIZE, STATUS_ACCESS_VIOLATION,
    STATUS_CONFLICTING_ADDRESSES, STATUS_DYNAMIC_CODE_BLOCKED, STATUS_INVALID_HANDLE,
    STATUS_INVALID_PARAMETER, STATUS_NO_MEMORY, STATUS_SUCCESS, WXE_PROCESSES,
};

pub(super) fn nt_allocate_virtual_memory(
    regs: &SyscallRegs,
    process_handle: u64,
    base_address_ptr: u64,
    _zero_bits: u64,
    region_size_ptr: u64,
) -> u32 {
    if process_handle != 0 && process_handle != NT_CURRENT_PROCESS {
        return STATUS_INVALID_HANDLE;
    }
    use crate::memory::vma::reservation;
    let kind = stack_arg(regs, 5).unwrap_or(0) as u32;
    let protect = page_protection(stack_arg(regs, 6).unwrap_or(0) as u32);
    let (Some(base), Some(size)) = (read_user_u64(base_address_ptr), read_user_u64(region_size_ptr)) else {
        return STATUS_ACCESS_VIOLATION;
    };
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return STATUS_INVALID_HANDLE };
    let narrow = crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    if narrow && (base > u32::MAX as u64 || size > (1u64 << 32) - base) {
        return STATUS_INVALID_PARAMETER;
    }
    // A null address leaves placement to the OS. A commit without an
    // address therefore creates a fresh reservation, never a recommit.
    let top_down = kind & 0x10_0000 != 0; // MEM_TOP_DOWN: placement only
    let kind = kind & !0x10_0000;
    let kind = if base == 0 && kind == 0x1000 { 0x3000 } else { kind };
    if kind == 0x80000 && !top_down { // MEM_RESET is mutually exclusive with allocation flags.
        if !matches!(protect, 1 | 2 | 4 | 8 | 0x10 | 0x20 | 0x40 | 0x80) {
            return STATUS_INVALID_PARAMETER;
        }
        let Some((start, length)) = reservation::reset(pd, base, size) else {
            return STATUS_INVALID_PARAMETER;
        };
        return if write_user_u64(base_address_ptr, start) && write_user_u64(region_size_ptr, length) {
            STATUS_SUCCESS
        } else { STATUS_ACCESS_VIOLATION };
    }
    // Runtimes seal initialized private pages by re-committing them as
    // PAGE_READONLY, and compilers of both widths need pages for code. The
    // reservation layer updates both resident page permissions and the policy
    // used on subsequent demand faults. PAGE_WRITECOPY belongs to mapped
    // views, not to private memory.
    let supported = matches!(protect, 1 | 2 | 4 | 0x10 | 0x20 | 0x40);
    if restrict::code_blocked(protect) {
        return STATUS_DYNAMIC_CODE_BLOCKED;
    }
    let placeholder = kind == 0x42000 && protect == 1;
    let replace = matches!(kind, 0x6000 | 0x7000) && !top_down && base != 0;
    if placeholder || replace {
        if let Err(status) = placeholders::arguments(base_address_ptr, region_size_ptr, base, size, replace, narrow) {
            return status;
        }
    }
    if size == 0 || !(placeholder || replace || matches!(kind, 0x1000 | 0x2000 | 0x3000)) || !supported {
        return STATUS_INVALID_PARAMETER;
    }
    let start = if !replace && kind & 0x2000 != 0 { base & !0xffff } else { base & !(PAGE_SIZE - 1) };
    let Some(limit) = base.checked_add(size).and_then(|v| v.checked_add(PAGE_SIZE - 1)) else {
        return STATUS_INVALID_PARAMETER;
    };
    let aligned = (limit & !(PAGE_SIZE - 1)) - start;
    let new_allocation = base == 0 || kind & 0x2000 != 0;
    let addr = if new_allocation {
        let preferred = (base != 0).then_some(start);
        if preferred.is_some() {
            let Some(proc_pd) = current_process_pd() else { return STATUS_INVALID_HANDLE };
            let table = WXE_PROCESSES.lock();
            let Some(proc) = table.iter().find(|p| p.pd == proc_pd) else { return STATUS_INVALID_HANDLE };
            if proc.modules.iter().any(|m| m.base < start + aligned && start < m.base + m.size as u64) {
                return STATUS_INVALID_PARAMETER;
            }
        }
        let result = if placeholder {
            reservation::reserve_placeholder(pd, preferred, aligned, narrow, top_down)
        } else if replace {
            reservation::replace_placeholder(pd, start, aligned, protect, kind & 0x1000 != 0).then_some(start)
        } else {
            reservation::reserve(pd, preferred, aligned, protect, kind & 0x1000 != 0, narrow, top_down)
        };
        let Some(addr) = result else {
            // Programs ask for a place near their code and then for any other.
            let taken = preferred.is_some() && !reservation::over_limit(pd, start, start + aligned);
            return if taken { STATUS_CONFLICTING_ADDRESSES } else { STATUS_NO_MEMORY };
        };
        addr
    } else if kind == 0x1000 && reservation::commit(pd, start, start + aligned, protect) {
        start
    } else if kind == 0x1000 && reservation::over_limit(pd, start, start + aligned) {
        return STATUS_NO_MEMORY;
    } else {
        return STATUS_INVALID_PARAMETER;
    };
    if !write_user_u64(base_address_ptr, addr) || !write_user_u64(region_size_ptr, aligned) {
        if replace { reservation::free_placeholder(pd, addr, 0, 0x8002); }
        else if new_allocation { reservation::release(pd, addr); }
        return STATUS_ACCESS_VIOLATION;
    }
    STATUS_SUCCESS
}

pub(super) fn nt_free_virtual_memory(
    process_handle: u64,
    base_address_ptr: u64,
    region_size_ptr: u64,
    free_type: u64,
) -> u32 {
    if process_handle != 0 && process_handle != NT_CURRENT_PROCESS {
        return STATUS_INVALID_HANDLE;
    }
    let (Some(base), Some(size)) = (read_user_u64(base_address_ptr), read_user_u64(region_size_ptr)) else {
        return STATUS_ACCESS_VIOLATION;
    };
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return STATUS_INVALID_HANDLE };
    use crate::memory::vma::reservation;
    if matches!(free_type as u32, 0x8001 | 0x8002) && !placeholders::writable(base_address_ptr, region_size_ptr, base, size) {
        return STATUS_ACCESS_VIOLATION;
    }
    let (address, length) = match free_type as u32 {
        f @ (0x8001 | 0x8002) if reservation::free_placeholder(pd, base, size, f) => (0, 0),
        0x8000 if size == 0 && reservation::release(pd, base) => (0, 0),
        0x4000 => match reservation::decommit(pd, base, size) {
            Some(range) => range,
            None => return STATUS_INVALID_PARAMETER,
        },
        _ => return STATUS_INVALID_PARAMETER,
    };
    if !write_user_u64(base_address_ptr, address) || !write_user_u64(region_size_ptr, length) {
        return STATUS_ACCESS_VIOLATION;
    }
    STATUS_SUCCESS
}
