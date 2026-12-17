use crate::title_actions::{valid, ActionPage, TitleAction, CMD_SET_TITLE_ACTIONS, MAX_ACTIONS};

#[derive(Default)]
pub(crate) struct TitleBar {
    shm: u32,
    page: u64,
    pub generation: u32,
}

impl Drop for TitleBar {
    fn drop(&mut self) {
        if self.shm != 0 {
            libsyscall::shm_unmap(self.shm);
            libsyscall::shm_destroy(self.shm);
        }
    }
}

/// Publish all buttons at once. Clients keep the page alive until window teardown.
#[no_mangle]
pub extern "C" fn anyui_set_title_actions(id: u32, data: *const TitleAction, count: u32) -> u32 {
    if count as usize > MAX_ACTIONS || data.is_null() && count != 0 {
        return 0;
    }
    let actions = if count == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(data, count as usize) }
    };
    if !valid(actions) {
        return 0;
    }
    let st = crate::state();
    let Some(i) = st.windows.iter().position(|w| *w == id) else {
        return 0;
    };
    let win = &mut st.comp_windows[i];
    let bar = &mut win.title_bar;
    if bar.shm == 0 {
        if actions.is_empty() {
            return 1;
        }
        let id = libsyscall::shm_create(core::mem::size_of::<ActionPage>() as u32);
        if id == 0 {
            return 0;
        }
        let addr = libsyscall::shm_map(id);
        if addr == 0 {
            libsyscall::shm_destroy(id);
            return 0;
        }
        bar.shm = id;
        bar.page = addr;
    }
    bar.generation = bar.generation.wrapping_add(1).max(1);
    unsafe { &*(bar.page as *const ActionPage) }.publish(bar.generation, actions);
    libsyscall::evt_chan_emit(
        st.channel_id,
        &[
            CMD_SET_TITLE_ACTIONS,
            win.window_id,
            libsyscall::get_tid(),
            bar.shm,
            bar.generation,
        ],
    );
    1
}
