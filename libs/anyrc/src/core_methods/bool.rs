// The argument has already been evaluated, even when the flag is false.
fn then_some<T>(self, value: T) -> Option<T> {
    if self { Some(value) } else { None }
}
