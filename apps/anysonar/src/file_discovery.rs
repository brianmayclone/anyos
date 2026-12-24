//! Anonymous, bounded protocol discovery. SSH does not imply SFTP support.
use crate::util;
use anyos_std::net;
use anyos_std::{format, String, Vec};
fn exchange(ip: [u8; 4], port: u16, request: &[u8]) -> Vec<u8> {
    let fd = net::tcp_connect(&ip, port, 300);
    if fd == u32::MAX {
        return Vec::new();
    }
    let start = util::now_ms();
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < request.len() && util::now_ms().wrapping_sub(start) < 700 {
        let n = net::tcp_send(fd, &request[pos..]);
        if n == u32::MAX {
            break;
        }
        pos += n as usize;
        if n == 0 {
            util::sleep(5);
        }
    }
    while util::now_ms().wrapping_sub(start) < 700 && out.len() < 8192 {
        let n = net::tcp_recv_available(fd);
        if n >= u32::MAX - 1 {
            break;
        }
        if n == 0 {
            util::sleep(5);
            continue;
        }
        let mut b = [0; 1024];
        let n = net::tcp_recv(fd, &mut b);
        if n == 0 || n == u32::MAX {
            break;
        }
        out.extend_from_slice(&b[..n as usize]);
    }
    net::tcp_close(fd);
    out
}
pub fn ftp_banner(b: &[u8]) -> bool {
    core::str::from_utf8(b)
        .ok()
        .map(|s| {
            s.lines()
                .any(|l| l.starts_with("220 ") || l.starts_with("220-"))
        })
        .unwrap_or(false)
}
pub fn ssh_banner(b: &[u8]) -> bool {
    core::str::from_utf8(b)
        .ok()
        .map(|s| {
            s.lines()
                .any(|l| l.starts_with("SSH-2.0-") || l.starts_with("SSH-1.99-"))
        })
        .unwrap_or(false)
}
pub fn dav_response(b: &[u8]) -> bool {
    let Ok(s) = core::str::from_utf8(b) else {
        return false;
    };
    let Some((headers, _)) = s.split_once("\r\n\r\n") else {
        return false;
    };
    if !headers.starts_with("HTTP/1.") {
        return false;
    }
    headers.lines().skip(1).any(|l| {
        l.split_once(':')
            .map(|(k, v)| k.eq_ignore_ascii_case("dav") && !v.trim().is_empty())
            .unwrap_or(false)
    })
}
pub fn discover(ip: [u8; 4]) -> Vec<String> {
    let host = format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
    let mut out = Vec::new();
    let b = exchange(ip, 21, b"FEAT\r\nQUIT\r\n");
    if ftp_banner(&b) {
        out.push(format!("ftp://{}:21/", host));
        let text = String::from_utf8_lossy(&b).to_ascii_uppercase();
        if text
            .lines()
            .any(|l| l.trim() == "AUTH TLS" || l.trim().starts_with("AUTH TLS "))
        {
            out.push(format!("ftps://{}:21/", host));
        }
    }
    if let Ok(mut stream) = crate::drive_transport::Stream::connect(&host, 990, true) {
        if reply(&mut stream).map(|r| r.0) == Ok(220) {
            out.push(format!("ftps+implicit://{}:990/", host));
        }
    }
    if ssh_banner(&exchange(ip, 22, b"")) {
        out.push(format!("ssh://{}:22/", host));
    }
    let request = format!(
        "OPTIONS / HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        host
    );
    if dav_response(&exchange(ip, 80, request.as_bytes())) {
        out.push(format!("webdav://{}:80/", host));
    }
    // Diagnostic TLS OPTIONS is anonymous; no credentials or trust claim.
    let (_, https) = crate::port_tls::options(
        core::net::IpAddr::V4(core::net::Ipv4Addr::from(ip)),
        443,
        &host,
        8192,
    );
    if dav_response(&https) {
        out.push(format!("webdavs://{}:443/", host));
    }
    out
}
use crate::drive_transport::Stream;
fn reply(s: &mut Stream) -> Result<(u16, String), String> {
    let mut first = 0;
    for _ in 0..64 {
        let line = s.read_line(4096)?;
        if line.len() >= 4 && line.as_bytes()[..3].iter().all(u8::is_ascii_digit) {
            let code = line[..3].parse::<u16>().map_err(|_| "FTP code")?;
            if first == 0 {
                first = code;
            }
            if code == first && line.as_bytes()[3] == b' ' {
                return Ok((code, line));
            }
        }
    }
    Err("FTP response limit".into())
}
fn command(s: &mut Stream, c: &str) -> Result<(u16, String), String> {
    s.write_all(c.as_bytes())?;
    reply(s)
}
fn read_all(s: &mut Stream) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let mut b = [0; 4096];
        let n = s.read(&mut b)?;
        if n == 0 {
            return Ok(out);
        }
        if out.len() + n > 262144 {
            return Err("Response too large".into());
        }
        out.extend_from_slice(&b[..n]);
    }
}
fn b64(b: &[u8]) -> String {
    let a = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = ((c[0] as u32) << 16)
            | ((c.get(1).copied().unwrap_or(0) as u32) << 8)
            | c.get(2).copied().unwrap_or(0) as u32;
        s.push(a[(n >> 18) as usize] as char);
        s.push(a[((n >> 12) & 63) as usize] as char);
        s.push(if c.len() > 1 {
            a[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        s.push(if c.len() > 2 {
            a[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    s
}
pub fn list(source: &str, user: &str, password: &[u8]) -> Result<(Vec<String>, core::net::IpAddr), String> {
    if source.chars().any(|c| c.is_control())
        || user.chars().any(|c| c.is_control())
        || password.iter().any(|b| *b == 0 || *b == 10 || *b == 13)
    {
        return Err("Invalid input".into());
    }
    let (scheme, rest) = source.split_once("://").ok_or("Protocol missing")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.contains('@') {
        return Err("Enter the sign-in data separately".into());
    }
    let default = match scheme {
        "ftp" | "ftps" => 21,
        "ftps+implicit" => 990,
        "webdav" => 80,
        "webdavs" => 443,
        _ => {
            return Err(
                "SFTP file client not available yet; SSH alone does not confirm SFTP".into(),
            )
        }
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        (h, p.parse::<u16>().map_err(|_| "Invalid port")?)
    } else {
        (authority, default)
    };
    if port == 0
        || host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        return Err("Invalid server".into());
    }
    if path.contains(' ') || path.contains('#') || !path.is_ascii() {
        return Err("Enter the path as a percent-encoded URI".into());
    }
    let path = format!("/{}", path);
    if scheme.starts_with("webdav") {
        if scheme == "webdav" && (!user.is_empty() || !password.is_empty()) {
            return Err("Sign-in data requires WebDAVS".into());
        }
        let mut s = Stream::connect(host, port, scheme == "webdavs")?;
        let mut secret = user.as_bytes().to_vec();
        secret.push(b':');
        secret.extend_from_slice(password);
        let mut auth = if user.is_empty() {
            String::new()
        } else {
            format!("Authorization: Basic {}\r\n", b64(&secret))
        };
        secret.fill(0);
        let mut request=format!("PROPFIND {} HTTP/1.1\r\nHost: {}:{}\r\nDepth: 1\r\nContent-Length: 0\r\n{}Connection: close\r\n\r\n",path,host,port,auth).into_bytes();
        unsafe {
            auth.as_bytes_mut().fill(0);
        }
        let result = s.write_all(&request);
        request.fill(0);
        result?;
        let bytes = read_http(&mut s)?;
        let boundary = bytes
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("HTTP header missing")?;
        let head = core::str::from_utf8(&bytes[..boundary]).map_err(|_| "HTTP header UTF-8")?;
        if head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            != Some("207")
        {
            return Err("WebDAV listing refused (check sign-in and path)".into());
        }
        let body_bytes = http_body(head, &bytes[boundary + 4..])?;
        let body = core::str::from_utf8(&body_bytes).map_err(|_| "WebDAV body UTF-8")?;
        let mut out = Vec::new();
        for response in xml::all(body, "response").into_iter().take(1024) {
            if let Some(href) = xml::text(response, "href") {
                if !href.chars().any(|c| c.is_control()) {
                    out.push(href);
                }
            }
        }
        return Ok((out, s.ip()));
    }
    let path = decode_ftp_path(&path)?;
    let tls = scheme != "ftp";
    let mut s = Stream::connect(host, port, scheme == "ftps+implicit")?;
    if reply(&mut s)?.0 != 220 {
        return Err("FTP not ready".into());
    }
    if scheme == "ftps" {
        if command(&mut s, "AUTH TLS\r\n")?.0 != 234 {
            return Err("FTP TLS refused".into());
        }
        s.start_tls()?;
    }
    let login = if user.is_empty() { "anonymous" } else { user };
    let code = command(&mut s, &format!("USER {}\r\n", login))?.0;
    if code == 331 {
        let mut cmd = b"PASS ".to_vec();
        cmd.extend_from_slice(if password.is_empty() && login == "anonymous" {
            b"anysonar@"
        } else {
            password
        });
        cmd.extend_from_slice(b"\r\n");
        let result = s.write_all(&cmd);
        cmd.fill(0);
        result?;
        if reply(&mut s)?.0 != 230 {
            return Err("FTP sign-in failed".into());
        }
    } else if code != 230 {
        return Err("FTP sign-in refused".into());
    }
    if tls && (command(&mut s, "PBSZ 0\r\n")?.0 != 200 || command(&mut s, "PROT P\r\n")?.0 != 200) {
        return Err("FTP data encryption refused".into());
    }
    if path != "/" && command(&mut s, &format!("CWD {}\r\n", path))?.0 != 250 {
        return Err("FTP folder refused".into());
    }
    let (code, line) = command(&mut s, "EPSV\r\n")?;
    if code != 229 {
        return Err("FTP EPSV not supported".into());
    }
    let inner = line
        .split_once('(')
        .and_then(|(_, s)| s.split_once(')').map(|v| v.0))
        .ok_or("EPSV invalid")?;
    let delim = inner.chars().next().ok_or("EPSV empty")?;
    let port = inner
        .split(delim)
        .nth(3)
        .ok_or("EPSV port missing")?
        .parse::<u16>()
        .map_err(|_| "EPSV port invalid")?;
    if port == 0 {
        return Err("EPSV port zero".into());
    }
    let mut data = Stream::connect(host, port, false)?;
    let code = command(&mut s, "MLSD\r\n")?.0;
    if code != 125 && code != 150 {
        return Err("FTP MLSD not supported".into());
    }
    if tls {
        data.start_tls()?;
    }
    let bytes = read_all(&mut data)?;
    drop(data);
    if reply(&mut s)?.0 != 226 {
        return Err("FTP listing incomplete".into());
    }
    let _ = command(&mut s, "QUIT\r\n");
    let text = core::str::from_utf8(&bytes).map_err(|_| "FTP listing is not UTF-8")?;
    let rows = text
        .lines()
        .take(1024)
        .filter_map(|line| line.split_once(' '))
        .filter(|(facts, _)| !facts.contains("type=cdir;") && !facts.contains("type=pdir;"))
        .map(|(_, name)| String::from(name))
        .collect();
    Ok((rows, s.ip()))
}
fn read_http(s:&mut Stream)->Result<Vec<u8>,String>{
 let mut bytes=Vec::new();let mut buf=[0;4096];
 loop{let n=s.read(&mut buf)?;if n==0{return Ok(bytes);}if bytes.len()+n>262144{return Err("HTTP response too large".into());}bytes.extend_from_slice(&buf[..n]);
  if let Some(end)=bytes.windows(4).position(|w|w==b"\r\n\r\n"){
   let head=core::str::from_utf8(&bytes[..end]).map_err(|_|"HTTP head UTF-8")?;
   if head.lines().any(|line|line.split_once(':').map(|(k,_)|k.eq_ignore_ascii_case("content-length")||k.eq_ignore_ascii_case("transfer-encoding")).unwrap_or(false))&&http_body(head,&bytes[end+4..]).is_ok(){return Ok(bytes);}
  }else if bytes.len()>32768{return Err("HTTP header too large".into());}
 }
}
pub fn http_body(head: &str, body: &[u8]) -> Result<Vec<u8>, String> {
    let mut length = None;
    let mut encoding = None;
    for line in head.lines().skip(1) {
        if let Some((key,value))=line.split_once(':'){if key.eq_ignore_ascii_case("content-encoding")&&!value.trim().eq_ignore_ascii_case("identity"){return Err("HTTP content encoding not supported".into());}}
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                if length.is_some() {
                    return Err("HTTP duplicate length".into());
                }
                length = Some(
                    value
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| "HTTP length invalid")?,
                );
            }
            if key.eq_ignore_ascii_case("transfer-encoding") {
                if encoding.is_some() {
                    return Err("HTTP duplicate encoding".into());
                }
                encoding = Some(value.trim().to_ascii_lowercase());
            }
        }
    }
    if let Some(encoding) = encoding {
        if encoding != "chunked" || length.is_some() {
            return Err("HTTP encoding invalid".into());
        }
        let mut pos = 0;
        let mut out = Vec::new();
        for _ in 0..4096 {
            let end = body[pos..]
                .windows(2)
                .position(|s| s == b"\r\n")
                .map(|n| pos + n)
                .ok_or("HTTP chunk header missing")?;
            let size = core::str::from_utf8(&body[pos..end])
                .map_err(|_| "HTTP Chunk UTF-8")?
                .split(';')
                .next()
                .ok_or("HTTP chunk empty")?;
            if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("HTTP chunk length invalid".into());
            }
            let size = usize::from_str_radix(size, 16).map_err(|_| "HTTP chunk length invalid")?;
            pos = end + 2;
            if size == 0 {
                if body.get(pos..) == Some(b"\r\n") {
                    return Ok(out);
                }
                return Err("HTTP chunk trailer not supported".into());
            }
            if size > 262144 - out.len() || size > body.len().saturating_sub(pos) {
                return Err("HTTP chunk too large or cut off".into());
            }
            out.extend_from_slice(&body[pos..pos + size]);
            pos += size;
            if body.get(pos..pos + 2) != Some(b"\r\n") {
                return Err("HTTP chunk end missing".into());
            }
            pos += 2;
        }
        return Err("HTTP chunk limit".into());
    }
    if let Some(length) = length {
        if body.len() != length {
            return Err("HTTP length does not match".into());
        }
    }
    Ok(body.to_vec())
}

#[path = "discovery_xml.rs"]
mod xml;

pub fn decode_ftp_path(path: &str) -> Result<String, String> {
    let mut out = Vec::new();
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let byte = if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("Invalid path encoding".into());
            }
            let hex =
                core::str::from_utf8(&bytes[i + 1..i + 3]).map_err(|_| "Invalid path encoding")?;
            i += 2;
            u8::from_str_radix(hex, 16).map_err(|_| "Invalid path encoding")?
        } else {
            bytes[i]
        };
        if byte < 32 || byte == 127 {
            return Err("Control characters in the path".into());
        }
        out.push(byte);
        i += 1;
    }
    String::from_utf8(out).map_err(|_| "FTP path is not UTF-8".into())
}
