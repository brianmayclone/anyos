//! Computer policy selection within one pinned AD domain. Process domain
//! and OU links in precedence order, then enforced links from leaf to root.
//! No sites, forests, WMI interpreter or arbitrary conditional ACEs.
//! MS-GPOL 3.2.5.1.5–6 and MS-ADTS Apply-Group-Policy.
extern crate alloc;
use alloc::{format, string::String, vec, vec::Vec};

type ResultOf<T> = Result<T, &'static str>;
type Row = Vec<(String, Vec<Vec<u8>>)>;
type Plan = Vec<(String, u32)>;
const INVALID: &str = "Incomplete or ambiguous directory policy data.";
const FILTER: &str = "Cannot verify the computer policy security filter.";
const SCOPE: &str = "Unsupported domain, policy path or computer scope.";
const SECURITY: &str = "{827D319E-6EAC-11D2-A4EA-00C04F79F83A}";
const APPLY: [u8; 16] = [
    0x8f, 0xfd, 0xac, 0xed, 0xb3, 0xff, 0xd1, 0x11, 0xb4, 0x1d, 0, 0xa0, 0xc9, 0x68, 0xf9, 0x39,
];
const READ: u32 = 0x20014; // READ_CONTROL, LIST_CHILDREN, READ_PROPERTY
const CONTROL: u32 = 0x100;
const MAX_POLICIES: usize = 64;

fn attr<'a>(row: &'a Row, key: &str) -> ResultOf<Option<&'a [Vec<u8>]>> {
    let mut found = None;
    for (name, values) in row {
        if name
            .split(';')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case(key)
        {
            if found.is_some() || values.is_empty() || name.contains(';') {
                return Err(INVALID);
            }
            found = Some(values.as_slice());
        }
    }
    Ok(found)
}

fn one<'a>(row: &'a Row, key: &str) -> ResultOf<&'a [u8]> {
    match attr(row, key)? {
        Some([value]) => Ok(value),
        _ => Err(INVALID),
    }
}

fn text<'a>(row: &'a Row, key: &str) -> ResultOf<&'a str> {
    match attr(row, key)? {
        Some([value]) => core::str::from_utf8(value).map_err(|_| INVALID),
        None => Ok(""),
        _ => Err(INVALID),
    }
}

fn number(value: &str) -> ResultOf<u32> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID);
    }
    value.parse().map_err(|_| INVALID)
}

fn u16_at(data: &[u8], i: usize) -> ResultOf<usize> {
    Ok(u16::from_le_bytes(data.get(i..i + 2).ok_or(FILTER)?.try_into().unwrap()) as usize)
}

fn u32_at(data: &[u8], i: usize) -> ResultOf<u32> {
    Ok(u32::from_le_bytes(
        data.get(i..i + 4).ok_or(FILTER)?.try_into().unwrap(),
    ))
}

fn valid_sid(sid: &[u8]) -> bool {
    sid.len() >= 8 && sid[0] == 1 && sid[1] <= 15 && sid.len() == 8 + 4 * sid[1] as usize
}

fn computer_token(row: &Row) -> ResultOf<Vec<&[u8]>> {
    let classes = attr(row, "objectClass")?.ok_or(FILTER)?;
    let flags = number(text(row, "userAccountControl")?)?;
    let sid = one(row, "objectSid")?;
    if !classes.iter().any(|c| c.eq_ignore_ascii_case(b"computer"))
        || flags & (0x1000 | 0x2000) != 0x1000
        || flags & 2 != 0
        || sid.len() != 28
        || !sid.starts_with(&[1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0])
    {
        return Err(FILTER);
    }
    let groups = attr(row, "tokenGroups")?.ok_or(FILTER)?;
    // A base search for tokenGroups must include the primary group.
    let primary = number(text(row, "primaryGroupID")?)?.to_le_bytes();
    if groups.len() > 2048
        || !groups
            .iter()
            .any(|g| g.len() == 28 && g[..24] == sid[..24] && g[24..] == primary)
    {
        return Err(FILTER);
    }
    let mut token: Vec<&[u8]> = vec![
        sid,
        &[1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0],
        &[1, 1, 0, 0, 0, 0, 0, 5, 11, 0, 0, 0],
    ];
    for group in groups {
        if !valid_sid(group) {
            return Err(FILTER);
        }
        token.push(group);
    }
    Ok(token)
}

