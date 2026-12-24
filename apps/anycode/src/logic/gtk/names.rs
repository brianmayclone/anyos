//! What the user reads for GTK's own words.

/// A property's or signal's name, in English; it is translated when shown.
pub fn readable(name: &str) -> &str {
    match name {
        "halign" => "Align Across",
        "valign" => "Align Down",
        "hexpand" => "Fill Width",
        "vexpand" => "Fill Height",
        "margin-top" => "Top Margin",
        "margin-bottom" => "Bottom Margin",
        "margin-start" => "Left Margin",
        "margin-end" => "Right Margin",
        "width-request" => "Least Width",
        "height-request" => "Least Height",
        "min-content-width" => "Content Width",
        "min-content-height" => "Content Height",
        "tooltip-text" => "Tooltip",
        "sensitive" => "Enabled",
        "visible" => "Visible",
        "title" => "Title",
        "default-width" => "Width",
        "default-height" => "Height",
        "resizable" => "Resizable",
        "modal" => "Modal",
        "orientation" => "Orientation",
        "spacing" => "Spacing",
        "homogeneous" => "Equal Sizes",
        "column-spacing" => "Column Spacing",
        "row-spacing" => "Row Spacing",
        "column-homogeneous" => "Equal Columns",
        "row-homogeneous" => "Equal Rows",
        "label" | "text" => "Text",
        "has-frame" => "Border",
        "wrap" | "wrap-mode" => "Line Breaks",
        "selectable" => "Selectable",
        "xalign" => "Text Position",
        "icon-name" => "Symbol",
        "pixel-size" => "Size",
        "file" => "File",
        "fraction" => "Progress",
        "show-text" => "Show Text",
        "spinning" => "Spinning",
        "active" => "Switched On",
        "placeholder-text" => "Placeholder",
        "visibility" => "Text Visible",
        "editable" => "Editable",
        "monospace" => "Fixed Width",
        "draw-value" => "Show Value",
        "digits" => "Decimal Places",
        "selection-mode" => "Selection",
        "show-separators" => "Separator Lines",
        "value" | "adjustment/value" => "Value",
        "adjustment/lower" => "Smallest Value",
        "adjustment/upper" => "Largest Value",
        "adjustment/step-increment" => "Step",
        "items" => "Entries",
        "column" => "Column",
        "row" => "Row",
        "column-span" => "Columns Wide",
        "row-span" => "Rows High",
        // Signals
        "clicked" => "Click",
        "toggled" | "state-set" => "Switched",
        "changed" | "value-changed" => "Change",
        "search-changed" => "Search",
        "activate" => "Enter Key",
        "close-request" => "Window Closes",
        "row-activated" => "Row Clicked",
        "row-selected" | "notify::selected" => "Entry Chosen",
        other => other,
    }
}

pub fn choice(value: &str) -> &str {
    match value {
        "fill" => "Fill",
        "start" => "Start",
        "center" => "Center",
        "end" => "End",
        "horizontal" => "Horizontal",
        "vertical" => "Vertical",
        "none" => "None",
        "char" => "Anywhere",
        "word" => "Between Words",
        "word-char" => "Words First",
        "single" => "One",
        "browse" => "Always One",
        "multiple" => "Several",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use crate::logic::gtk::catalog::{Value, CLASSES, COMMON};

    #[test]
    fn everything_offered_has_a_name() {
        for class in CLASSES {
            for (name, value, _) in class.properties.iter().chain(COMMON) {
                assert_ne!(super::readable(name), *name);
                if let Value::Choice(all) = value {
                    all.iter().for_each(|c| assert_ne!(super::choice(c), *c));
                }
            }
            class.signals.iter().for_each(|name| assert_ne!(super::readable(name), *name));
        }
    }
}
