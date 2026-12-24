//! A form: its controls, their properties and places. The files beside this one
//! hold what is generated from it.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

mod events;
mod files;
mod js_code;
mod kind;
mod paged;
mod rust_code;
mod rust_import;
mod toolkit;
mod values;
pub mod windows_forms;

pub use events::*;
pub use files::*;
pub use js_code::*;
pub use kind::*;
pub use paged::*;
pub use rust_code::*;
pub use rust_import::*;
pub use values::*;

const FORM_PROPERTIES: &[&str] = &["Title", "Width", "Height", "BackgroundColor"];
const MIN_FORM_SIZE: u32 = 160;
const MAX_FORM_SIZE: u32 = 4096;
const MIN_CONTROL_SIZE: u32 = 1;
const MAX_CONTROL_SIZE: u32 = 2048;
const MIN_CONTROL_POS: i32 = -4096;
const MAX_CONTROL_POS: i32 = 4096;

#[derive(Clone, Debug)]
pub struct DesignerProperty {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct DesignerControl {
    pub name: String,
    pub kind: DesignerControlKind,
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub properties: Vec<DesignerProperty>,
}

impl DesignerControl {
    pub fn event_name(&self) -> String {
        format!("{}_click", self.name)
    }

    pub fn property_rows(&self) -> Vec<&'static str> {
        let own = ["Name"].iter().chain(self.kind.property_names());
        own.chain(PLACE_PROPERTIES).copied().collect()
    }

    /// The function an event calls, if there is one.
    pub fn bound_event(&self, event: &str) -> String {
        event_handler_bindings(self)
            .into_iter()
            .find(|(name, _)| same_property(name, event))
            .map(|(_, handler)| handler)
            .unwrap_or_default()
    }

    /// Sides of the parent the control keeps its distance to, `anchor::*`.
    pub fn sides(&self) -> u32 {
        super::designer_arrange::parse_sides(&self.property_value("Anchor"))
    }

    pub fn property_value(&self, property_name: &str) -> String {
        match normalized_property(property_name) {
            "name" => self.name.clone(),
            "text" => self.text.clone(),
            "x" => format!("{}", self.x),
            "y" => format!("{}", self.y),
            "width" => format!("{}", self.width),
            "height" => format!("{}", self.height),
            "items" => choice_items(self),
            "onclick" => self.custom_or_default_event(property_name, "Click"),
            "ondoubleclick" => self.custom_or_default_event(property_name, "DoubleClick"),
            "onchanged" => self.custom_or_default_event(property_name, "Changed"),
            "onsubmit" => self.custom_or_default_event(property_name, "Submit"),
            _ => self
                .properties
                .iter()
                .find(|property| same_property(&property.name, property_name))
                .map(|property| property.value.clone())
                .unwrap_or_else(|| default_property_value(&self.kind, property_name)),
        }
    }

    /// What is set, without a value that stands for nothing.
    pub fn set_value(&self, property_name: &str) -> String {
        let property = self.properties.iter().find(|property| same_property(&property.name, property_name));
        property.map(|property| property.value.clone()).unwrap_or_default()
    }

    pub fn event_name_for(&self, event_name: &str) -> String {
        format!("{}_{}", self.name, event_name.to_ascii_lowercase())
    }

    fn custom_or_default_event(&self, property_name: &str, event_name: &str) -> String {
        self.properties
            .iter()
            .find(|property| same_property(&property.name, property_name))
            .map(|property| property.value.clone())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| self.event_name_for(event_name))
    }

    pub(super) fn set_custom_property(&mut self, property_name: &str, value: &str) {
        if let Some(property) = self
            .properties
            .iter_mut()
            .find(|property| same_property(&property.name, property_name))
        {
            property.value = String::from(value);
            return;
        }
        self.properties.push(DesignerProperty {
            name: String::from(property_name),
            value: String::from(value),
        });
    }

    pub fn parent_name(&self) -> Option<&str> {
        self.properties
            .iter()
            .find(|property| same_property(&property.name, "Parent"))
            .map(|property| property.value.as_str())
            .filter(|value| !value.is_empty())
    }

    pub fn page_index(&self) -> u32 {
        self.properties
            .iter()
            .find(|property| same_property(&property.name, "PageIndex"))
            .and_then(|property| parse_u32(&property.value))
            .unwrap_or(0)
    }

    pub(super) fn set_parent_name(&mut self, parent_name: Option<&str>) {
        self.properties.retain(|property| !same_property(&property.name, "Parent"));
        if let Some(parent_name) = parent_name {
            self.set_custom_property("Parent", parent_name);
        }
    }

    pub(super) fn set_page_index(&mut self, page_index: Option<u32>) {
        self.properties.retain(|property| !same_property(&property.name, "PageIndex"));
        if let Some(page_index) = page_index {
            self.set_custom_property("PageIndex", &format!("{}", page_index));
        }
    }
}

