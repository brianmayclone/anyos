// SPDX-License-Identifier: MIT
//! Resources that several devices of one program have open. They are in the same address
//! space, so each opening is only more handles for the same allocations of the engine.
use super::{Kind, Program, Result, Thing, INVALID_PARAMETER, NO_MEMORY, STATE};
use super::super::sharing::{Shared, Sharing};
use alloc::{sync::Arc, vec::Vec};

impl Sharing for Program<'_> {
    fn share(&self, device: u32, resource: u32, what: Shared) -> Result<u32> {
        let (luid, _) = self.device(device)?;
        let mut state = STATE.lock();
        let Thing { luid: on, kind: Kind::Resource(list), .. } = state.get(self.owner, resource)? else { return Err(INVALID_PARAMETER) };
        if *on != luid {
            return Err(INVALID_PARAMETER);
        }
        // Another thread may have destroyed one of them already.
        let ids: Vec<u32> = list.iter().map(|n| state.allocation(self.owner, luid, *n)).collect::<Result<_>>()?;
        let name = state.fresh();
        if state.names.add(name, self.owner, luid, what, &ids) { Ok(name) } else { Err(NO_MEMORY) }
    }
    fn shared(&self, device: u32, name: u32) -> Result<Arc<Shared>> {
        let (luid, _) = self.device(device)?;
        STATE.lock().names.get(name, self.owner, luid).map(|(what, _)| what.clone()).ok_or(INVALID_PARAMETER)
    }
    fn open_shared(&self, device: u32, name: u32) -> Result<(u32, Vec<u32>)> {
        let (luid, _) = self.device(device)?;
        let mut state = STATE.lock();
        // Another thread may have ended the device, and would not find these handles.
        state.get(self.owner, device)?;
        let (_, ids) = state.names.get(name, self.owner, luid).ok_or(INVALID_PARAMETER)?;
        let mut handles = Vec::new();
        let result = ids.into_iter().try_for_each(|id| {
            handles.push(state.add(self.owner, luid, device, Kind::Allocation { id, seen: None, locks: 0 })?);
            Ok(())
        });
        let result = result.and_then(|_| state.add(self.owner, luid, device, Kind::Resource(handles.clone())));
        match result {
            Ok(resource) => {
                state.names.opened(name);
                Ok((resource, handles))
            }
            Err(why) => {
                state.things.retain(|t| t.owner != self.owner || !handles.contains(&t.number));
                Err(why)
            }
        }
    }
}
