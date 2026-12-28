impl<T> Option<T> {
    fn is_some(&self) -> bool { match self { Some(_) => true, None => false } }
    fn is_none(&self) -> bool { match self { Some(_) => false, None => true } }
    fn is_some_and<F: FnOnce(T) -> bool>(self, f: F) -> bool { match self { Some(value) => f(value), None => false } }
    fn is_none_or<F: FnOnce(T) -> bool>(self, f: F) -> bool { match self { Some(value) => f(value), None => true } }
    fn as_ref(&self) -> Option<&T> { match self { Some(value) => Some(value), None => None } }
    fn as_mut(&mut self) -> Option<&mut T> { match self { Some(value) => Some(value), None => None } }
    fn unwrap(self) -> T { match self { Some(value) => value, None => panic!("called `Option::unwrap()` on a `None` value") } }
    fn expect(self, text: &str) -> T { match self { Some(value) => value, None => panic!("{}", text) } }
    fn unwrap_or(self, other: T) -> T { match self { Some(value) => value, None => other } }
    fn unwrap_or_else<F: FnOnce() -> T>(self, f: F) -> T { match self { Some(value) => value, None => f() } }
    unsafe fn unwrap_unchecked(self) -> T { match self { Some(value) => value, None => loop {} } }
    fn map<U, F: FnOnce(T) -> U>(self, f: F) -> Option<U> { match self { Some(value) => Some(f(value)), None => None } }
    fn map_or<U, F: FnOnce(T) -> U>(self, other: U, f: F) -> U { match self { Some(value) => f(value), None => other } }
    fn map_or_else<U, D: FnOnce() -> U, F: FnOnce(T) -> U>(self, other: D, f: F) -> U { match self { Some(value) => f(value), None => other() } }
    fn inspect<F: FnOnce(&T)>(self, f: F) -> Option<T> { match &self { Some(value) => f(value), None => {} } self }
    fn ok_or<E>(self, error: E) -> Result<T, E> { match self { Some(value) => Ok(value), None => Err(error) } }
    fn ok_or_else<E, F: FnOnce() -> E>(self, error: F) -> Result<T, E> { match self { Some(value) => Ok(value), None => Err(error()) } }
    fn and<U>(self, other: Option<U>) -> Option<U> { match self { Some(_) => other, None => None } }
    fn and_then<U, F: FnOnce(T) -> Option<U>>(self, f: F) -> Option<U> { match self { Some(value) => f(value), None => None } }
    fn filter<F: FnOnce(&T) -> bool>(self, f: F) -> Option<T> { let keep = match &self { Some(value) => f(value), None => false }; if keep { self } else { None } }
    fn or(self, other: Option<T>) -> Option<T> { match self { Some(value) => Some(value), None => other } }
    fn or_else<F: FnOnce() -> Option<T>>(self, f: F) -> Option<T> { match self { Some(value) => Some(value), None => f() } }
    fn xor(self, other: Option<T>) -> Option<T> { match (self, other) { (Some(value), None) => Some(value), (None, Some(value)) => Some(value), _ => None } }
    fn zip<U>(self, other: Option<U>) -> Option<(T, U)> { match (self, other) { (Some(a), Some(b)) => Some((a, b)), _ => None } }
    fn insert(&mut self, value: T) -> &mut T { *self = Some(value); match self { Some(value) => value, None => loop {} } }
    fn get_or_insert(&mut self, value: T) -> &mut T { if self.is_none() { *self = Some(value); } match self { Some(value) => value, None => loop {} } }
    fn get_or_insert_with<F: FnOnce() -> T>(&mut self, f: F) -> &mut T { if self.is_none() { *self = Some(f()); } match self { Some(value) => value, None => loop {} } }
    fn take(&mut self) -> Option<T> { let old: Option<T> = *self; *self = None; old }
    fn unwrap_or_default(self) -> T { match self { Some(value) => value, None => core::mem::zeroed() } }
    fn replace(&mut self, value: T) -> Option<T> { let old: Option<T> = *self; *self = Some(value); old }
}
impl<T> Option<&T> {
    fn copied(self) -> Option<T> { match self { Some(value) => Some(*value), None => None } }
    fn cloned(self) -> Option<T> { match self { Some(value) => Some(*value), None => None } }
}
impl<T> Option<Option<T>> {
    fn flatten(self) -> Option<T> { match self { Some(value) => value, None => None } }
}