// Decode a self-relative security descriptor returned with SD_FLAGS=4.
// Check both AD generic read and the Apply Group Policy extended right.
// Unknown object-specific restrictions cannot be inferred from read access.
fn permitted(sd: &[u8], token: &[&[u8]]) -> ResultOf<bool> {
    if sd.first() != Some(&1) || u16_at(sd, 2)? & 0x8004 != 0x8004 {
        return Err(FILTER);
    }
    let offset = u32_at(sd, 16)? as usize;
    if offset < 20 || offset % 4 != 0 {
        return Err(FILTER);
    }
    let dacl = sd.get(offset..).ok_or(FILTER)?;
    let len = u16_at(dacl, 2)?;
    let count = u16_at(dacl, 4)?;
    if !matches!(dacl[0], 2 | 4) || len < 8 || len % 4 != 0 || len > dacl.len() || count > 1024 {
        return Err(FILTER);
    }
    let mut body = &dacl[8..len];
    let mut missing = READ | CONTROL;
    let mut denied = false;
    for _ in 0..count {
        let size = u16_at(body, 2)?;
        if size < 16 || size % 4 != 0 || size > body.len() {
            return Err(FILTER);
        }
        let ace = &body[..size];
        body = &body[size..];
        if ace[1] & 8 != 0 {
            continue;
        } // INHERIT_ONLY
        if !matches!(ace[0], 0 | 1 | 5 | 6) || ace[1] & !0x1f != 0 {
            return Err(FILTER);
        }
        let mut mask = u32_at(ace, 4)?;
        if mask & 0x10000000 != 0 {
            mask |= READ | CONTROL;
        }
        if mask & 0x80000000 != 0 {
            mask |= READ;
        }
        let mut pos = 8;
        if ace[0] >= 5 {
            if dacl[0] != 4 {
                return Err(FILTER);
            }
            let flags = u32_at(ace, 8)?;
            if flags & !3 != 0 {
                return Err(FILTER);
            }
            pos = 12;
            if flags & 1 != 0 {
                let id = ace.get(pos..pos + 16).ok_or(FILTER)?;
                pos += 16;
                if mask & READ != 0 {
                    return Err(FILTER);
                }
                if id != APPLY {
                    mask &= !CONTROL;
                }
            }
            if flags & 2 != 0 {
                pos += 16;
            }
        }
        let sid = ace.get(pos..).ok_or(FILTER)?;
        if !valid_sid(sid) {
            return Err(FILTER);
        }
        if mask & (READ | CONTROL) == 0 {
            continue;
        }
        // Only absolute domain/builtin trustees, Everyone, Authenticated
        // Users, Local System and Enterprise DCs have defined semantics here.
        if !(sid.len() == 28 && sid[..24] == token[0][..24]
            || sid.starts_with(&[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0])
            || matches!(
                sid,
                [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]
                    | [1, 1, 0, 0, 0, 0, 0, 5, 9 | 11 | 18, 0, 0, 0]
            ))
        {
            return Err(FILTER);
        }
        if token.contains(&sid) {
            if matches!(ace[0], 1 | 6) {
                denied |= mask & (READ | CONTROL) != 0;
            } else {
                missing &= !mask;
            }
        }
    }
    if body.iter().any(|b| *b != 0) {
        return Err(FILTER);
    }
    Ok(!denied && missing == 0)
}

