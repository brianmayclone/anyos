//! Decide whether a second origin may receive the original request.
use crate::url::Url;

pub fn allowed(from: &Url, to: &Url, request: &str) -> bool {
    if from.port == to.port && from.scheme == to.scheme && from.host.eq_ignore_ascii_case(&to.host)
    {
        return true;
    }
    for line in request.lines().skip(1).take_while(|line| !line.is_empty()) {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if ["Authorization", "Proxy-Authorization", "Cookie"]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
        {
            return false;
        }
        if name.eq_ignore_ascii_case("Content-Type")
            && value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/x-www-form-urlencoded")
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url::parse_url;

    #[test]
    fn credentials_stay_on_origin() {
        let site = parse_url("https://example.com/account").unwrap();
        let same = parse_url("https://EXAMPLE.com/other").unwrap();
        for dest in [
            "https://other.example.com",
            "http://example.com",
            "https://example.com:444/",
        ] {
            let other = parse_url(dest).unwrap();
            assert!(allowed(&site, &other, "GET / HTTP/1.1\r\nAccept: */*\r\n"));
            for header in [
                "authorization: Bearer test",
                "Cookie: example",
                "Proxy-Authorization: test",
                "Content-Type: application/x-www-form-urlencoded; charset=UTF-8",
            ] {
                let req = format!("POST / HTTP/1.1\r\n{header}\r\n\r\n");
                assert!(allowed(&site, &same, &req));
                assert!(!allowed(&site, &other, &req));
            }
        }
    }
}
