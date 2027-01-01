// SPDX-License-Identifier: MIT
//! Mutexes, semaphores, older fences and events of programs. They belong to a device and go
//! with it.
use super::{on, later, Busy, Form, Item, Kind, Luid, Object, Program, Render, Result, State, INVALID_PARAMETER, STATE};
use super::super::objects::{How, Objects};
use super::super::engine::Sound;
use alloc::{sync::Arc, vec::Vec};

impl Objects for Program<'_> {
    fn create_object(&self, device: u32, object: Object) -> Result<u32> {
        let (luid, program) = self.device(device)?;
        let id = on(luid, move |e| e.add_object(program, object))?;
        self.new_object(luid, device, id, if matches!(object, Object::Fence { .. }) { Form::Fence } else { Form::Gate })
    }
    fn create_event(&self, device: u32, event: u64) -> Result<u32> {
        let (luid, program) = self.device(device)?;
        // Or the card could go between the two, and nobody would set the event.
        let _busy = Busy::with(luid, self.owner)?;
        let sound = self.event(luid, event)?;
        let id = on(luid, move |e| e.add_event(program, sound))?;
        self.new_object(luid, device, id, Form::Event)
    }
    fn tell(&self, contexts: &[u32], event: u64) -> Result<()> {
        let (luid, program, contexts) = self.contexts(contexts)?;
        let _busy = Busy::with(luid, self.owner)?;
        let sound = self.event(luid, event)?;
        on(luid, move |e| e.tell(program, &contexts, sound))
    }
    fn watch(&self, device: u32, list: &[(u32, u64)], any: bool, event: u64) -> Result<()> {
        let (luid, program) = self.device(device)?;
        let list = self.fences(luid, list)?;
        // As in `create_event`
        let _busy = Busy::with(luid, self.owner)?;
        let sound = self.event(luid, event)?;
        on(luid, move |e| e.watch(program, list, any, sound))
    }
    fn destroy_object(&self, object: u32) -> Result<()> {
        let taken = STATE.lock().take(self.owner, object, |k| matches!(k, Kind::Object { .. }));
        match taken {
            Ok(thing) => {
                let Kind::Object { id, .. } = thing.kind else { return Err(INVALID_PARAMETER) };
                on(thing.luid, move |e| Ok(e.remove_object(id)))
            }
            Err(_) => self.destroy_fence(object),
        }
    }
    fn queue_objects(&self, context: u32, list: &[u32], value: Option<u64>, signal: Option<How>) -> Result<()> {
        let (luid, program, id) = self.context(context)?;
        let items: Vec<Item> = {
            let state = STATE.lock();
            list.iter().map(|number| self.item(&state, luid, *number, value, signal)).collect::<Result<_>>()?
        };
        on(luid, move |e| e.push_all(program, id, &items))
    }
}
impl Program<'_> {
    fn new_object(&self, luid: Luid, device: u32, id: u32, form: Form) -> Result<u32> {
        let made = STATE.lock().add(self.owner, luid, device, Kind::Object { id, form });
        made.inspect_err(|_| later(luid, move |e| e.remove_object(id)))
    }
    /// The event behind a handle of the program. From here on it is set as well when the
    /// card goes, also if its engine cannot do that any more.
    fn event(&self, luid: Luid, handle: u64) -> Result<Arc<dyn Sound>> {
        let sound = self.user.event(handle)?;
        STATE.lock().sounds.add(luid, &sound);
        Ok(sound)
    }
    /// What stands in a queue for this object of the program
    pub(super) fn item(&self, state: &State, luid: Luid, number: u32, value: Option<u64>, signal: Option<How>) -> Result<Item> {
        let thing = state.get(self.owner, number)?;
        if thing.luid != luid {
            return Err(INVALID_PARAMETER);
        }
        let fence = match thing.kind {
            Kind::Object { id: gate, form: Form::Gate } => {
                return Ok(if signal.is_some() { Item::Give { gate } } else { Item::Take { gate } });
            }
            Kind::Object { id: bell, form: Form::Event } if signal.is_some() => return Ok(Item::Ring { bell }),
            Kind::Object { id, form: Form::Fence } | Kind::Fence { id, of_queue: false, .. } => id,
            _ => return Err(INVALID_PARAMETER),
        };
        let value = value.ok_or(INVALID_PARAMETER)?;
        Ok(match signal {
            Some(How { early, back }) => Item::SignalAs { fence, value, early, back },
            None => Item::Wait { fence, value },
        })
    }
}