/// What the form is made with.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Toolkit {
    #[default]
    AnyUi,
    WindowsForms,
}

#[derive(Clone, Debug)]
pub struct DesignerDocument {
    pub toolkit: Toolkit,
    /// The text of the file this form was read from, for forms that are changed
    /// in place.
    pub source: String,
    /// Names that are taken by something else than a control.
    pub reserved: Vec<String>,
    pub form_name: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// `#AARRGGBB`, or empty for the colour of the system's windows.
    pub background: String,
    /// Function called when the form is ready, or empty.
    pub on_load: String,
    pub controls: Vec<DesignerControl>,
}

impl DesignerDocument {
    pub fn default_form(form_name: &str) -> Self {
        let mut controls = Vec::new();
        controls.push(DesignerControl {
            name: String::from("label_title"),
            kind: DesignerControlKind::Label,
            text: String::from("Title"),
            x: 24,
            y: 24,
            width: 220,
            height: 24,
            properties: Vec::new(),
        });
        controls.push(DesignerControl {
            name: String::from("button_ok"),
            kind: DesignerControlKind::Button,
            text: String::from("OK"),
            x: 24,
            y: 64,
            width: 96,
            height: 30,
            properties: Vec::new(),
        });
        Self { controls, ..Self::empty(form_name) }
    }

    pub fn empty(form_name: &str) -> Self {
        Self {
            toolkit: Toolkit::AnyUi,
            source: String::new(),
            reserved: Vec::new(),
            form_name: String::from(form_name),
            title: String::from(form_name),
            width: 640,
            height: 420,
            background: String::new(),
            on_load: String::new(),
            controls: Vec::new(),
        }
    }

    pub fn parse(data: &str) -> Self {
        let mut doc = Self::default_form("Form");
        doc.controls.clear();
        for line in data.split('\n') {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "anycode-designer-v1" {
                continue;
            }
            if trimmed.starts_with("form ") {
                doc.form_name = attr(trimmed, "name").unwrap_or_else(|| doc.form_name.clone());
                doc.title = attr(trimmed, "title").unwrap_or_else(|| doc.title.clone());
                doc.width = attr_u32(trimmed, "width", doc.width);
                doc.height = attr_u32(trimmed, "height", doc.height);
                doc.background = attr(trimmed, "background").unwrap_or_default();
                doc.on_load = attr(trimmed, "load").unwrap_or_default();
            } else if trimmed.starts_with("control ") {
                doc.controls.push(DesignerControl {
                    name: attr(trimmed, "name").unwrap_or_else(|| String::from("control")),
                    kind: DesignerControlKind::from_str(
                        &attr(trimmed, "kind").unwrap_or_else(|| String::from("Button")),
                    ),
                    text: attr(trimmed, "text").unwrap_or_default(),
                    x: attr_i32(trimmed, "x", 0),
                    y: attr_i32(trimmed, "y", 0),
                    width: attr_u32(trimmed, "width", 100),
                    height: attr_u32(trimmed, "height", 28),
                    properties: Vec::new(),
                });
            } else if trimmed.starts_with("property ") {
                let control_name = attr(trimmed, "control").unwrap_or_default();
                let property_name = attr(trimmed, "name").unwrap_or_default();
                let value = attr(trimmed, "value").unwrap_or_default();
                if let Some(control) = doc
                    .controls
                    .iter_mut()
                    .find(|control| control.name == control_name)
                {
                    control.set_custom_property(&property_name, &value);
                }
            }
        }
        doc.normalize_layout();
        doc
    }

