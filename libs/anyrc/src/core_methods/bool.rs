// The argument has already been evaluated, even when the flag is false.
fn then_some<T>(self, value: T) -> Option<T> {
    if self { Some(value) } else { None }
}

fn then<T, F: FnOnce() -> T>(self, f: F) -> Option<T> {
    if self { Some(f()) } else { None }
}
