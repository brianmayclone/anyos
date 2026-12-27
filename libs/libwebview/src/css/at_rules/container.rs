fn parse_container_query(text: &str) -> ContainerQuery {
    let lower = text.trim().to_ascii_lowercase();
    let end = lower.find(|c: char| c.is_ascii_whitespace() || c == '(').unwrap_or(lower.len());
    // `not` and functions such as style() begin the condition itself.
    let named = end > 0 && &lower[..end] != "not" && !lower[end..].starts_with('(');
    let (name, condition) = if named {
        (Some(String::from(&text.trim()[..end])), text.trim()[end..].trim())
    } else {
        (None, text.trim())
    };
    let condition = if condition.is_empty() {
        MediaExpr::Known(name.is_some())
    } else {
        parse_media_condition(condition).unwrap_or(MediaExpr::Unknown)
    };
    ContainerQuery { name, condition, outer: None }
}
