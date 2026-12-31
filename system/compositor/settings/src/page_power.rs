//! Notebook power sources and CPU energy management.

use alloc::format;
use alloc::string::String;
use anyos_std::{i18n, power, sys};
use libanyui_client as ui;
use ui::Widget;

use libconf_schema::{default_int, manifest, RegistryScope, ServiceSchema};

use crate::layout;

const POWER_MANIFEST: libconf_schema::RegistryManifest<'static> = manifest(
    "profile/power",
    RegistryScope::System,
    1,
    &["config", "scheduler", "rest"],
    &[
        default_int("config/profile", 1),
        default_int("scheduler/placement", 1),
        default_int("scheduler/efficiency_bias", 50),
        default_int("rest/button", 0),
        default_int("rest/lid", 1),
        default_int("rest/display_battery", 5),
        default_int("rest/display_adapter", 15),
        default_int("rest/sleep_battery", 15),
        default_int("rest/sleep_adapter", 0),
        default_int("rest/lock", 1),
    ],
    &[],
);
const POWER_SCHEMA: ServiceSchema<'static> = ServiceSchema::new("settings", &POWER_MANIFEST);

const PROFILE_ITEMS: &str = "Power Saver|Balanced|Performance";
const PLACEMENT_ITEMS: &str = "Consolidate idle cores|Balanced|Spread work";

pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());

    layout::build_page_header(
        &panel,
        i18n::t("Power"),
        i18n::t("Battery, brightness and sleep"),
    );

    let _ = POWER_SCHEMA.register();
    let profile = read_profile();
    let _ = sys::set_cpu_power_profile(profile);

    build_source_card(&panel);
    build_brightness_card(&panel);
    build_rest_card(&panel);
    build_profile_card(&panel, profile);
    build_status_card(&panel);
    build_scheduler_card(&panel);

    parent.add(&panel);
    panel.id()
}

fn read_profile() -> u32 {
    POWER_SCHEMA
        .read_i64("config/profile")
        .unwrap_or(1)
        .clamp(0, 2) as u32
}

fn read_placement() -> u32 {
    POWER_SCHEMA
        .read_i64("scheduler/placement")
        .unwrap_or(1)
        .clamp(0, 2) as u32
}

fn read_efficiency_bias() -> u32 {
    POWER_SCHEMA
        .read_i64("scheduler/efficiency_bias")
        .unwrap_or(50)
        .clamp(0, 100) as u32
}

fn build_brightness_card(panel: &ui::View) {
    let Some(level) = power::brightness() else { return };
    let card = layout::build_auto_card(panel);
    let row = layout::build_setting_row(&card, i18n::t("Brightness"), true);
    let slider = ui::Slider::new(level);
    slider.set_dock(ui::DOCK_FILL);
    slider.set_margin(196, 10, 0, 10);
    slider.set_size(150, 24);
    slider.on_value_changed(|e| {
        power::set_brightness(e.value.clamp(5, 100));
    });
    row.add(&slider);
    // The keys change it as well.
    let mut shown = level;
    ui::set_timer(500, move || {
        if let Some(now) = power::brightness().filter(|now| *now != shown) {
            shown = now;
            slider.set_state(now);
        }
    });
}

const MINUTES: [u8; 8] = [1, 2, 5, 10, 15, 30, 60, 0];

