fn change_border_image(style: &mut ComputedStyle, change: impl FnOnce(&mut super::border_image::BorderImage)) {
    let mut image = style.effects.border_image.as_deref().cloned().unwrap_or_default();
    change(&mut image);
    let image = (image != Default::default()).then(|| Arc::new(image));
    set_rare!(style, effects, border_image, image);
}

/// The longhands of `border-image`. Invalid values change nothing.
fn apply_border_image(style: &mut ComputedStyle, decl: &Declaration, root_fs: FontSize) {
    use super::border_image::{four, Extent, Filling};
    let text = match &decl.value {
        CssValue::Keyword(text) => text.as_str(),
        CssValue::None => "none",
        _ => return,
    };
    let font_size = style.font_size;
    if decl.property == Property::BorderImageSource {
        if let Some(source) = parse_background_image_val(text, font_size) {
            change_border_image(style, |image| image.source = source);
        }
        return;
    }
    let mut words = split_whitespace_respecting_parens(text);
    if decl.property == Property::BorderImageRepeat {
        let ways: Option<Vec<Filling>> = words.iter().map(|word| Some(match *word {
            "stretch" => Filling::Stretch,
            "repeat" => Filling::Repeat,
            "round" => Filling::Round,
            "space" => Filling::Space,
            _ => return None,
        })).collect();
        if let Some(ways) = ways.filter(|ways| matches!(ways.len(), 1 | 2)) {
            change_border_image(style, |image| image.repeat = [ways[0], ways[ways.len() - 1]]);
        }
        return;
    }
    let slice = decl.property == Property::BorderImageSlice;
    let count = words.len();
    if slice {
        words.retain(|word| *word != "fill");
    }
    let fill = words.len() < count;
    let outset = decl.property == Property::BorderImageOutset;
    let extents: Option<Vec<Extent>> = words.iter().map(|word| {
        if let Ok(number) = word.parse::<f32>() {
            return (number >= 0.0).then_some(Extent::Number(number));
        }
        if let Some(share) = word.strip_suffix('%').filter(|_| !outset) {
            return share.parse::<f32>().ok().filter(|share| *share >= 0.0).map(Extent::Percent);
        }
        if slice {
            return None;
        }
        if *word == "auto" && !outset {
            return Some(Extent::Auto);
        }
        resolve_length(&parse_length_value(word, font_size, root_fs), font_size, root_fs).filter(|px| *px >= 0).map(Extent::Pixels)
    }).collect();
    let Some(sides) = extents.as_deref().and_then(four) else { return };
    change_border_image(style, |image| match decl.property {
        Property::BorderImageSlice => (image.slice, image.fill) = (sides, fill),
        Property::BorderImageWidth => image.width = sides,
        _ => image.outset = sides,
    });
}
