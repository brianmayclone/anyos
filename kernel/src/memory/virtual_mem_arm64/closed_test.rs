//! A page without access is not valid for the processor. Its fault looks like
//! that of a missing page, but no page may be added for it.

use super::*;

pub(crate) fn closed_page_stays_closed() -> Option<bool> {
    const PAGE: u64 = 0x5000_0000;
    const RIGHTS: u64 = PAGE_USER | PAGE_WRITABLE;
    let pd = create_user_page_directory()?;
    let page = VirtAddr::new(PAGE);
    let mut good = false;
    let attached = foreign::attached(pd, || {
        good = demand_page(page, RIGHTS, None) == Some(true) && demand_page(page, RIGHTS, None) == Some(false);
        good &= protect_user_pages(PAGE, PAGE + FRAME_SIZE as u64, 0) && demand_page(page, RIGHTS, None).is_none();
        good &= protect_user_pages(PAGE, PAGE + FRAME_SIZE as u64, 3) && demand_page(page, RIGHTS, None) == Some(false);
        true
    });
    destroy_user_page_directory(pd);
    Some(attached && good)
}
