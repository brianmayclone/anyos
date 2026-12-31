//! What a cell holds.
use alloc::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    Null,
    Div0,
    Value,
    Ref,
    Name,
    Num,
    NotAvailable,
    /// A formula that needs its own result. Files get `#REF!`, no format has a name for it.
    Circle,
}

impl Error {
    /// As in files and in the English language.
    pub fn code(self) -> &'static str {
        match self {
            Error::Null => "#NULL!",
            Error::Div0 => "#DIV/0!",
            Error::Value => "#VALUE!",
            Error::Ref | Error::Circle => "#REF!",
            Error::Name => "#NAME?",
            Error::Num => "#NUM!",
            Error::NotAvailable => "#N/A",
        }
    }
    pub fn from_code(text: &str) -> Option<Error> {
        [Error::Null, Error::Div0, Error::Value, Error::Ref, Error::Name, Error::Num, Error::NotAvailable]
            .into_iter()
            .find(|e| e.code().eq_ignore_ascii_case(text))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Empty,
    /// Always finite. Dates and times are numbers too, the format makes the difference.
    Number(f64),
    Text(Arc<str>),
    Bool(bool),
    Error(Error),
}

impl Value {
    pub fn text(text: &str) -> Value {
        Value::Text(Arc::from(text))
    }
    /// A result that is no number any more becomes `#NUM!`.
    pub fn number(number: f64) -> Value {
        if number.is_finite() {
            // There is no negative zero in a sheet
            Value::Number(if number == 0.0 { 0.0 } else { number })
        } else {
            Value::Error(Error::Num)
        }
    }
    pub fn is_empty(&self) -> bool {
        matches!(self, Value::Empty)
    }
}
