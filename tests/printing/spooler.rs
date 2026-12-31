// SPDX-License-Identifier: MIT
//! Host-only synthetic print jobs. This test never opens a device or socket.
extern crate alloc;
#[allow(dead_code)]
#[path = "../../libs/stdlib/src/xml.rs"]
mod xml;
#[path = "../../libs/stdlib/src/printing/discovery.rs"]
mod discovery;
#[path = "../../libs/stdlib/src/printing/ipp.rs"]
mod ipp;
#[path = "../../libs/stdlib/src/printing/protocol.rs"]
mod protocol;
#[path = "../../system/daemons/spoold/src/queue.rs"]
mod queue;
use protocol::*;
use queue::Queue;
const PDF: &[u8] = b"%PDF-1.4\n%%EOF\n";
fn cmd(op: u8, n: u32) -> Vec<u8> {
    let mut m = vec![op];
    m.extend_from_slice(&n.to_le_bytes());
    m
}
fn begin(q: &mut Queue, uid: u16, n: usize) -> u32 {
    let reply = q.handle(uid, &cmd(BEGIN, n as u32), 0);
    assert_eq!(reply[0], 0);
    u32::from_le_bytes(reply[1..].try_into().unwrap())
}
fn submit(q: &mut Queue, uid: u16) -> u32 {
    let id = begin(q, uid, PDF.len());
    for block in PDF.chunks(4) {
        let mut m = cmd(APPEND, id);
        m.extend_from_slice(block);
        assert_eq!(q.handle(uid, &m, 0), [0]);
    }
    assert_eq!(q.handle(uid, &cmd(COMMIT, id), 0), [0]);
    id
}

#[test]
fn no_printer_holds_and_users_are_isolated() {
    let mut q = Queue::new(0, false);
    let id = submit(&mut q, 10);
    assert_eq!(q.handle(11, &[LIST], 0), [0]);
    for op in [APPEND, COMMIT, CANCEL, RELEASE] {
        assert_eq!(q.handle(11, &cmd(op, id), 0), [UNKNOWN]);
    }
    assert_eq!(q.handle(10, &cmd(RELEASE, id), 0), [NO_QUEUE]);
    assert!(q.start(0).is_none());
    assert_eq!(
        State::from_code(q.handle(10, &[LIST], 0)[9]),
        Some(State::Held)
    );
    assert_eq!(q.handle(10, &cmd(CANCEL, id), 0), [0]);
    assert_eq!(q.handle(10, &[LIST], 0), [0]);
}

#[test]
fn malformed_messages_bad_pdf_and_incomplete_uploads_are_never_sent() {
    let mut q = Queue::new(42, true);
    for msg in [&[][..], &[LIST, 0], &[1; MAX_REQUEST + 1]] {
        assert_eq!(q.handle(1, msg, 0), [ERROR]);
    }
    let id = begin(&mut q, 1, PDF.len());
    assert_eq!(q.handle(1, &cmd(COMMIT, id), 0), [ERROR]);
    assert_eq!(q.handle(1, &cmd(RELEASE, id), 0), [WRONG_STATE]);
    let mut msg = cmd(APPEND, id);
    msg.extend_from_slice(&[0; PDF.len() + 1]);
    assert_eq!(q.handle(1, &msg, 0), [ERROR]);
    msg.pop();
    assert_eq!(q.handle(1, &msg, 0), [0]);
    assert_eq!(q.handle(1, &cmd(COMMIT, id), 0), [ERROR]);
    assert!(q.uploading());
    q.expire(60_000);
    assert_eq!(q.handle(1, &[LIST], 60_000), [0]);
    assert!(q.start(60_000).is_none());
}