fn choice(card: &ui::Card, title: &str, items: &str, selected: usize, first: bool, change: impl FnMut(usize) + 'static) {
    if !first {
        layout::build_separator(card);
    }
    let row = layout::build_setting_row(card, i18n::t(title), first);
    let list = ui::DropDown::new(items);
    list.set_dock(ui::DOCK_RIGHT);
    list.set_margin(0, 8, 0, 8);
    list.set_size(220, 28);
    list.set_selected_index(selected as u32);
    let mut change = change;
    list.on_selection_changed(move |e| change(e.index as usize));
    row.add(&list);
}
fn minutes(card: &ui::Card, title: &str, key: &'static str, first: bool, field: fn(&mut power::Policy) -> &mut u8) {
    let mut items = String::new();
    for n in MINUTES {
        match n {
            0 => items.push_str(i18n::t("Never")),
            1 => items.push_str(i18n::t("After 1 minute")),
            _ => items.push_str(&i18n::t("After {} minutes").replace("{}", &format!("{}", n))),
        }
        items.push('|');
    }
    items.pop();
    let now = *field(&mut power::Policy::current());
    let selected = MINUTES.iter().position(|n| *n == now).unwrap_or(MINUTES.len() - 1);
    choice(card, title, &items, selected, first, move |index| {
        let value = MINUTES[index.min(MINUTES.len() - 1)];
        let mut policy = power::Policy::current();
        *field(&mut policy) = value;
        policy.apply();
        let _ = POWER_SCHEMA.write_i64(key, value as i64);
    });
}
/// `choices` name what the list shows, in this order.
fn action(card: &ui::Card, title: &str, key: &'static str, first: bool, choices: &'static [power::Action],
    field: fn(&mut power::Policy) -> &mut power::Action)
{
    let mut items = String::new();
    for choice in choices {
        items.push_str(i18n::t(match choice {
            power::Action::Ask => "Show choices",
            power::Action::Sleep => "Sleep",
            power::Action::ShutDown => "Shut Down",
            power::Action::Nothing => "Do nothing",
        }));
        items.push('|');
    }
    items.pop();
    let now = *field(&mut power::Policy::current());
    let selected = choices.iter().position(|c| *c == now).unwrap_or(0);
    choice(card, title, &items, selected, first, move |index| {
        let value = choices[index.min(choices.len() - 1)];
        let mut policy = power::Policy::current();
        *field(&mut policy) = value;
        policy.apply();
        let _ = POWER_SCHEMA.write_i64(key, value as i64);
    });
}
/// Buttons, lid and rest after a while. Shows only what this computer has.
fn build_rest_card(panel: &ui::View) {
    use power::Action::{Ask, Nothing, ShutDown, Sleep};
    let battery = sys::power_sources().is_some_and(|s| s.slots > 0);
    let display = power::brightness().is_some();
    let card = layout::build_auto_card(panel);
    action(&card, "Power button", "rest/button", true, &[Ask, Sleep, ShutDown, Nothing], |p| &mut p.button);
    if power::lid().is_some() {
        action(&card, "Closing the lid", "rest/lid", false, &[Sleep, ShutDown, Nothing], |p| &mut p.lid);
    }
    if battery && display {
        minutes(&card, "Display off on battery", "rest/display_battery", false, |p| &mut p.display_off[0]);
    }
    if display {
        minutes(&card, "Display off with power adapter", "rest/display_adapter", false, |p| &mut p.display_off[1]);
    }
    if battery {
        minutes(&card, "Sleep on battery", "rest/sleep_battery", false, |p| &mut p.sleep[0]);
        minutes(&card, "Sleep with power adapter", "rest/sleep_adapter", false, |p| &mut p.sleep[1]);
    }
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, i18n::t("Password after waking"), false);
    layout::add_toggle_to_row(&row, power::Policy::current().lock).on_checked_changed(|e| {
        let mut policy = power::Policy::current();
        policy.lock = e.checked;
        policy.apply();
        let _ = POWER_SCHEMA.write_i64("rest/lock", e.checked as i64);
    });
}

fn build_status_card(panel: &ui::View) {
    let card = layout::build_auto_card(panel);
    let info = sys::cpu_power_info().unwrap_or_default();

    layout::build_info_row(&card, i18n::t("Driver"), driver_label(info.driver), true);
    layout::build_separator(&card);
    layout::build_info_row(
        &card,
        i18n::t("Profile"),
        i18n::t(profile_label(info.profile)),
        false,
    );
    layout::build_separator(&card);
    layout::build_info_row(
        &card,
        i18n::t("Current Frequency"),
        &mhz_label(info.current_mhz),
        false,
    );
    layout::build_separator(&card);
    layout::build_info_row(
        &card,
        i18n::t("Maximum Frequency"),
        &mhz_label(info.max_mhz),
        false,
    );
    layout::build_separator(&card);
    layout::build_info_row(
        &card,
        i18n::t("Features"),
        &feature_label(info.features),
        false,
    );
}

fn build_profile_card(panel: &ui::View, profile: u32) {
    let card = layout::build_auto_card(panel);
    let row = layout::build_setting_row(&card, i18n::t("Energy Profile"), true);

    let dd = ui::DropDown::new(&i18n::t_items(PROFILE_ITEMS));
    dd.set_dock(ui::DOCK_FILL);
    dd.set_margin(196, 8, 0, 8);
    dd.set_size(220, 28);
    dd.set_selected_index(profile);
    dd.on_selection_changed(|e| {
        let profile = e.index.min(2);
        let _ = POWER_SCHEMA.write_i64("config/profile", profile as i64);
        let _ = sys::set_cpu_power_profile(profile);
    });
    row.add(&dd);
}

