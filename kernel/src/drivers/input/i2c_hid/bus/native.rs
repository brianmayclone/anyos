//! A controller shared by all clients on one bus. Saving firmware settings
//! also reads registers, so defer it until the first permitted access.
pub(super) struct Native<C> {
    controller: C,
    restore_pending: bool,
}

impl<C> Native<C> {
    pub(super) fn new(controller: C, restore_pending: bool) -> Self {
        Self { controller, restore_pending }
    }

    /// Called inside the firmware grant for arbitrated controllers.
    pub(super) fn access(&mut self, restore: impl FnOnce(&mut C)) -> &mut C {
        if self.restore_pending {
            restore(&mut self.controller);
            self.restore_pending = false;
        }
        &mut self.controller
    }
}
