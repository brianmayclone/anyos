impl<T, E> Result<T, E> {
    fn is_ok(&self) -> bool { match self { Ok(_) => true, Err(_) => false } }
    fn is_err(&self) -> bool { match self { Ok(_) => false, Err(_) => true } }
    fn is_ok_and<F: FnOnce(T) -> bool>(self, f: F) -> bool { match self { Ok(value) => f(value), Err(_) => false } }
    fn is_err_and<F: FnOnce(E) -> bool>(self, f: F) -> bool { match self { Ok(_) => false, Err(error) => f(error) } }
    fn ok(self) -> Option<T> { match self { Ok(value) => Some(value), Err(_) => None } }
    fn err(self) -> Option<E> { match self { Ok(_) => None, Err(error) => Some(error) } }
    fn as_ref(&self) -> Result<&T, &E> { match self { Ok(value) => Ok(value), Err(error) => Err(error) } }
    fn as_mut(&mut self) -> Result<&mut T, &mut E> { match self { Ok(value) => Ok(value), Err(error) => Err(error) } }
    fn unwrap(self) -> T { match self { Ok(value) => value, Err(_) => panic!("called `Result::unwrap()` on an `Err` value") } }
    fn expect(self, text: &str) -> T { match self { Ok(value) => value, Err(_) => panic!("{}", text) } }
    fn unwrap_err(self) -> E { match self { Ok(_) => panic!("called `Result::unwrap_err()` on an `Ok` value"), Err(error) => error } }
    fn unwrap_or(self, other: T) -> T { match self { Ok(value) => value, Err(_) => other } }
    fn unwrap_or_else<F: FnOnce(E) -> T>(self, f: F) -> T { match self { Ok(value) => value, Err(error) => f(error) } }
    fn unwrap_or_default(self) -> T { match self { Ok(value) => value, Err(_) => core::mem::zeroed() } }
    unsafe fn unwrap_unchecked(self) -> T { match self { Ok(value) => value, Err(_) => loop {} } }
    fn map<U, F: FnOnce(T) -> U>(self, f: F) -> Result<U, E> { match self { Ok(value) => Ok(f(value)), Err(error) => Err(error) } }
    fn map_err<O, F: FnOnce(E) -> O>(self, f: F) -> Result<T, O> { match self { Ok(value) => Ok(value), Err(error) => Err(f(error)) } }
    fn map_or<U, F: FnOnce(T) -> U>(self, other: U, f: F) -> U { match self { Ok(value) => f(value), Err(_) => other } }
    fn map_or_else<U, D: FnOnce(E) -> U, F: FnOnce(T) -> U>(self, other: D, f: F) -> U { match self { Ok(value) => f(value), Err(error) => other(error) } }
    fn and<U>(self, other: Result<U, E>) -> Result<U, E> { match self { Ok(_) => other, Err(error) => Err(error) } }
    fn and_then<U, F: FnOnce(T) -> Result<U, E>>(self, f: F) -> Result<U, E> { match self { Ok(value) => f(value), Err(error) => Err(error) } }
    fn or<O>(self, other: Result<T, O>) -> Result<T, O> { match self { Ok(value) => Ok(value), Err(_) => other } }
    fn or_else<O, F: FnOnce(E) -> Result<T, O>>(self, f: F) -> Result<T, O> { match self { Ok(value) => Ok(value), Err(error) => f(error) } }
}