fn build_scheduler_card(panel: &ui::View) {
    let card = layout::build_auto_card(panel);

    let placement_row = layout::build_setting_row(&card, i18n::t("Task Placement"), true);
    let placement = read_placement();
    let dd = ui::DropDown::new(&i18n::t_items(PLACEMENT_ITEMS));
    dd.set_dock(ui::DOCK_FILL);
    dd.set_margin(196, 8, 0, 8);
    dd.set_size(220, 28);
    dd.set_selected_index(placement);
    dd.on_selection_changed(|e| {
        let placement = e.index.min(2);
        let _ = POWER_SCHEMA.write_i64("scheduler/placement", placement as i64);
    });
    placement_row.add(&dd);

    layout::build_separator(&card);

    let bias_row = layout::build_setting_row(&card, i18n::t("Efficiency Bias"), false);
    let bias = read_efficiency_bias();
    let val = ui::Label::new(&format!("{} %", bias));
    val.set_dock(ui::DOCK_RIGHT);
    val.set_margin(12, 12, 0, 12);
    val.set_size(60, 20);
    val.set_text_color(layout::text_dim());
    val.set_font_size(13);
    bias_row.add(&val);
    let val_id = val.id();

    let slider = ui::Slider::new(bias);
    slider.set_dock(ui::DOCK_FILL);
    slider.set_margin(196, 10, 0, 10);
    slider.set_size(150, 24);
    slider.on_value_changed(move |e| {
        let value = e.value.min(100);
        let _ = POWER_SCHEMA.write_i64("scheduler/efficiency_bias", value as i64);
        ui::Control::from_id(val_id).set_text(&format!("{} %", value));
    });
    bias_row.add(&slider);
}

fn profile_label(profile: u32) -> &'static str {
    match profile {
        0 => "Power Saver",
        2 => "Performance",
        _ => "Balanced",
    }
}

fn driver_label(driver: u32) -> &'static str {
    match driver {
        1 => "Intel HWP",
        2 => "Intel P-state",
        3 => "AMD P-state",
        4 => "KVM host CPU",
        _ => i18n::t("Unavailable"),
    }
}

fn mhz_label(value: u32) -> String {
    if value == 0 {
        String::from(i18n::t("Unknown"))
    } else {
        format!("{} MHz", value)
    }
}

fn feature_label(features: u32) -> String {
    let mut out = String::new();
    push_feature(&mut out, features & 1 != 0, "HWP");
    push_feature(&mut out, features & 2 != 0, "Turbo");
    push_feature(&mut out, features & 4 != 0, "APERF");
    push_feature(&mut out, features & 8 != 0, "Hypervisor");
    push_feature(&mut out, features & 16 != 0, i18n::t("Active control"));
    if out.is_empty() {
        String::from(i18n::t("None"))
    } else {
        out
    }
}

fn push_feature(out: &mut String, enabled: bool, name: &str) {
    if !enabled {
        return;
    }
    if !out.is_empty() {
        out.push_str(", ");
    }
    out.push_str(name);
}

fn source_label(card: &ui::Card, title: &str, first: bool) -> ui::Label {
    let row = layout::build_setting_row(card, i18n::t(title), first);
    let value = ui::Label::new("");
    value.set_dock(ui::DOCK_FILL);
    value.set_margin(196, 12, 0, 12);
    value.set_size(340, 20);
    value.set_text_color(layout::text_dim());
    value.set_font_size(13);
    row.add(&value);
    value
}

fn build_source_card(panel: &ui::View) {
    let Some(initial) = sys::power_sources() else { return };
    let card = layout::build_auto_card(panel);
    let adapter = source_label(&card, "Power adapter", true);
    let battery = (initial.slots > 0).then(|| {
        layout::build_separator(&card);
        source_label(&card, "Battery", false)
    });
    let update = move |data: sys::PowerSources| {
        adapter.set_text(i18n::t(match data.plugged_in {
            Some(true) => "Connected",
            Some(false) => "Disconnected",
            None => "Unknown",
        }));
        let Some(label) = &battery else { return };
        let status = i18n::t(match (data.present, data.state) {
            (Some(0), _) => "No battery installed",
            (_, Some(n)) if n & 4 != 0 => "Critical",
            (_, Some(1)) => "Discharging",
            (_, Some(2)) => "Charging",
            (_, Some(0)) if data.percent == Some(100) => "Fully charged",
            (_, Some(0)) => "Not charging",
            _ => "Unknown",
        });
        if let Some(level) = data.percent {
            label.set_text(&format!("{} %  ·  {}", level, status));
        } else {
            label.set_text(status);
        }
    };
    update(initial);
    let mut previous = initial;
    ui::set_timer(5000, move || {
        if let Some(next) = sys::power_sources() {
            if next != previous {
                update(next);
                previous = next;
            }
        }
    });
}
