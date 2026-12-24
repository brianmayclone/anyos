//! What differs between forms of anyOS apps and of Windows Forms.
use super::*;

impl DesignerDocument {
    fn windows(&self) -> bool {
        self.toolkit == Toolkit::WindowsForms
    }

    pub fn property_rows(&self, control: &DesignerControl) -> Vec<&'static str> {
        if self.windows() { windows_forms::property_rows(control) } else { control.property_rows() }
    }

    /// Events of a control and the functions they call, empty without one.
    pub fn event_rows(&self, control: &DesignerControl) -> Vec<(&'static str, String)> {
        if self.windows() {
            return windows_forms::event_rows(control);
        }
        let events = CONTROL_EVENTS.iter().filter(|event| supports_event(control, event));
        events.map(|event| (*event, control.bound_event(event))).collect()
    }

    /// The event that matters most, for a double click on the control.
    pub fn main_event(&self, control: &DesignerControl) -> Option<&'static str> {
        if self.windows() { windows_forms::main_event(control) } else { main_event(control) }
    }

    /// The function an event has or would get.
    pub fn handler_for(&self, control: Option<&DesignerControl>, event: &str) -> String {
        let bound = control.map_or(self.on_load.clone(), |c| c.set_value(event));
        match control {
            _ if self.windows() && !bound.is_empty() => bound,
            _ if self.windows() => windows_forms::usual_handler(&self.form_name, control, event),
            Some(control) => control.property_value(event),
            None => self.form_event_handler("Load"),
        }
    }

    /// Name and text of a new control, and the values the designer shows for it.
    pub(super) fn dress_new(&self, control: &mut DesignerControl) {
        if self.windows() {
            windows_forms::dress_new(control);
        }
    }

    pub fn name_begin(&self, kind: &DesignerControlKind) -> &'static str {
        if self.windows() { windows_forms::name_begin(*kind) } else { default_control_base_name(kind.as_str()) }
    }

    pub(super) fn is_taken(&self, name: &str) -> bool {
        self.reserved.iter().any(|taken| taken == name) || self.controls.iter().any(|c| c.name == name)
    }
}
