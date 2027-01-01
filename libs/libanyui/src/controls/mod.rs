//! Concrete control types — each in its own file, each "derives from" Control.
//!
//! The `create_control()` factory function creates the right concrete type
//! based on the `ControlKind` discriminator.

use crate::control::{Control, ControlBase, ControlId, ControlKind, TextControlBase};
use alloc::boxed::Box;

pub mod alert;
pub mod antialias_filter_container;
pub mod autocomplete_textfield;
pub mod badge;
pub mod button;
pub mod canvas;
pub mod card;
pub mod checkbox;
pub mod chrome;
pub mod colorwell;
pub mod combobox;
pub mod context_menu;
pub mod data_grid;
mod date_entry;
pub mod date_time_picker;
pub mod divider;
pub mod dropdown;
pub mod expander;
pub mod field_progress;
pub mod flow_panel;
pub mod groupbox;
pub mod icon_button;
pub mod image_view;
pub mod label;
pub mod link_label;
pub mod mark;
pub mod list_box;
pub mod navbar;
pub mod plain_button;
pub mod progress_bar;
pub mod radio_button;
pub mod radio_group;
pub mod scroll_view;
pub mod searchfield;
pub mod segmented;
pub mod suggestion_list;
pub mod tile_grid;
pub mod timeline;
pub mod sidebar;
pub mod slider;
pub mod spinner;
pub mod split_view;
pub mod stack_panel;
pub mod status_indicator;
pub mod stepper;
pub mod tabbar;
pub mod table_layout;
pub mod table_view;
pub mod tag;
pub(crate) mod text_columns;
pub(crate) mod text_find;
pub(crate) mod text_carets;
pub(crate) mod text_names;
pub(crate) mod text_stops;
mod text_store;
mod text_wrap;
mod text_follow;
mod text_hints;
mod text_notes;
mod text_headings;
mod text_overview;
pub(crate) mod text_lines;
pub(crate) mod text_pattern;
pub mod text_editor;
pub mod rich_text_doc;
pub mod rich_text_img;
mod rich_text_draw;
mod rich_text_format;
mod rich_text_html;
mod rich_text_html_words;
mod rich_text_layout;
mod rich_text_pages;
mod rich_text_rtf;
mod rich_text_table;
pub mod ring;
pub mod rich_text_editor;
pub mod textarea;
pub mod textfield;
pub mod toggle;
pub mod toolbar;
pub mod tooltip;
pub mod tree_view;
pub mod view;
pub mod window;

/// Factory: create a concrete control based on `kind`.
///
/// Applies default sizes for kinds that define them (when w or h is 0).
pub fn create_control(
    kind: ControlKind,
    id: ControlId,
    parent: ControlId,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    text: &[u8],
) -> Box<dyn Control> {
    let (dw, dh) = kind.default_size();
    let w = if w == 0 && dw > 0 { dw } else { w };
    let h = if h == 0 && dh > 0 { dh } else { h };

    let base = ControlBase::new(id, parent, x, y, w, h);

    match kind {
        // Non-text controls — take ControlBase directly (text param ignored)
        ControlKind::Window => Box::new(window::Window::new_with_title(base, text)),
        ControlKind::View => Box::new(view::View::new(base)),
        ControlKind::Slider => Box::new(slider::Slider::new(base)),
        ControlKind::ProgressBar => Box::new(progress_bar::ProgressBar::new(base)),
        ControlKind::TableView => Box::new(table_view::TableView::new(base)),
        ControlKind::ScrollView => Box::new(scroll_view::ScrollView::new(base)),
        ControlKind::Sidebar => Box::new(sidebar::Sidebar::new(base)),
        ControlKind::Toolbar => Box::new(toolbar::Toolbar::new(base)),
        ControlKind::Card => Box::new(card::Card::new(base)),
        ControlKind::SplitView => Box::new(split_view::SplitView::new(base)),
        ControlKind::Divider => Box::new(divider::Divider::new(base)),
        ControlKind::ContextMenu => Box::new(context_menu::ContextMenu::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::ImageView => Box::new(image_view::ImageView::new(base)),
        ControlKind::ColorWell => Box::new(colorwell::ColorWell::new(base)),
        ControlKind::ComboBox => Box::new(combobox::ComboBox::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::StackPanel => Box::new(stack_panel::StackPanel::new(base)),
        ControlKind::FlowPanel => Box::new(flow_panel::FlowPanel::new(base)),
        ControlKind::TableLayout => Box::new(table_layout::TableLayout::new(base)),
        ControlKind::Canvas => Box::new(canvas::Canvas::new(base)),
        ControlKind::DataGrid => Box::new(data_grid::DataGrid::new(base)),
        ControlKind::TextEditor => Box::new(text_editor::TextEditor::new(base)),
        ControlKind::TreeView => Box::new(tree_view::TreeView::new(base)),
        ControlKind::RadioGroup => Box::new(radio_group::RadioGroup::new(base)),
        ControlKind::Spinner => Box::new(spinner::Spinner::new(base)),
        ControlKind::AntiAliasFilterContainer => Box::new(
            antialias_filter_container::AntiAliasFilterContainer::new(base),
        ),

        // DropDown (text-based, pipe-separated items)
        ControlKind::DropDown => Box::new(dropdown::DropDown::new(
            TextControlBase::new(base).with_text(text),
        )),

        // AutoCompleteTextField (text-based, editable with suggestions popup)
        ControlKind::AutoCompleteTextField => {
            Box::new(autocomplete_textfield::AutoCompleteTextField::new(
                TextControlBase::new(base).with_text(text),
            ))
        }

        // Text controls — wrap ControlBase in TextControlBase with text
        ControlKind::Label => Box::new(label::Label::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::LinkLabel => Box::new(link_label::LinkLabel::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Button => Box::new(button::Button::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::TextField => Box::new(textfield::TextField::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Toggle => Box::new(toggle::Toggle::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Checkbox => Box::new(checkbox::Checkbox::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::RadioButton => Box::new(radio_button::RadioButton::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Stepper => Box::new(stepper::Stepper::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::SegmentedControl => Box::new(segmented::SegmentedControl::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::NavigationBar => Box::new(navbar::NavigationBar::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::TabBar => Box::new(tabbar::TabBar::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::GroupBox => Box::new(groupbox::GroupBox::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Alert => Box::new(alert::Alert::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Tooltip => Box::new(tooltip::Tooltip::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::SearchField => Box::new(searchfield::SearchField::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Timeline => Box::new(timeline::Timeline::new(base)),
        ControlKind::RichTextEditor => Box::new(rich_text_editor::RichTextEditor::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::TextArea => Box::new(textarea::TextArea::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Expander => Box::new(expander::Expander::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::IconButton => Box::new(icon_button::IconButton::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Badge => Box::new(badge::Badge::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::Tag => Box::new(tag::Tag::new(TextControlBase::new(base).with_text(text))),
        ControlKind::StatusIndicator => Box::new(status_indicator::StatusIndicator::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::PlainButton => Box::new(plain_button::PlainButton::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::DateTimePicker => Box::new(date_time_picker::DateTimePicker::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::SuggestionList => Box::new(suggestion_list::SuggestionList::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::TileGrid => Box::new(tile_grid::TileGrid::new(
            TextControlBase::new(base).with_text(text),
        )),
        ControlKind::ListBox => Box::new(list_box::ListBox::new(
            TextControlBase::new(base).with_text(text),
        )),
    }
}
