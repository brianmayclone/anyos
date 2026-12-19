//! Computer enrollment over pinned LDAPS. Shared by Settings and domain-sync.
//! Only a new computer object can be provisioned. No account takeover or reset.
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use core::str;
#[path = "../../login/src/ldap_wire.rs"]
pub(crate) mod wire;
use wire::{header, take, tlv, Transport};
#[cfg(not(test))]
#[path = "../../login/src/ldap_tls.rs"]
mod tls;
#[cfg(test)]
use crate::test_tls as tls;
type ResultOf<T> = Result<T, &'static str>;
type Attributes = Vec<(String, Vec<Vec<u8>>)>;
const BAD: &str = "Invalid LDAP response.";
const IO: &str = "Directory connection failed.";
const ID: &str = "Directory identity mismatch.";
fn wipe(data: &mut [u8]) {
    for b in data {
        unsafe { core::ptr::write_volatile(b, 0) }
    }
}
fn field<'a>(p: &mut &'a [u8], tag: u8) -> ResultOf<&'a [u8]> {
    take(p, tag).ok_or(BAD)
}
fn single<'a>(attrs: &'a Attributes, name: &str) -> ResultOf<&'a [u8]> {
    let values = &attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .ok_or(ID)?
        .1;
    if values.len() != 1 || values[0].is_empty() {
        return Err(ID);
    }
    Ok(&values[0])
}
fn fingerprint(pin: &str) -> ResultOf<[u8; 32]> {
    let mut out = [0; 32];
    if pin.len() != 64 || !pin.is_ascii() {
        return Err("Expected SHA-256 certificate pin.");
    }
    for (n, item) in out.iter_mut().enumerate() {
        *item = u8::from_str_radix(&pin[n * 2..n * 2 + 2], 16).map_err(|_| ID)?;
    }
    Ok(out)
}