#[test]
fn reservations_are_bounded_and_stale_jobs_expire() {
    let mut q = Queue::new(u32::MAX, true);
    for uid in 1..=2 {
        begin(&mut q, uid, LIMIT);
        begin(&mut q, uid, LIMIT);
        assert_eq!(q.handle(uid, &cmd(BEGIN, 64), 0), [BUSY]);
    }
    assert_eq!(q.handle(3, &cmd(BEGIN, 64), 0), [BUSY]);
    assert!(q.uploading());
    q.expire(60_000);
    let id = submit(&mut q, 3);
    q.expire(900_000);
    assert_eq!(q.handle(3, &cmd(RELEASE, id), 900_000), [UNKNOWN]);
}

#[test]
fn release_order_and_no_implicit_retry() {
    let mut q = Queue::new(42, true);
    let a = submit(&mut q, 1);
    let b = submit(&mut q, 2);
    assert!(q.start(0).is_none());
    assert_eq!(q.handle(2, &cmd(RELEASE, b), 0), [0]);
    assert_eq!(q.handle(1, &cmd(RELEASE, a), 0), [0]);
    let (id, doc, _) = q.start(0).unwrap();
    assert_eq!(id, b);
    assert_eq!(doc.0, PDF);
    assert!(q.start(0).is_none());
    assert_eq!(q.handle(2, &cmd(CANCEL, b), 0), [WRONG_STATE]);
    q.finish(b, false, true, 0);
    assert_eq!(q.handle(2, &[LIST], 0)[9], State::Failed as u8);
    assert_eq!(q.handle(2, &cmd(RELEASE, b), 0), [WRONG_STATE]);
    assert_eq!(q.start(0).unwrap().0, a);
    q.finish(a, true, true, 0);
    assert_eq!(q.handle(1, &[LIST], 0)[9], State::Accepted as u8);
    assert!(q.start(0).is_none());
}

#[test]
fn a_job_in_a_usb_printer_can_be_ended_by_its_owner() {
    let mut q = Queue::new(42, true);
    q.stoppable = true;
    let a = submit(&mut q, 1);
    let b = submit(&mut q, 1);
    for id in [a, b] {
        assert_eq!(q.handle(1, &cmd(RELEASE, id), 0), [0]);
    }
    let (id, _, stop) = q.start(0).unwrap();
    assert_eq!(id, a);
    assert_eq!(q.handle(2, &cmd(CANCEL, a), 0), [UNKNOWN]);
    assert!(!stop.asked());
    assert_eq!(q.handle(1, &cmd(CANCEL, a), 0), [0]);
    assert!(stop.asked());
    // Not before the printer let go of it
    assert!(q.start(0).is_none());
    q.finish(a, false, false, 0);
    assert_eq!(q.handle(1, &cmd(CANCEL, a), 0), [UNKNOWN]);
    // The next one starts at once, and gets to the printer completely
    let (id, document, next) = q.start(0).unwrap();
    assert_eq!(id, b);
    let mut got = Vec::new();
    let take = |part: &[u8]| {
        got.extend_from_slice(part);
        Some(part.len())
    };
    assert!(feed::feed(&document.0, take, || 0, || next.asked(), || {}));
    assert_eq!(got, PDF);
    assert!(stop.asked());
    q.finish(b, true, false, 0);
    assert_eq!(q.handle(1, &[LIST], 0)[9], State::Sent as u8);
}

#[path = "../../libs/stdlib/src/printing/feed.rs"]
mod feed;

#[test]
fn a_printer_that_rests_gets_every_byte_once() {
    let data: Vec<u8> = (0..10_000u32).map(|n| (n % 251) as u8).collect();
    let run = |takes: &[Option<usize>], tick: u32, cancelled: bool| {
        let (mut got, mut calls, mut time) = (Vec::new(), 0, u32::MAX - 5);
        let done = feed::feed(
            &data,
            |part| {
                let n = takes.get(calls).copied().unwrap_or(Some(part.len()));
                calls += 1;
                got.extend_from_slice(&part[..n.unwrap_or(0).min(part.len())]);
                n
            },
            || {
                time = time.wrapping_add(tick);
                time
            },
            || cancelled,
            || {},
        );
        (done, got)
    };
    let (done, got) = run(&[Some(512), Some(0), Some(0), Some(1), Some(4096)], 1000, false);
    assert!(done);
    assert_eq!(got, data);
    // Unplugged
    let (done, got) = run(&[Some(512), None], 1000, false);
    assert!(!done);
    assert_eq!(got, data[..512]);
    // More than it was given
    assert!(!run(&[Some(4097)], 1000, false).0);
    // Nobody brings paper
    assert!(!run(&[Some(0); 100], feed::PATIENCE_MS / 50, false).0);
    // Cancelled
    assert_eq!(run(&[], 1, true), (false, vec![]));
}