fn guid(value: &str) -> bool {
    value.len() == 38
        && value.bytes().enumerate().all(|(i, b)| match i {
            0 => b == b'{',
            37 => b == b'}',
            9 | 14 | 19 | 24 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

fn security_extension(mut raw: &str) -> ResultOf<bool> {
    let mut security = false;
    while !raw.is_empty() {
        let (entry, tail) = raw
            .strip_prefix('[')
            .and_then(|v| v.split_once(']'))
            .ok_or(INVALID)?;
        if !entry.is_ascii()
            || entry.len() < 76
            || !entry
                .as_bytes()
                .chunks(38)
                .all(|c| guid(core::str::from_utf8(c).unwrap()))
        {
            return Err(INVALID);
        }
        security |= entry[..38].eq_ignore_ascii_case(SECURITY);
        raw = tail;
    }
    Ok(security)
}

fn scopes<'a>(dn: &'a str, computer: &'a str, domain: &str) -> ResultOf<Vec<&'a str>> {
    let expected = domain
        .split('.')
        .map(|part| format!("DC={part}"))
        .collect::<Vec<_>>()
        .join(",");
    if !dn.eq_ignore_ascii_case(&expected)
        || domain.is_empty()
        || !domain
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        || computer.len() > 2048
        || computer.contains(['\\', '+', ';', '"'])
        || computer.chars().any(char::is_control)
    {
        return Err(SCOPE);
    }
    let (name, mut parent) = computer.split_once(',').ok_or(SCOPE)?;
    if name.len() < 4 || !name.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("CN=")) {
        return Err(SCOPE);
    }
    let mut chain = Vec::new();
    while !parent.eq_ignore_ascii_case(dn) {
        let (part, next) = parent.split_once(',').ok_or(SCOPE)?;
        if part.len() < 4 || chain.len() >= 24 {
            return Err(SCOPE);
        }
        if part.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("OU=")) {
            chain.push(parent);
        } else if !part.eq_ignore_ascii_case("CN=Computers") {
            return Err(SCOPE);
        }
        parent = next;
    }
    chain.push(dn);
    chain.reverse();
    Ok(chain)
}

fn add_scope(
    row: &Row,
    domain_dn: &str,
    normal: &mut Vec<String>,
    forced: &mut Vec<String>,
) -> ResultOf<()> {
    match text(row, "gPOptions")? {
        "1" => normal.clear(),
        "0" | "" => (),
        _ => return Err(INVALID),
    }
    let mut links = text(row, "gPLink")?.trim();
    let mut enforced = Vec::new();
    let mut count = 0;
    while !links.is_empty() {
        count += 1;
        if count > MAX_POLICIES {
            return Err(INVALID);
        }
        let (link, tail) = links
            .strip_prefix('[')
            .and_then(|s| s.split_once(']'))
            .ok_or(INVALID)?;
        links = tail;
        let (uri, bits) = link.rsplit_once(';').ok_or(INVALID)?;
        let flags = number(bits)?;
        if flags > 3 {
            return Err(INVALID);
        }
        if flags & 1 != 0 {
            continue;
        }
        if !uri
            .get(..10)
            .is_some_and(|p| p.eq_ignore_ascii_case("LDAP://CN="))
        {
            return Err(SCOPE);
        }
        let (id, container) = uri[10..].split_once(',').ok_or(SCOPE)?;
        if !guid(id)
            || !container.eq_ignore_ascii_case(&format!("CN=Policies,CN=System,{domain_dn}"))
        {
            return Err(SCOPE);
        }
        if flags & 2 != 0 {
            enforced.push(id.to_ascii_uppercase());
        } else {
            normal.push(id.to_ascii_uppercase());
        }
    }
    // AD stores the highest-priority link last. Enforced ancestors win.
    enforced.append(forced);
    *forced = enforced;
    if forced.len() + normal.len() > MAX_POLICIES {
        return Err(INVALID);
    }
    Ok(())
}

fn plan(
    mut query: impl FnMut(&str, &[&str]) -> ResultOf<Row>,
    dn: &str,
    computer: &str,
    domain: &str,
) -> ResultOf<Plan> {
    let chain = scopes(dn, computer, domain)?;
    let machine = query(
        computer,
        &[
            "objectClass",
            "objectSid",
            "userAccountControl",
            "primaryGroupID",
            "tokenGroups",
        ],
    )?;
    let token = computer_token(&machine)?;
    let (mut normal, mut enforced) = (Vec::new(), Vec::new());
    for scope in chain {
        let row = query(scope, &["gPLink", "gPOptions"])?;
        add_scope(&row, dn, &mut normal, &mut enforced)?;
    }
    let mut result = Plan::new();
    for id in normal.into_iter().chain(enforced) {
        let key = format!("CN={id},CN=Policies,CN=System,{dn}");
        let obj = query(
            &key,
            &[
                "objectClass",
                "flags",
                "gPCFunctionalityVersion",
                "gPCMachineExtensionNames",
                "gPCWQLFilter",
                "gPCFileSysPath",
                "versionNumber",
                "nTSecurityDescriptor",
            ],
        )?;
        if !attr(&obj, "objectClass")?
            .ok_or(INVALID)?
            .iter()
            .any(|c| c.eq_ignore_ascii_case(b"groupPolicyContainer"))
        {
            return Err(INVALID);
        }
        let flags = number(text(&obj, "flags")?)?;
        if flags > 3 {
            return Err(INVALID);
        }
        if number(text(&obj, "gPCFunctionalityVersion")?)? != 2 {
            return Err(INVALID);
        }
        if flags & 2 != 0 {
            continue;
        }
        if !security_extension(text(&obj, "gPCMachineExtensionNames")?)? {
            continue;
        }
        if !permitted(one(&obj, "nTSecurityDescriptor")?, &token)? {
            continue;
        }
        if attr(&obj, "gPCWQLFilter")?.is_some() {
            return Err("Cannot evaluate WMI-filtered computer policy.");
        }
        let location = format!(r"\\{domain}\SYSVOL\{domain}\Policies\{id}");
        if !text(&obj, "gPCFileSysPath")?.eq_ignore_ascii_case(&location) {
            return Err(SCOPE);
        }
        let version = number(text(&obj, "versionNumber")?)?;
        // A linked GPO can occur at multiple scopes. Keep its final position.
        result.retain(|(guid, _)| *guid != id);
        result.push((id, version));
    }
    Ok(result)
}

fn merge(templates: &[String]) -> ResultOf<String> {
    let (mut allow, mut deny) = (None, None);
    for rights in templates {
        for field in rights.split('|').skip(1) {
            if field.starts_with("allow=") {
                allow = Some(field);
            } else if field.starts_with("deny=") {
                deny = Some(field);
            } else {
                return Err(INVALID);
            }
        }
    }
    let mut suffix = String::new();
    for right in [allow, deny].into_iter().flatten() {
        suffix.push('|');
        suffix.push_str(right);
    }
    if suffix.len() >= 4096 {
        return Err("Effective policy exceeds the profile limit.");
    }
    Ok(suffix)
}

pub fn select(
    conn: &mut crate::domain::Connection,
    domain_dn: &str,
    computer_dn: &str,
    host: &str,
    domain: &str,
    user: &str,
    password: &str,
) -> Result<String, &'static str> {
    let mut read_plan = || {
        plan(
            |dn, attrs| conn.base(dn, attrs),
            domain_dn,
            computer_dn,
            domain,
        )
    };
    let policies = read_plan()?;
    let templates = if policies.is_empty() {
        Vec::new()
    } else {
        crate::sysvol::fetch_set(host, domain, &policies, user, password)?
    };
    if templates.len() != policies.len() || read_plan()? != policies {
        return Err("Computer policies changed during download. Try again.");
    }
    merge(&templates)
}
