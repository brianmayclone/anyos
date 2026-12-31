//! The theme of a new workbook. Charts take the colours of their series from it, without one
//! some programs draw nothing.
use alloc::{format, string::String, vec::Vec};

/// Dark 1, light 1, dark 2, light 2, six accents, links
const COLOURS: [(&str, &str); 12] = [
    ("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "44546A"), ("lt2", "E7E6E6"), ("accent1", "4472C4"), ("accent2", "ED7D31"),
    ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"), ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72"),
];

pub fn write() -> Vec<u8> {
    let mut colours = String::new();
    for (name, rgb) in COLOURS {
        colours += &format!("<a:{name}><a:srgbClr val=\"{rgb}\"/></a:{name}>");
    }
    let font = |name: &str| format!("<a:{name}><a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:{name}>");
    // Each list needs three entries: subtle, moderate, intense.
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = |width: u32| format!("<a:ln w=\"{width}\">{fill}</a:ln>");
    let lines = line(6350) + &line(12_700) + &line(19_050);
    let effects = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    let fills = fill.repeat(3);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <a:theme xmlns:a=\"{}\" name=\"anyCal\"><a:themeElements><a:clrScheme name=\"anyCal\">{colours}</a:clrScheme>\
         <a:fontScheme name=\"anyCal\">{}{}</a:fontScheme>\
         <a:fmtScheme name=\"anyCal\"><a:fillStyleLst>{fills}</a:fillStyleLst><a:lnStyleLst>{lines}</a:lnStyleLst>\
         <a:effectStyleLst>{effects}</a:effectStyleLst><a:bgFillStyleLst>{fills}</a:bgFillStyleLst></a:fmtScheme>\
         </a:themeElements></a:theme>",
        super::drawing::SHAPES, font("majorFont"), font("minorFont"),
    ).into_bytes()
}