#[test]
fn ipp_request_and_strict_response() {
    for uri in [
        "http://127.0.0.1/print",
        "ipp://127.0.0.1/print\r\nX",
        "ipp://224.0.0.1/print",
        "ipp://host./print",
        "ipp://127.0.0.1:0/print",
    ] {
        assert!(ipp::Printer::parse(uri).is_none());
    }
    let printer = ipp::Printer::parse("ipp://127.0.0.1/ipp/print").unwrap();
    let prefix = printer.prefix(11, PDF.len());
    let p = prefix.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let header = core::str::from_utf8(&prefix[..p]).unwrap();
    assert!(header.contains(&format!(
        "Content-Length: {}\r\n",
        prefix.len() - p + PDF.len()
    )));
    assert_eq!(&prefix[p..p + 9], b"\x01\x01\0\x02\0\0\0\x0b\x01");
    assert_eq!(prefix.last(), Some(&3));
    let body = b"\x01\x01\0\0\0\0\0\x0b\x01\x02\x21\x00\x06job-id\x00\x04\x00\x00\x00\x09\x03";
    let mut msg = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    let p = msg.len();
    msg.extend_from_slice(body);
    for n in 0..msg.len() {
        assert_eq!(ipp::response(&msg[..n], 11), None);
    }
    assert_eq!(ipp::response(&msg, 11), Some(true));
    assert_eq!(ipp::response(&msg, 12), Some(false));
    msg[p + 2] = 4;
    assert_eq!(ipp::response(&msg, 11), Some(false));
    assert_eq!(
        ipp::response(b"HTTP/1.1 302 Found\r\n\r\n", 11),
        Some(false)
    );
}
#[path = "../../system/daemons/spoold/src/driver.rs"]
mod driver;

