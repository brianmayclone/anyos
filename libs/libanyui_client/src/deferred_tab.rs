//! A text field can wait briefly for the result of Tab navigation.
use crate::Control;

type Dispatch = extern "C" fn(u32, u32) -> u32;

/// A pending Tab decision on the UI thread. Dropping it discards held keys.
#[must_use]
pub struct DeferredTab {
    token: u32,
    dispatch: Dispatch,
    thread: core::marker::PhantomData<alloc::rc::Rc<()>>,
}

impl Control {
    /// Only available inside a reserved text field Tab callback.
    /// Older libraries and the host stub return None.
    pub fn defer_tab(&self) -> Option<DeferredTab> {
        #[cfg(feature = "host")]
        return None;
        #[cfg(not(feature = "host"))]
        {
            let dispatch = crate::lib().deferred_tab?;
            let token = dispatch(0, self.id);
            (token != 0).then_some(DeferredTab {
                token,
                dispatch,
                thread: core::marker::PhantomData,
            })
        }
    }
}

impl DeferredTab {
    /// Check before acting on an asynchronous result.
    pub fn is_valid(&self) -> bool {
        (self.dispatch)(1, self.token) != 0
    }

    /// Call immediately before changing focus synchronously.
    pub fn begin_resume(&self) -> bool {
        (self.dispatch)(2, self.token) != 0
    }

    /// Deliver the held keys to the resulting focus on the next event pass.
    pub fn resume(mut self) -> bool {
        let ok = (self.dispatch)(3, self.token) != 0;
        if ok {
            self.token = 0;
        }
        ok
    }
}

impl Drop for DeferredTab {
    fn drop(&mut self) {
        if self.token != 0 {
            (self.dispatch)(4, self.token);
        }
    }
}
