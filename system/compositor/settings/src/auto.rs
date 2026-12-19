// Included in domain::local, shared enrollment storage and locking.
#[derive(Clone)]
pub struct Endpoint {
    pub dns: String,
    pub host: String,
    pub pin: String,
    pub trusted: bool,
    pub name: String,
}
pub fn endpoint() -> ResultOf<Option<Endpoint>> {
    if identity()?.is_none() {
        return Ok(None);
    }
    let m = load(if exists(LIVE) { LIVE } else { PENDING })?;
    Ok(Some(Endpoint {
        dns: m.dns.clone(),
        host: m.host.clone(),
        pin: m.pin.clone(),
        name: m.name.clone(),
        trusted: true,
    }))
}

fn probe(host: &str, ca: &[u8]) -> Option<String> {
    use core::fmt::Write;
    extern "C" {
        fn directory_probe(
            socket: *const tls::Socket,
            seed: *const u8,
            name: *const u8,
            ca: *const u8,
            size: usize,
            days: u32,
            seconds: u32,
            pin: *mut u8,
        ) -> i32;
    }
    let (socket, mut seed) = tls::open(host, [0; 32], 9000)?;
    let mut time = [0; 8];
    sys::time(&mut time);
    let year = u16::from_le_bytes([time[0], time[1]]) as u32;
    if year < 1970 || !(1..=12).contains(&time[2]) || !(1..=31).contains(&time[3]) {
        return None;
    }
    let y = year - 1;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = 365 * y + y / 4 - y / 100
        + y / 400
        + 366
        + [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][time[2] as usize - 1]
        + (leap && time[2] > 2) as u32
        + time[3] as u32
        - 1;
    let seconds = time[4] as u32 * 3600 + time[5] as u32 * 60 + time[6] as u32;
    let mut pin = [0; 32];
    let ok = unsafe {
        directory_probe(
            &*socket,
            seed.as_ptr(),
            format!("{host}\0").as_ptr(),
            ca.as_ptr(),
            ca.len(),
            days,
            seconds,
            pin.as_mut_ptr(),
        )
    };
    wipe(&mut seed);
    if ok != 1 {
        return None;
    }
    let mut text = String::new();
    for b in pin {
        let _ = write!(text, "{b:02x}");
    }
    Some(text)
}

pub fn discover(input: &str) -> ResultOf<Endpoint> {
    let _lock = lock()?;
    if let Some(e) = endpoint()? {
        return Ok(e);
    }
    let domain = input.trim().trim_end_matches('.').to_ascii_lowercase();
    if !dns(&domain) || !domain.contains('.') {
        return Err("Enter the full DNS domain.");
    }
    let ca_path = "/System/users/directory/ca.der";
    let ca = if exists(ca_path) {
        check(ca_path, false)?;
        let bytes = fs::read_to_vec(ca_path).map_err(|_| STORE)?;
        if bytes.is_empty() {
            return Err(STORE);
        }
        bytes
    } else {
        Vec::new()
    };
    let mut buf = [0; 256];
    let n = sys::get_hostname(&mut buf) as usize;
    let local = str::from_utf8(buf.get(..n).unwrap_or_default())
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default();
    let name = if label(local)
        && local.len() <= 15
        && !local.eq_ignore_ascii_case("anyos")
        && !local.eq_ignore_ascii_case("localhost")
        && local.bytes().any(|b| b.is_ascii_alphabetic())
    {
        local.to_ascii_uppercase()
    } else {
        let mut id = [0; 4];
        if !sys::random_strong(&mut id) {
            return Err(IO);
        }
        format!("ANYOS-{:08X}", u32::from_le_bytes(id))
    };
    for host in crate::locator::controllers(&domain)? {
        if let Some(pin) = probe(&host, &ca) {
            return Ok(Endpoint {
                dns: domain,
                host,
                pin,
                trusted: !ca.is_empty(),
                name,
            });
        }
    }
    Err("No reachable LDAPS controller. Check network and certificate.")
}

pub fn enroll(e: &Endpoint, user: &str, password: &str) -> ResultOf<()> {
    let _lock = lock()?;
    let user = user.trim().to_ascii_lowercase();
    let upn = if user.contains('@') {
        user
    } else {
        format!("{user}@{}", e.dns)
    };
    if upn.len() > 31
        || !upn
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"@._-".contains(&c))
        || !matches!(upn.split_once('@'),Some((u,d)) if !u.is_empty()&&d==e.dns)
    {
        return Err("Check the username and domain (31 characters including domain).");
    }
    let existing = endpoint()?;
    if let Some(old) = &existing {
        if old.pin != e.pin || old.dns != e.dns || old.host != e.host || old.name != e.name {
            return Err(ID);
        }
        if !exists(LIVE) {
            activate(load(PENDING)?)?;
        }
    }
    let mut conn = Connection::connect(&e.host, &e.pin, &upn, password)?;
    let mut m = if existing.is_some() {
        load(LIVE)?
    } else {
        Machine {
            host: e.host.clone(),
            pin: e.pin.clone(),
            dns: e.dns.clone(),
            short: String::new(),
            name: e.name.clone(),
            container: String::new(),
            guid: String::new(),
            secret: random()?,
        }
    };
    let profile = m.account(&mut conn, &upn)?;
    if existing.is_none() {
        m.short = m.discover_short(&mut conn)?;
        let root = m.root();
        let objects = conn.base(&root, &["wellKnownObjects"])?;
        m.container = objects
            .iter()
            .flat_map(|(_, items)| items)
            .filter_map(|s| str::from_utf8(s).ok())
            .find_map(|s| {
                let (key, dn) = s.split_at_checked(38)?;
                key.eq_ignore_ascii_case("B:32:AA312825768811D1ADED00C04FD8D5CD:")
                    .then(|| String::from(dn))
            })
            .unwrap_or_else(|| format!("CN=Computers,{root}"));
        m.validate()?;
        save(&m, PENDING)?;
        if let Err(err) = m.create(&mut conn) {
            if err != IO && err != BAD {
                fs::unlink(PENDING);
            }
            return Err(err);
        }
        drop(conn);
        activate(m).map_err(|_| RECOVERY)?;
    } else {
        drop(conn);
    }
    // No local account until the complete applicable policy set was checked.
    let m = load(LIVE)?;
    let suffix =
        rights(&m).map_err(|_| "Computer joined. Retry after checking SYSVOL and policies.")?;
    if anyos_std::users::configure_directory(0, &m.short, &format!("{profile}{suffix}")) == u32::MAX
    {
        return Err("Computer joined. Check existing accounts and storage.");
    }
    Ok(())
}