    pub fn normalize_layout(&mut self) {
        self.width = clamp_u32(self.width, MIN_FORM_SIZE, MAX_FORM_SIZE);
        self.height = clamp_u32(self.height, MIN_FORM_SIZE, MAX_FORM_SIZE);
        for control in &mut self.controls {
            control.x = clamp_i32(control.x, MIN_CONTROL_POS, MAX_CONTROL_POS);
            control.y = clamp_i32(control.y, MIN_CONTROL_POS, MAX_CONTROL_POS);
            control.width = clamp_u32(control.width, MIN_CONTROL_SIZE, MAX_CONTROL_SIZE);
            control.height = clamp_u32(control.height, MIN_CONTROL_SIZE, MAX_CONTROL_SIZE);
        }
    }

    pub fn form_property_rows() -> &'static [&'static str] {
        FORM_PROPERTIES
    }

    pub fn form_property_value(&self, property_name: &str) -> String {
        match normalized_property(property_name) {
            "name" => self.form_name.clone(),
            "title" => self.title.clone(),
            "width" => format!("{}", self.width),
            "height" => format!("{}", self.height),
            "background_color" => self.background.clone(),
            _ => String::new(),
        }
    }

    pub fn form_event_handler(&self, event_name: &str) -> String {
        format!(
            "{}_{}",
            to_module_name(&self.form_name),
            event_name.to_ascii_lowercase()
        )
    }

    pub fn update_form_property(
        &mut self,
        property_name: &str,
        value: &str,
    ) -> Result<(), &'static str> {
        match normalized_property(property_name) {
            "name" => {
                if !is_valid_form_name(value) {
                    return Err("Form name must be a Rust type name");
                }
                self.form_name = String::from(value);
            }
            "title" => self.title = String::from(value),
            "width" => {
                let width = parse_u32(value).ok_or("Width must be a number")?;
                if !(MIN_FORM_SIZE..=MAX_FORM_SIZE).contains(&width) {
                    return Err("Width is outside the supported designer range");
                }
                self.resize_form(width, self.height);
            }
            "height" => {
                let height = parse_u32(value).ok_or("Height must be a number")?;
                if !(MIN_FORM_SIZE..=MAX_FORM_SIZE).contains(&height) {
                    return Err("Height is outside the supported designer range");
                }
                self.resize_form(self.width, height);
            }
            "background_color" => {
                if !value.is_empty() {
                    validate_argb_color(value)?;
                }
                self.background = String::from(value);
            }
            _ => return Err("Unknown form property"),
        }
        Ok(())
    }

    pub fn to_designer_metadata(&self) -> String {
        let mut out = String::from("anycode-designer-v1\n");
        out.push_str(&format!(
            "form name=\"{}\" title=\"{}\" width={} height={} background=\"{}\" load=\"{}\"\n",
            escape(&self.form_name),
            escape(&self.title),
            self.width,
            self.height,
            escape(&self.background),
            escape(&self.on_load)
        ));
        for control in &self.controls {
            out.push_str(&format!(
                "control name=\"{}\" kind=\"{}\" text=\"{}\" x={} y={} width={} height={}\n",
                escape(&control.name),
                control.kind.as_str(),
                escape(&control.text),
                control.x,
                control.y,
                control.width,
                control.height
            ));
            for property in &control.properties {
                out.push_str(&format!(
                    "property control=\"{}\" name=\"{}\" value=\"{}\"\n",
                    escape(&control.name),
                    escape(&property.name),
                    escape(&property.value)
                ));
            }
        }
        out
    }

    /// Functions already connected keep their names, the program has them.
    fn rename_control(&mut self, old: &str, new: &str) -> Result<(), &'static str> {
        if old == new {
            return Ok(());
        }
        if !is_valid_control_name(new) {
            return Err("The name may contain letters, digits and _ and starts with a letter");
        }
        if self.controls.iter().any(|control| control.name != old && control.name.eq_ignore_ascii_case(new)) {
            return Err("Another control has this name");
        }
        if self.reserved.iter().any(|taken| taken == new) {
            return Err("Another control has this name");
        }
        // Buttons of anyOS are connected without a word about it.
        let windows = self.toolkit == Toolkit::WindowsForms;
        for control in &mut self.controls {
            if control.name == old {
                let bound = if windows { Vec::new() } else { event_handler_bindings(control) };
                for (event, handler) in bound {
                    control.set_custom_property(&event, &handler);
                }
                control.name = String::from(new);
            } else if control.parent_name() == Some(old) {
                control.set_parent_name(Some(new));
            }
        }
        Ok(())
    }

    pub fn update_control_property(
        &mut self,
        control_name: &str,
        property_name: &str,
        value: &str,
    ) -> Result<(), &'static str> {
        let Some(control) = self
            .controls
            .iter_mut()
            .find(|control| control.name == control_name)
        else {
            return Err("Designer control not found");
        };
        match normalized_property(property_name) {
            "name" => return self.rename_control(control_name, value),
            "text" => control.text = String::from(value),
            "x" => {
                let x = parse_i32(value).ok_or("X must be a number")?;
                if !(MIN_CONTROL_POS..=MAX_CONTROL_POS).contains(&x) {
                    return Err("X is outside the supported designer range");
                }
                control.x = x;
            }
            "y" => {
                let y = parse_i32(value).ok_or("Y must be a number")?;
                if !(MIN_CONTROL_POS..=MAX_CONTROL_POS).contains(&y) {
                    return Err("Y is outside the supported designer range");
                }
                control.y = y;
            }
            "width" => {
                let width = parse_u32(value).ok_or("Width must be a number")?;
                if !(MIN_CONTROL_SIZE..=MAX_CONTROL_SIZE).contains(&width) {
                    return Err("Width is outside the supported designer range");
                }
                let old = (control.width, control.height);
                control.width = width;
                self.content_resized(control_name, old);
            }
            "height" => {
                let height = parse_u32(value).ok_or("Height must be a number")?;
                if !(MIN_CONTROL_SIZE..=MAX_CONTROL_SIZE).contains(&height) {
                    return Err("Height is outside the supported designer range");
                }
                let old = (control.width, control.height);
                control.height = height;
                self.content_resized(control_name, old);
            }
            "text_color" | "background_color" | "border_color" => {
                if value.is_empty() {
                    control.properties.retain(|property| !same_property(&property.name, property_name));
                } else {
                    validate_argb_color(value)?;
                    control.set_custom_property(property_name, value);
                }
            }
            "onclick" | "ondoubleclick" | "onchanged" | "onsubmit" => {
                if !is_valid_control_name(value) {
                    return Err("Event handler must be a valid function name");
                }
                control.set_custom_property(property_name, value);
            }
            _ => control.set_custom_property(property_name, value),
        }
        self.settle();
        Ok(())
    }

    pub fn add_control(
        &mut self,
        kind_name: &str,
        x: i32,
        y: i32,
        parent_name: Option<&str>,
        page_index: Option<u32>,
    ) -> Result<String, &'static str> {
        let kind = DesignerControlKind::from_str(kind_name);
        let name = self.next_control_name(self.name_begin(&kind));
        let (width, height) = default_control_size(&kind);
        let text = default_control_text(&kind, &name);
        let (x, y, width, height) = self.fit_bounds_to_container(parent_name, x, y, width, height);
        let mut control = DesignerControl {
            name: name.clone(),
            kind,
            text,
            x,
            y,
            width,
            height,
            properties: Vec::new(),
        };
        self.dress_new(&mut control);
        control.set_parent_name(parent_name);
        control.set_page_index(page_index);
        self.controls.push(control);
        self.normalize_layout();
        Ok(name)
    }

    pub fn set_control_bounds(
        &mut self,
        control_name: &str,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<(), &'static str> {
        let parent_name = self
            .controls
            .iter()
            .find(|control| control.name == control_name)
            .and_then(|control| control.parent_name())
            .map(String::from);
        let (x, y, width, height) =
            self.fit_bounds_to_container(parent_name.as_deref(), x, y, width, height);
        let Some(control) = self
            .controls
            .iter_mut()
            .find(|control| control.name == control_name)
        else {
            return Err("Designer control not found");
        };
        control.x = x;
        control.y = y;
        let old = (control.width, control.height);
        control.width = width;
        control.height = height;
        self.content_resized(control_name, old);
        Ok(())
    }

    pub fn control_property_value(&self, control_name: &str, property_name: &str) -> String {
        self.controls
            .iter()
            .find(|control| control.name == control_name)
            .map(|control| control.property_value(property_name))
            .unwrap_or_default()
    }

    pub fn control_absolute_bounds(&self, control_name: &str) -> Option<(i32, i32, u32, u32)> {
        self.control_absolute_bounds_inner(control_name, 0)
    }

    pub fn control_parent_page_index_at_form(
        &self,
        parent_name: &str,
        form_x: i32,
        form_y: i32,
    ) -> Option<u32> {
        let parent = self
            .controls
            .iter()
            .find(|control| control.name == parent_name)?;
        if !is_paged_kind(&parent.kind) {
            return None;
        }
        let (x, y, w, h) = self.control_absolute_bounds(parent_name)?;
        let local_x = form_x - x;
        let local_y = form_y - y;
        if local_x < 0 || local_y < 0 || local_x > w as i32 || local_y > h as i32 {
            return None;
        }
        Some(page_index_for_control(parent, local_x))
    }

    pub fn control_parent_client_origin(&self, parent_name: &str) -> Option<(i32, i32)> {
        let parent = self
            .controls
            .iter()
            .find(|control| control.name == parent_name)?;
        let (x, y, _, _) = self.control_absolute_bounds(parent_name)?;
        if is_paged_kind(&parent.kind) {
            Some((x, y.saturating_add(paged_content_offset_y(parent))))
        } else {
            Some((x, y.saturating_add(super::designer_arrange::header(parent))))
        }
    }

    pub fn control_parent_client_size(&self, parent_name: &str) -> Option<(u32, u32)> {
        let parent = self
            .controls
            .iter()
            .find(|control| control.name == parent_name)?;
        if is_paged_kind(&parent.kind) {
            Some((parent.width, paged_content_height(parent)))
        } else {
            let header = super::designer_arrange::header(parent) as u32;
            Some((parent.width, parent.height.saturating_sub(header)))
        }
    }

    fn control_absolute_bounds_inner(
        &self,
        control_name: &str,
        depth: u32,
    ) -> Option<(i32, i32, u32, u32)> {
        if depth > 16 {
            return None;
        }
        let control = self
            .controls
            .iter()
            .find(|control| control.name == control_name)?;
        let mut x = control.x;
        let mut y = control.y;
        if let Some(parent_name) = control.parent_name() {
            if let Some(parent) = self
                .controls
                .iter()
                .find(|candidate| candidate.name == parent_name)
            {
                if let Some((px, py, _, _)) =
                    self.control_absolute_bounds_inner(parent_name, depth.saturating_add(1))
                {
                    x = x.saturating_add(px);
                    y = y.saturating_add(py);
                    if is_paged_kind(&parent.kind) {
                        y = y.saturating_add(paged_content_offset_y(parent));
                    } else {
                        y = y.saturating_add(super::designer_arrange::header(parent));
                    }
                }
            }
        }
        Some((x, y, control.width, control.height))
    }

    pub(super) fn next_control_name(&self, base_name: &str) -> String {
        let mut index = 1u32;
        loop {
            let candidate = format!("{}{}", base_name, index);
            if !self.is_taken(&candidate) {
                return candidate;
            }
            index = index.saturating_add(1);
        }
    }

    pub(super) fn fit_bounds_to_container(
        &self,
        parent_name: Option<&str>,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> (i32, i32, u32, u32) {
        let (container_w, container_h) = parent_name
            .and_then(|name| self.control_parent_client_size(name))
            .unwrap_or((self.width, self.height));
        let width = clamp_u32(width, MIN_CONTROL_SIZE, container_w.max(MIN_CONTROL_SIZE));
        let height = clamp_u32(height, MIN_CONTROL_SIZE, container_h.max(MIN_CONTROL_SIZE));
        let max_x = container_w.saturating_sub(width) as i32;
        let max_y = container_h.saturating_sub(height) as i32;
        let x = clamp_i32(x, 0, max_x.max(0));
        let y = clamp_i32(y, 0, max_y.max(0));
        (x, y, width, height)
    }
}

/// The bar above pages keeps its height; the pages below it grow.
fn own_sides(control: &DesignerControl) -> u32 {
    use super::designer_arrange::{BOTTOM, TOP};
    let sides = control.sides();
    if is_paged_kind(&control.kind) && sides & (TOP | BOTTOM) == TOP | BOTTOM {
        sides & !BOTTOM
    } else {
        sides
    }
}