#[test]
fn choose_explicit_driver() {
    use driver::Driver;
    for bad in [
        "usb://bad",
        "usb://1034:ab+c",
        "socket://10.1.1.1:0",
        "socket://224.0.0.1",
        "socket://127.0.0.1/path",
        "ps+ipp://1.2.3.4",
    ] {
        assert!(Driver::parse(bad).is_none(), "{bad}");
    }
    assert!(matches!(
        Driver::parse("usb://1234:ABcd"),
        Some(Driver::Usb(0x1234abcd, ipp::Format::PostScript))
    ));
    assert!(matches!(
        Driver::parse("socket://192.0.2.1"),
        Some(Driver::Socket(
            [192, 0, 2, 1],
            9100,
            ipp::Format::PostScript
        ))
    ));
    let Driver::Ipp(p, ipp::Format::PostScript) =
        Driver::parse("ps+ipp://192.0.2.1/ipp/print").unwrap()
    else {
        panic!()
    };
    assert!(p
        .header(1, 10, ipp::Format::PostScript)
        .windows(b"application/postscript".len())
        .any(|x| x == b"application/postscript"));
}
#[test]
fn ps_escape_and_pages() {
    let text = "(Deutsch) ß \\ ä\n".repeat(61);
    let ps = String::from_utf8(driver::postscript(text.as_bytes()).unwrap()).unwrap();
    assert!(ps.contains(r"(\(Deutsch\) \337 \\ \344) show"));
    assert_eq!(ps.matches("showpage").count(), 2);
    assert!(ps.ends_with("%%Pages: 2\n%%EOF\n"));
    assert!(driver::postscript(b"\x1bhello").is_none());
    assert!(driver::postscript("🙂".as_bytes()).is_none());
    assert!(driver::postscript(&[b'\n'; 6001]).is_none());
    if let Ok(path) = std::env::var("TEST_PS_PATH") {
        std::fs::write(path, ps).unwrap();
    }
}
#[test]
fn text_jobs_do_not_cross_drivers() {
    let mut q = Queue::new(0, true);
    let r = q.handle(7, &cmd(BEGIN_TEXT, 2), 1);
    let id = u32::from_le_bytes(r[1..].try_into().unwrap());
    let mut m = cmd(APPEND, id);
    m.extend_from_slice(b"ok");
    assert_eq!(q.handle(7, &m, 2), [0]);
    assert_eq!(q.handle(7, &cmd(COMMIT, id), 3), [0]);
    assert_eq!(q.handle(7, &cmd(RELEASE, id), 4), [MISMATCH]);
    assert!(q.reconfigure(true, true));
    assert_eq!(q.handle(7, &cmd(RELEASE, id), 5), [0]);
    assert!(!q.reconfigure(true, false));
    assert_eq!(q.start(6).unwrap().1 .0, b"ok");
    assert!(!q.reconfigure(false, false));
    q.finish(id, true, false, 7);
    assert_eq!(q.handle(7, &[LIST], 8)[9], State::Sent as u8);
}

#[test]
fn ipp_name_resolution_preserves_authority() {
    for bad in [
        "-laser",
        "laser-",
        "laser..local",
        "laser:1:2",
        "alice@printer",
        "printer\r\n",
        "1.2.3.400",
        "1.2.3",
        "printer home",
    ] {
        assert!(
            ipp::Printer::parse(&format!("ipp://{bad}/ipp/print")).is_none(),
            "{bad}"
        );
    }
    let p = ipp::Printer::parse("ipp://laser-01.example.org:8631/ipp/print").unwrap();
    assert_eq!(
        p.resolve(|host, ip| {
            assert_eq!(host, "laser-01.example.org");
            *ip = [192, 0, 2, 2];
            0
        }),
        Some([192, 0, 2, 2])
    );
    assert_eq!(p.resolve(|_, _| 1), None);
    assert_eq!(
        p.resolve(|_, ip| {
            *ip = [224, 0, 0, 10];
            0
        }),
        None
    );
    for req in [p.header(1, 10, ipp::Format::PostScript), p.query(2)] {
        let contents = String::from_utf8_lossy(&req);
        assert!(contents.contains("Host: laser-01.example.org:8631\r\n"));
        assert!(contents.contains("ipp://laser-01.example.org:8631/ipp/print"));
    }
    let q = p.query(2);
    let n = q.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    assert_eq!(&q[n..n + 8], b"\x01\x01\0\x0b\0\0\0\x02");
    assert!(q.ends_with(b"document-format-supported\x03"));
}
#[test]
fn ipp_format_groups_and_continuations() {
    fn reply(group: u8, repeat: bool) -> Vec<u8> {
        let mut body = b"\x01\x01\0\0\0\0\0\x0b\x01".to_vec();
        body.push(group);
        for (name, fmt) in [
            ("document-format-supported", "application/postscript"),
            (
                if repeat {
                    ""
                } else {
                    "document-format-default"
                },
                "application/pdf",
            ),
        ] {
            body.push(0x49);
            for part in [name, fmt] {
                body.extend_from_slice(&(part.len() as u16).to_be_bytes());
                body.extend_from_slice(part.as_bytes());
            }
        }
        body.push(3);
        let mut out = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend(body);
        out
    }
    let mut msg = reply(4, true);
    for n in 0..msg.len() {
        assert_eq!(ipp::attributes(&msg[..n], 11), None)
    }
    assert_eq!(
        ipp::attributes(&msg, 11),
        Some(Ok(ipp::Attributes {
            pdf: true,
            postscript: true,
            pcl: false,
            job: false
        }))
    );
    assert_eq!(ipp::attributes(&msg, 12), Some(Err(())));
    assert_eq!(ipp::response(&msg, 11), Some(false));
    assert_eq!(
        ipp::attributes(&reply(2, true), 11),
        Some(Ok(ipp::Attributes::default()))
    );
    assert!(!ipp::attributes(&reply(4, false), 11).unwrap().unwrap().pdf);
    *msg.last_mut().unwrap() = 0x49;
    assert_eq!(ipp::attributes(&msg, 11), Some(Err(())));
}

