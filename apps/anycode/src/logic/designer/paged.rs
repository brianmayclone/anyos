//! Controls that show one of several pages.
use super::*;

impl DesignerDocument {
    pub(super) fn page_count_for_paged_control(&self, control: &DesignerControl) -> u32 {
        let mut count = page_count_for_control(control);
        for child in &self.controls {
            if child.parent_name() == Some(control.name.as_str()) {
                count = count.max(child.page_index().saturating_add(1));
            }
        }
        count
    }
}

pub fn page_index_for_control(control: &DesignerControl, local_x: i32) -> u32 {
    let count = page_count_for_control(control).max(1);
    let tab_width = (control.width as i32 / count as i32).max(1);
    ((local_x.max(0) / tab_width) as u32).min(count.saturating_sub(1))
}

pub(super) fn page_count_for_control(control: &DesignerControl) -> u32 {
    let items = choice_items(control);
    let mut count = 0u32;
    for item in items.split('|') {
        if !item.trim().is_empty() {
            count = count.saturating_add(1);
        }
    }
    count.max(2)
}

pub fn choice_items(control: &DesignerControl) -> String {
    control
        .properties
        .iter()
        .find(|property| same_property(&property.name, "Items"))
        .map(|property| property.value.clone())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| control.text.clone())
}

pub fn paged_content_offset_y(control: &DesignerControl) -> i32 {
    control.height as i32 + 8
}

pub fn paged_content_height(control: &DesignerControl) -> u32 {
    control
        .property_value("PageHeight")
        .parse::<u32>()
        .ok()
        .filter(|value| *value > 0)
        .unwrap_or(220)
}

pub(super) fn paged_panel_name(parent_name: &str, page_index: u32) -> String {
    format!("{}_page_{}", parent_name, page_index)
}
