//! Keeps the keyboard at a choice whose use builds all pages again, such as the
//! accent colour. The focus goes to the new control of what is chosen now.
use alloc::vec::Vec;
use libanyui_client as ui;

#[derive(Clone, Copy)]
pub enum Choice {
    Design,
    Accent,
}

/// The controls of each choice, and whether it is the chosen one
static mut CONTROLS: [Vec<(u32, bool)>; 2] = [Vec::new(), Vec::new()];

fn controls() -> &'static mut [Vec<(u32, bool)>; 2] {
    unsafe { &mut *core::ptr::addr_of_mut!(CONTROLS) }
}

pub fn add(choice: Choice, id: u32, chosen: bool) {
    controls()[choice as usize].push((id, chosen));
}

/// Before the page is built anew
pub fn forget() {
    controls().iter_mut().for_each(Vec::clear);
}

/// Before the pages go: which choice has the focus
pub fn leave() -> Option<usize> {
    controls().iter().position(|c| c.iter().any(|&(id, _)| ui::Control::from_id(id).has_focus()))
}

/// After the page is there again
pub fn come_back(choice: Option<usize>) {
    let chosen = choice.and_then(|n| controls()[n].iter().find(|c| c.1));
    if let Some(&(id, _)) = chosen {
        ui::Control::from_id(id).focus();
    }
}