#[test]
fn pcl5_text_only_and_page_boundaries() {
    use driver::pcl5;
    let header = b"\x1bE\x1b(0N\x1b(s0p10h12v0s0b3T\x1b&l6D";
    let job = pcl5("größer\tü\r\nOK\n".as_bytes()).unwrap();
    assert_eq!(
        job.strip_prefix(header.as_slice()).unwrap(),
        b"gr\xf6\xdfer  \xfc\r\nOK\x0c\x1bE"
    );
    for invalid in [
        b"".as_slice(),
        b"\x1bE",
        b"a\x0cb",
        b"\0",
        "€".as_bytes(),
        b"\xff",
    ] {
        assert!(pcl5(invalid).is_none());
    }
    for (lines, pages) in [(1, 1), (57, 1), (58, 1), (59, 2), (116, 2), (5800, 100)] {
        let job = pcl5("row\n".repeat(lines).as_bytes()).unwrap();
        assert_eq!(job.iter().filter(|&&b| b == 12).count(), pages);
    }
    assert!(pcl5(&[10; 5801]).is_none());
    let wide = pcl5(&[b'x'; 77]).unwrap();
    assert!(wide.ends_with(b"x\r\nx\x0c\x1bE"));
}
#[test]
fn pcl5_requires_explicit_selection() {
    use driver::Driver;
    use ipp::Format;
    for uri in [
        "pcl5+usb://ab01:1234",
        "pcl5+socket://192.0.2.1:9100",
        "pcl5+ipp://printer.example.org/ipp/print",
    ] {
        let d = Driver::parse(uri).unwrap();
        assert_eq!(d.format(), Format::Pcl5);
        assert!(d.text());
        assert_ne!(Driver::parse(&uri[5..]).unwrap().format(), Format::Pcl5);
    }
    for uri in [
        "pcl5+ps+ipp://laser/p",
        "pcl5+pcl5+socket://192.0.2.1",
        "pcl5+usb://aa:bb",
        "pcl5+ipp://laser",
        "pcl5+socket://192.0.2.1/print",
    ] {
        assert!(Driver::parse(uri).is_none());
    }
    let header = ipp::Printer::parse("ipp://laser/p")
        .unwrap()
        .header(23, 7, Format::Pcl5);
    assert!(header.ends_with(b"application/vnd.hp-PCL\x03"));
}
#[test]
fn pcl_format_is_not_pclxl_or_a_generic_raw_queue() {
    for (fmt, ok) in [
        ("application/vnd.hp-PCL", true),
        ("application/vnd.hp-pcl", true),
        ("application/vnd.hp-PCLXL", false),
        ("application/octet-stream", false),
        ("application/pcl", false),
    ] {
        let mut body =
            b"\x01\x01\0\0\0\0\0\x0b\x01\x04\x49\0\x19document-format-supported".to_vec();
        body.extend_from_slice(&(fmt.len() as u16).to_be_bytes());
        body.extend_from_slice(fmt.as_bytes());
        body.push(3);
        let mut reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        reply.extend(body);
        let data = ipp::attributes(&reply, 11).unwrap().unwrap();
        assert_eq!(data.pcl, ok);
        assert!(!data.pdf && !data.postscript);
    }
}