enum Control {
    None,
    DomainScope,
    Dacl,
}
pub struct Connection {
    io: Box<tls::Socket>,
    serial: u8,
}
impl Connection {
    fn connect(host: &str, pin: &str, dn: &str, password: &str) -> ResultOf<Self> {
        if dn.is_empty()
            || dn.len() > 2048
            || password.is_empty()
            || password.len() > 1024
            || password.contains('\0')
        {
            return Err("Enter the AD account and password.");
        }
        let mut c = Self {
            io: tls::connect(host, fingerprint(pin)?, 60000)
                .ok_or("LDAPS server or certificate check failed.")?,
            serial: 0,
        };
        let mut bind = vec![2, 1, 3];
        bind.extend(tlv(4, dn.as_bytes()));
        header(&mut bind, 128, password.len());
        bind.extend_from_slice(password.as_bytes());
        c.send(0x60, bind, Control::None)?;
        c.finish(0x61)?;
        Ok(c)
    }
    fn send(&mut self, op: u8, mut data: Vec<u8>, control: Control) -> ResultOf<()> {
        self.serial = self.serial % 127 + 1;
        let mut body = vec![2, 1, self.serial];
        header(&mut body, op, data.len());
        body.reserve(data.len() + 64);
        body.extend_from_slice(&data);
        wipe(&mut data);
        // Limit subtree searches to this naming context (no referrals).
        if matches!(control, Control::DomainScope) {
            let mut ctl = tlv(4, b"1.2.840.113556.1.4.1339");
            ctl.extend([1, 1, 255]);
            body.extend(tlv(0xa0, &tlv(48, &ctl)));
        }
        if matches!(control, Control::Dacl) {
            let mut ctl = tlv(4, b"1.2.840.113556.1.4.801");
            ctl.extend([1, 1, 255]);
            ctl.extend(tlv(4, &[48, 3, 2, 1, 4]));
            body.extend(tlv(0xa0, &tlv(48, &ctl)));
        }
        let mut msg = tlv(48, &body);
        wipe(&mut body);
        let sent = self.io.send(&msg);
        wipe(&mut msg);
        sent.ok_or(IO)
    }
    fn recv(&mut self, tag: u8) -> ResultOf<Vec<u8>> {
        let mut h = [0; 4];
        self.io.read(&mut h[..2]).ok_or(IO)?;
        if h[0] != 48 {
            return Err(BAD);
        }
        let n = if h[1] < 128 {
            h[1] as usize
        } else {
            let l = (h[1] & 127) as usize;
            if !(1..=4).contains(&l) {
                return Err(BAD);
            }
            h = [0; 4];
            self.io.read(&mut h[4 - l..]).ok_or(IO)?;
            u32::from_be_bytes(h) as usize
        };
        if n > 65535 {
            return Err("LDAP response exceeds limit.");
        }
        let mut content = vec![0; n];
        self.io.read(&mut content).ok_or(IO)?;
        let mut p = &content[..];
        if field(&mut p, 2)? != [self.serial] {
            return Err(BAD);
        }
        let body = field(&mut p, tag)?;
        if !p.is_empty() {
            return Err(BAD);
        }
        Ok(body.to_vec())
    }
    fn finish(&mut self, tag: u8) -> ResultOf<()> {
        let res = self.recv(tag)?;
        let mut p = &res[..];
        let code = field(&mut p, 10)?;
        field(&mut p, 4)?;
        field(&mut p, 4)?;
        match code {
            [0] if p.is_empty() => Ok(()),
            [49] => Err("AD did not accept the credentials."),
            [50] => Err("AD did not grant permission to create the computer."),
            [68] => Err("Computer already exists. Choose a new name."),
            [19] => Err("AD rejected the computer account attributes."),
            [32] => Err("Check the computer container in AD."),
            _ => Err("Directory operation rejected."),
        }
    }
    pub fn base(&mut self, dn: &str, attrs: &[&str]) -> ResultOf<Attributes> {
        self.search(dn, attrs, None)
    }
    fn search(&mut self, dn: &str, attrs: &[&str], nc: Option<&str>) -> ResultOf<Attributes> {
        self.query(dn, attrs, nc.map(|v| ("nCName", v)), nc.is_some() as u8)
    }
    fn query(
        &mut self,
        dn: &str,
        attrs: &[&str],
        filter: Option<(&str, &str)>,
        scope: u8,
    ) -> ResultOf<Attributes> {
        if dn.len() > 4096
            || attrs.is_empty()
            || attrs.len() > 48
            || attrs.iter().any(|a| a.len() > 128)
        {
            return Err(BAD);
        }
        let mut req = tlv(4, dn.as_bytes());
        req.extend([10, 1, scope, 10, 1, 0, 2, 1, 1, 2, 1, 10, 1, 1, 0]);
        if let Some((key, domain)) = filter {
            let mut f = tlv(4, key.as_bytes());
            f.extend(tlv(4, domain.as_bytes()));
            req.extend(tlv(0xa3, &f));
        } else {
            req.extend(tlv(0x87, b"objectClass"));
        }
        let mut list = Vec::new();
        for a in attrs {
            list.extend(tlv(4, a.as_bytes()));
        }
        req.extend(tlv(48, &list));
        let control = if scope == 2 {
            Control::DomainScope
        } else if attrs
            .iter()
            .any(|s| s.eq_ignore_ascii_case("nTSecurityDescriptor"))
        {
            Control::Dacl
        } else {
            Control::None
        };
        self.send(0x63, req, control)?;
        let data = self.recv(0x64)?;
        self.finish(0x65)?;
        let mut entry = &data[..];
        let returned = field(&mut entry, 4)?;
        if scope == 0 && !returned.eq_ignore_ascii_case(dn.as_bytes()) {
            return Err(ID);
        }
        let mut rest = field(&mut entry, 48)?;
        if !entry.is_empty() {
            return Err(BAD);
        }
        let mut result = Attributes::new();
        while !rest.is_empty() {
            let mut a = field(&mut rest, 48)?;
            let name = str::from_utf8(field(&mut a, 4)?).map_err(|_| BAD)?;
            if !attrs.iter().any(|s| s.eq_ignore_ascii_case(name))
                || result.iter().any(|(s, _)| s.eq_ignore_ascii_case(name))
            {
                return Err(BAD);
            }
            let mut vals = field(&mut a, 49)?;
            if !a.is_empty() || vals.is_empty() {
                return Err(BAD);
            }
            let mut items = Vec::new();
            while !vals.is_empty() {
                if items.len() >= 1024 {
                    return Err(BAD);
                }
                items.push(field(&mut vals, 4)?.to_vec());
            }
            result.push((String::from(name), items));
        }
        Ok(result)
    }
}

