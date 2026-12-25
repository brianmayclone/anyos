//! HTTP/1.1 without a connection: addresses, the head of a request, and the
//! answer of a server piece by piece. Whoever uses it sends and receives.
#![no_std]
extern crate alloc;

pub mod request;
pub mod response;
pub mod url;
