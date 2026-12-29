//! A single HTTP exchange with the broker. The task identifies the exchange.
use crate::fields::{Broken, Field, Reader};
use crate::{Frame, ANSWER, LONGEST};
use alloc::{string::String, vec::Vec};

pub const KIND: u16 = 0x8001;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Zero means the broker refused the request.
    pub status: u32,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

fn finish(mut content: Vec<u8>, body: &[u8], task: u32, flags: u16) -> Frame {
    (body.len() as u32).write(&mut content);
    content.extend_from_slice(body);
    Frame { kind: KIND, flags, view: 0, task, content }
}

fn reader(frame: &Frame, flags: u16) -> Result<Reader<'_>, Broken> {
    if frame.kind != KIND || frame.view != 0 || frame.task == 0
        || frame.flags != flags || frame.content.len() > LONGEST
    {
        return Err(Broken);
    }
    Ok(Reader(&frame.content))
}

fn body(mut from: Reader) -> Result<Vec<u8>, Broken> {
    let length = u32::read(&mut from)? as usize;
    if length != from.0.len() {
        return Err(Broken);
    }
    Ok(from.0.to_vec())
}

impl Request {
    pub fn frame(&self, task: u32) -> Frame {
        let mut content = Vec::new();
        self.method.write(&mut content);
        self.url.write(&mut content);
        self.headers.write(&mut content);
        finish(content, &self.body, task, 0)
    }

    pub fn read(frame: &Frame) -> Result<Self, Broken> {
        let mut from = reader(frame, 0)?;
        Ok(Self {
            method: String::read(&mut from)?,
            url: String::read(&mut from)?,
            headers: Vec::read(&mut from)?,
            body: body(from)?,
        })
    }
}

impl Response {
    pub fn frame(&self, task: u32) -> Frame {
        let mut content = Vec::new();
        self.status.write(&mut content);
        self.headers.write(&mut content);
        finish(content, &self.body, task, ANSWER)
    }

    pub fn read(frame: &Frame) -> Result<Self, Broken> {
        let mut from = reader(frame, ANSWER)?;
        let status = u32::read(&mut from)?;
        if !matches!(status, 0 | 100..=599) {
            return Err(Broken);
        }
        Ok(Self { status, headers: Vec::read(&mut from)?, body: body(from)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_preserves_repeated_headers_and_binary_content() {
        let request = Request {
            method: "POST".into(),
            url: "https://example.test/".into(),
            headers: vec![("X-A".into(), "ü".into()), ("X-A".into(), "b".into())],
            body: vec![0, 255],
        };
        let mut frame = request.frame(7);
        assert_eq!((frame.kind, frame.view, frame.task, frame.flags), (0x8001, 0, 7, 0));
        assert_eq!(Request::read(&frame), Ok(request));
        assert_eq!(Response::read(&frame), Err(Broken));
        frame.content.pop();
        assert_eq!(Request::read(&frame), Err(Broken));
    }

    #[test]
    fn responses_need_a_task_and_an_exact_header_and_body() {
        let mut reply = Response { status: 0, headers: vec![], body: vec![42] };
        for status in [0, 100, 599] {
            reply.status = status;
            assert_eq!(Response::read(&reply.frame(1)).as_ref(), Ok(&reply));
        }
        let mut frame = reply.frame(1);
        assert_eq!(frame.flags, ANSWER);
        assert_eq!(Response::read(&reply.frame(0)), Err(Broken));
        assert_eq!(Response::read(&Frame { view: 1, ..reply.frame(1) }), Err(Broken));
        assert_eq!(Response::read(&Frame { kind: 1, ..reply.frame(1) }), Err(Broken));
        assert_eq!(Response::read(&Frame { flags: 3, ..reply.frame(1) }), Err(Broken));
        frame.content.push(0);
        assert_eq!(Response::read(&frame), Err(Broken));
        for status in [1, 99, 600] {
            reply.status = status;
            assert_eq!(Response::read(&reply.frame(1)), Err(Broken));
        }
    }

    #[test]
    fn content_limit_includes_headers_and_lengths() {
        let mut reply = Response {
            status: 200,
            headers: vec![("X".into(), "Y".into())],
            body: vec![],
        };
        let overhead = reply.frame(1).content.len();
        reply.body.resize(LONGEST - overhead, 0);
        let frame = reply.frame(1);
        assert!(frame.bytes().is_some());
        assert!(Response::read(&frame).is_ok());
        reply.body.push(0);
        let frame = reply.frame(1);
        assert!(frame.bytes().is_none());
        assert_eq!(Response::read(&frame), Err(Broken));
    }
}