fn label(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
fn dns(s: &str) -> bool {
    s.len() <= 253 && s.split('.').all(label)
}
fn wire_guid(raw: &[u8]) -> ResultOf<String> {
    use core::fmt::Write;
    if raw.len() != 16 {
        return Err(ID);
    }
    let mut s = String::new();
    for b in raw {
        let _ = write!(s, "{b:02x}");
    }
    Ok(s)
}
fn attr(key: &str, values: &[&str]) -> Vec<u8> {
    let mut a = tlv(4, key.as_bytes());
    let mut set = Vec::new();
    for v in values {
        set.extend(tlv(4, v.as_bytes()));
    }
    a.extend(tlv(49, &set));
    tlv(48, &a)
}

struct Machine {
    host: String,
    pin: String,
    dns: String,
    short: String,
    name: String,
    container: String,
    guid: String,
    secret: String,
}
impl Drop for Machine {
    fn drop(&mut self) {
        wipe(unsafe { self.secret.as_bytes_mut() });
    }
}
impl Machine {
    fn root(&self) -> String {
        self.dns
            .split('.')
            .map(|s| format!("DC={s}"))
            .collect::<Vec<_>>()
            .join(",")
    }
    fn dn(&self) -> String {
        format!("CN={},{}", self.name, self.container)
    }
    fn validate(&self) -> ResultOf<()> {
        fingerprint(&self.pin)?;
        let root = self.root();
        if !dns(&self.host)
            || !dns(&self.dns)
            || !self.dns.contains('.')
            || !label(&self.name)
            || self.name.len() > 15
            || self.name.bytes().all(|c| c.is_ascii_digit())
            || !label(&self.short)
            || self.short.len() > 15
            || self.container.len() > 1024
            || self.container.chars().any(|c| c.is_control() || c == '|')
            || !self
                .container
                .to_ascii_lowercase()
                .ends_with(&format!(",{}", root.to_ascii_lowercase()))
            || self.secret.len() != 64
            || !self
                .secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'!')
        {
            return Err("Check DNS domain, server, NetBIOS, computer name and OU.");
        }
        Ok(())
    }
    fn check_domain(&self, c: &mut Connection) -> ResultOf<()> {
        if self.short.eq_ignore_ascii_case(&self.discover_short(c)?) {
            Ok(())
        } else {
            Err(ID)
        }
    }
    fn discover_short(&self, c: &mut Connection) -> ResultOf<String> {
        let dse = c.base("", &["defaultNamingContext", "configurationNamingContext"])?;
        let root = self.root();
        if !single(&dse, "defaultNamingContext")?.eq_ignore_ascii_case(root.as_bytes()) {
            return Err(ID);
        }
        let config = str::from_utf8(single(&dse, "configurationNamingContext")?).map_err(|_| ID)?;
        let partition = c.search(
            &format!("CN=Partitions,{config}"),
            &["nETBIOSName", "dnsRoot"],
            Some(&root),
        )?;
        if !single(&partition, "dnsRoot")?.eq_ignore_ascii_case(self.dns.as_bytes()) {
            return Err(ID);
        }
        Ok(str::from_utf8(single(&partition, "nETBIOSName")?)
            .map_err(|_| ID)?
            .to_ascii_uppercase())
    }
    fn account(&self, c: &mut Connection, upn: &str) -> ResultOf<String> {
        let row = c.query(
            &self.root(),
            &[
                "distinguishedName",
                "objectGUID",
                "userPrincipalName",
                "sAMAccountType",
            ],
            Some(("userPrincipalName", upn)),
            2,
        )?;
        if !single(&row, "userPrincipalName")?.eq_ignore_ascii_case(upn.as_bytes())
            || single(&row, "sAMAccountType")? != b"805306368"
        {
            return Err(ID);
        }
        let dn = str::from_utf8(single(&row, "distinguishedName")?).map_err(|_| ID)?;
        if dn.contains('|') || dn.chars().any(char::is_control) {
            return Err(ID);
        }
        let guid = wire_guid(single(&row, "objectGUID")?)?;
        Ok(format!(
            "ad|{}|{}|{upn}|{dn}|{guid}|@tokenGroups",
            self.host, self.pin
        ))
    }
    fn create(&self, c: &mut Connection) -> ResultOf<()> {
        self.validate()?;
        self.check_domain(c)?;
        let fqdn = format!("{}.{}", self.name, self.dns);
        let mut attributes = Vec::new();
        attributes.extend(attr("objectClass", &["computer"]));
        attributes.extend(attr("sAMAccountName", &[&format!("{}$", self.name)]));
        attributes.extend(attr("userAccountControl", &["4096"]));
        attributes.extend(attr("dNSHostName", &[&fqdn]));
        attributes.extend(attr("operatingSystem", &["anyOS"]));
        attributes.extend(attr(
            "servicePrincipalName",
            &[&format!("HOST/{}", self.name), &format!("HOST/{fqdn}")],
        ));
        // Include the quoted UTF-16LE password in the Add. Never reset a preexisting object.
        let mut key = tlv(4, b"unicodePwd");
        let length = 2 * (self.secret.len() + 2);
        let mut value = Vec::new();
        header(&mut value, 4, length);
        header(&mut key, 49, length + value.len());
        key.extend(value);
        let mut dn = tlv(4, self.dn().as_bytes());
        let mut prefix = Vec::new();
        header(&mut prefix, 48, key.len() + length);
        header(
            &mut dn,
            48,
            attributes.len() + prefix.len() + key.len() + length,
        );
        dn.extend(attributes);
        dn.extend(prefix);
        dn.extend(key);
        dn.reserve(length);
        for ch in [b'"'].into_iter().chain(self.secret.bytes()).chain([b'"']) {
            dn.extend([ch, 0]);
        }
        c.send(0x68, dn, Control::None)?;
        c.finish(0x69)
    }
    fn authenticate(&self) -> ResultOf<(Connection, String)> {
        self.validate()?;
        let mut c = Connection::connect(&self.host, &self.pin, &self.dn(), &self.secret)?;
        self.check_domain(&mut c)?;
        let entry = c.base(
            &self.dn(),
            &[
                "objectGUID",
                "sAMAccountName",
                "dNSHostName",
                "userAccountControl",
                "servicePrincipalName",
            ],
        )?;
        let guid = wire_guid(single(&entry, "objectGUID")?)?;
        let flags = str::from_utf8(single(&entry, "userAccountControl")?)
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(ID)?;
        let fqdn = format!("{}.{}", self.name, self.dns);
        let spns = &entry
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("servicePrincipalName"))
            .ok_or(ID)?
            .1;
        if flags & 0x3002 != 0x1000
            || (!self.guid.is_empty() && guid != self.guid)
            || !single(&entry, "sAMAccountName")?
                .eq_ignore_ascii_case(format!("{}$", self.name).as_bytes())
            || !single(&entry, "dNSHostName")?.eq_ignore_ascii_case(fqdn.as_bytes())
            || !spns
                .iter()
                .any(|v| v.eq_ignore_ascii_case(format!("HOST/{fqdn}").as_bytes()))
        {
            return Err(ID);
        }
        Ok((c, guid))
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires tests/directory_ad.sh --join"]
fn private_join() {
    let read = |name| std::fs::read_to_string(name).unwrap();
    let mut m = Machine {
        host: "127.0.0.1".into(),
        pin: read("pin").trim().into(),
        dns: "lab.test".into(),
        short: "LAB".into(),
        name: "ANYOS01".into(),
        container: "CN=Computers,DC=lab,DC=test".into(),
        guid: String::new(),
        secret: read("machine"),
    };
    let bind = || Connection::connect(&m.host, &m.pin, "alice@lab.test", &read("pass")).unwrap();
    assert!(
        Connection::connect(&m.host, &"0".repeat(64), "alice@lab.test", &read("pass")).is_err()
    );
    assert!(m
        .account(&mut bind(), "alice@lab.test")
        .unwrap()
        .ends_with("|@tokenGroups"));
    m.create(&mut bind()).unwrap();
    assert!(m.create(&mut bind()).is_err());
    m.guid = m.authenticate().unwrap().1;
    assert_eq!(m.authenticate().unwrap().1, m.guid);
    m.guid = "0".repeat(32);
    assert!(m.authenticate().is_err());
}

#[cfg(not(test))]
mod local {
    use super::*;
    use anyos_std::{fs, process, sys};
    const DIR: &str = "/System/users/directory";
    const LIVE: &str = "/System/users/directory/machine.conf";
    const PENDING: &str = "/System/users/directory/machine.pending";
    const TEMP: &str = "/System/users/directory/machine.tmp";
    const LOCK: &str = "/System/users/directory/machine.lock";
    const STORE: &str = "Check protected machine storage and free space.";
    const RECOVERY: &str = "Incomplete join. Verify the computer before retrying.";
    struct Lock(u32);
    impl Drop for Lock {
        fn drop(&mut self) {
            fs::close(self.0);
        }
    }
    fn exists(path: &str) -> bool {
        fs::lstat(path, &mut [0; 7]) == 0
    }
    fn check(path: &str, dir: bool) -> ResultOf<()> {
        let mut st = [0; 7];
        if fs::lstat(path, &mut st) != 0
            || st[0] != dir as u32
            || st[2] & 1 != 0
            || st[3] != 0
            || (!dir && st[1] > 4096)
            || st[5] & (if path == "/System/users" { 0xee } else { 0xff }) != 0
        {
            return Err(STORE);
        }
        Ok(())
    }
    fn lock() -> ResultOf<Lock> {
        if process::getuid() != 0 {
            return Err("Administrator required.");
        }
        check("/System/users", true)?;
        if !exists(DIR) {
            if fs::mkdir(DIR) != 0 || fs::chmod(DIR, 0xf00) != 0 {
                return Err(STORE);
            }
        }
        check(DIR, true)?;
        if !exists(LOCK) {
            let fd = fs::open(LOCK, fs::O_CREATE | fs::O_WRITE);
            if fd == u32::MAX {
                return Err(STORE);
            }
            fs::close(fd);
            if fs::chmod(LOCK, 0xf00) != 0 {
                return Err(STORE);
            }
        }
        check(LOCK, false)?;
        let fd = fs::open(LOCK, fs::O_EXLOCK);
        if fd == u32::MAX {
            return Err("Another domain operation is in progress.");
        }
        Ok(Lock(fd))
    }
    fn load(path: &str) -> ResultOf<Machine> {
        check(path, false)?;
        let mut data = fs::read_to_vec(path).map_err(|_| STORE)?;
        let parsed = (|| {
            let parts: Vec<_> = str::from_utf8(&data)
                .map_err(|_| STORE)?
                .split('|')
                .collect();
            let [host, pin, dns, short, name, container, guid, secret] = parts.as_slice() else {
                return Err(STORE);
            };
            let m = Machine {
                host: String::from(*host),
                pin: String::from(*pin),
                dns: String::from(*dns),
                short: String::from(*short),
                name: String::from(*name),
                container: String::from(*container),
                guid: String::from(*guid),
                secret: String::from(*secret),
            };
            m.validate()?;
            if (path == LIVE || !m.guid.is_empty())
                && (m.guid.len() != 32 || !m.guid.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(STORE);
            }
            Ok(m)
        })();
        wipe(&mut data);
        parsed
    }
    fn save(m: &Machine, path: &str) -> ResultOf<()> {
        if exists(TEMP) {
            check(TEMP, false)?;
            if fs::unlink(TEMP) != 0 {
                return Err(STORE);
            }
        }
        let fd = fs::open(TEMP, fs::O_CREATE | fs::O_WRITE | fs::O_SYNC);
        if fd == u32::MAX {
            return Err(STORE);
        }
        let mut data = format!(
            "{}|{}|{}|{}|{}|{}|{}|",
            m.host, m.pin, m.dns, m.short, m.name, m.container, m.guid
        )
        .into_bytes();
        data.extend_from_slice(m.secret.as_bytes());
        let ok = fs::chmod(TEMP, 0xf00) == 0
            && check(TEMP, false).is_ok()
            && fs::write(fd, &data) as usize == data.len()
            && fs::fsync(fd as i32);
        fs::close(fd);
        wipe(&mut data);
        if !ok {
            return Err(STORE);
        }
        let reread = load(TEMP)?;
        if reread.secret != m.secret
            || reread.guid != m.guid
            || reread.dn() != m.dn()
            || reread.host != m.host
            || reread.pin != m.pin
            || reread.dns != m.dns
            || reread.short != m.short
        {
            return Err(STORE);
        }
        if fs::rename(TEMP, path) != 0 {
            return Err(STORE);
        }
        fs::sync();
        check(path, false)
    }
    fn random() -> ResultOf<String> {
        use core::fmt::Write;
        let mut bytes = [0u8; 30];
        if !sys::random_strong(&mut bytes) {
            return Err("Random source unavailable.");
        }
        let mut password = String::with_capacity(64);
        for b in &bytes {
            let _ = write!(password, "{b:02x}");
        }
        wipe(&mut bytes);
        password.push_str("Aa1!");
        Ok(password)
    }
    fn activate(mut machine: Machine) -> ResultOf<()> {
        let (_, guid) = machine.authenticate()?;
        machine.guid = guid;
        save(&machine, LIVE)?;
        fs::unlink(PENDING);
        Ok(())
    }
    include!("auto.rs");
    pub fn verify() -> ResultOf<()> {
        let _lock = lock()?;
        if exists(LIVE) {
            load(LIVE)?.authenticate()?;
            Ok(())
        } else {
            activate(load(PENDING)?)
        }
    }
    pub fn identity() -> ResultOf<Option<(String, String, bool)>> {
        if process::getuid() != 0 {
            return Err(STORE);
        }
        let joined = exists(LIVE);
        if !joined && !exists(PENDING) {
            return Ok(None);
        }
        check(DIR, true)?;
        let m = load(if joined { LIVE } else { PENDING })?;
        Ok(Some((m.name.clone(), m.dns.clone(), joined)))
    }
    fn rights(m: &Machine) -> ResultOf<String> {
        let (mut c, _) = m.authenticate()?;
        crate::gpo::select(
            &mut c,
            &m.root(),
            &m.dn(),
            &m.host,
            &m.dns,
            &format!("{}\\{}$", m.short, m.name),
            &m.secret,
        )
    }
    pub fn sync_rights() -> ResultOf<Option<(String, String, String, String, String)>> {
        if !exists(LIVE) {
            return Ok(None);
        }
        let _lock = lock()?;
        let m = load(LIVE)?;
        let rights = rights(&m)?;
        let current = load(LIVE)?;
        if m.guid != current.guid
            || m.secret != current.secret
            || m.host != current.host
            || m.pin != current.pin
            || m.dn() != current.dn()
            || m.short != current.short
            || m.dns != current.dns
        {
            return Err(ID);
        }
        Ok(Some((
            m.dns.clone(),
            m.short.clone(),
            m.host.clone(),
            m.pin.clone(),
            rights,
        )))
    }
}
#[cfg(not(test))]
pub use local::*;
