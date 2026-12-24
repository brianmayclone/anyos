//! Choice of the time zone, the same in Settings and in the guided start.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, i18n::t, timezone};
use libanyui_client as ui;
use ui::Widget;

struct Zones {
    list: String,
}

impl Zones {
    fn areas(&self) -> Vec<&str> {
        let mut areas: Vec<&str> = Vec::new();
        for line in self.list.lines() {
            let area = area(line);
            if !areas.contains(&area) {
                areas.push(area);
            }
        }
        areas
    }

    fn lines(&self, chosen: &str) -> Vec<&str> {
        let mut lines: Vec<&str> = self.list.lines().filter(|line| area(line) == chosen).collect();
        lines.sort_by_key(|line| city(id(line)));
        lines
    }
}

pub fn id(line: &str) -> &str {
    line.split('\t').next().unwrap_or("")
}

fn area(line: &str) -> &str {
    id(line).split('/').next().unwrap_or("")
}

/// "America/Indiana/Knox" reads "Knox (Indiana)".
pub fn city(id: &str) -> String {
    let mut parts = id.rsplit('/');
    let name = parts.next().unwrap_or("").replace('_', " ");
    let name = t(&name);
    match (parts.next(), parts.next()) {
        (Some(state), Some(_)) => format!("{} ({})", name, state.replace('_', " ")),
        _ => String::from(name),
    }
}

fn names<'a>(items: impl Iterator<Item = &'a str>, name: impl Fn(&str) -> String) -> String {
    items.map(name).collect::<Vec<_>>().join("|")
}

/// Two lists, area and city. The choice counts at once; `changed` is told
/// whether it could be stored. `None` without the list of zones.
pub fn build(changed: impl Fn(bool) + Clone + 'static) -> Option<(ui::DropDown, ui::DropDown)> {
    let zones = Zones { list: fs::read_to_string(timezone::LIST_PATH).ok()? };
    let current = timezone::system_id();
    let areas = zones.areas();
    let at = areas.iter().position(|a| *a == area(&current)).unwrap_or(0);
    let cities = zones.lines(areas.get(at)?);
    let area_list = ui::DropDown::new(&names(areas.iter().copied(), |a| String::from(t(a))));
    area_list.set_selected_index(at as u32);
    let city_list = ui::DropDown::new(&names(cities.iter().copied(), |line| city(id(line))));
    let at = cities.iter().position(|line| id(line) == current).unwrap_or(0);
    city_list.set_selected_index(at as u32);

    let zones = alloc::rc::Rc::new(zones);
    let (shared, tell) = (zones.clone(), changed.clone());
    area_list.on_selection_changed(move |e| {
        let areas = shared.areas();
        let Some(area) = areas.get(e.index as usize) else { return };
        let cities = shared.lines(area);
        city_list.set_items(&names(cities.iter().copied(), |line| city(id(line))));
        city_list.set_selected_index(0);
        if let Some(line) = cities.first() {
            tell(timezone::set_system(line));
        }
    });
    city_list.on_selection_changed(move |e| {
        let areas = zones.areas();
        let Some(area) = areas.get(area_list.selected_index() as usize) else { return };
        if let Some(line) = zones.lines(area).get(e.index as usize) {
            changed(timezone::set_system(line));
        }
    });
    Some((area_list, city_list))
}

/// Bring both lists to a zone that was chosen elsewhere.
pub fn show((areas_list, city_list): (ui::DropDown, ui::DropDown), chosen: &str) {
    let Ok(list) = fs::read_to_string(timezone::LIST_PATH) else { return };
    let zones = Zones { list };
    let cities = zones.lines(area(chosen));
    if let Some(at) = zones.areas().iter().position(|a| *a == area(chosen)) {
        areas_list.set_selected_index(at as u32);
        city_list.set_items(&names(cities.iter().copied(), |line| city(id(line))));
    }
    if let Some(at) = cities.iter().position(|line| id(line) == chosen) {
        city_list.set_selected_index(at as u32);
    }
}

/// The time in the chosen zone, to see at a glance whether it is right.
pub fn time_text() -> String {
    let now = timezone::now();
    format!("{:02}:{:02}", now.hour, now.minute)
}
