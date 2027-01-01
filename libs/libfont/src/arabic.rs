//! Word boundaries shared by shaping and callers that handle bidi ordering.

/// Arabic letters and marks, plus the two explicit joining controls. Keep
/// numbers, punctuation and pre-shaped presentation forms in display order.
pub fn arabic_letter(ch: char) -> bool {
    matches!(ch as u32,
        0x0610..=0x061a | 0x0620..=0x065f | 0x066e..=0x06d3 | 0x06d5..=0x06dc
        | 0x06df..=0x06e8 | 0x06ea..=0x06ef | 0x06fa..=0x06fc | 0x06ff
        | 0x0750..=0x077f | 0x0870..=0x0887 | 0x0889..=0x088e | 0x0897..=0x08e1
        | 0x08e3..=0x08ff | 0x200c..=0x200d
    )
}
