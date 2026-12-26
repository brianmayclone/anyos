//! Services such as PostgreSQL, Tor or colord run as a user of their own, which
//! the postinst of their package creates together with its groups and folders.
//! LXE runs no maintainer scripts, so read these calls and do the same. Only
//! words that need no shell count; the conditions around a call do not, as an
//! account that exists stays as it is.
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Group {
    /// A group with the name of the user.
    Own,
    Named(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Group { name: String, id: Option<u16> },
    User { name: String, id: Option<u16>, group: Group, comment: String, home: String, shell: String },
    Member { user: String, group: String },
    Folder { path: String },
    Owner { path: String, user: Option<String>, group: Option<String> },
    Mode { path: String, mode: u16 },
    /// A file in /usr/lib/sysusers.d.
    File(String),
}

const NOWHERE: &str = "/nonexistent";
const NO_LOGIN: &str = "/usr/sbin/nologin";

/// A word of a script. None where only a shell knows the value.
type Word = Option<String>;

/// The value of `$NAME` or `${NAME}` at the start of `text` and the rest of it.
fn variable<'a>(text: &'a str, known: &[(String, Word)]) -> (Word, &'a str) {
    let (name, rest) = if let Some(inner) = text.strip_prefix('{') {
        let mut depth = 1;
        let end = inner.char_indices().find(|(_, c)| {
            depth += match c { '{' => 1, '}' => -1, _ => 0 };
            depth == 0
        }).map(|(i, _)| i);
        match end {
            Some(end) => (&inner[..end], &inner[end + 1..]),
            None => return (None, ""),
        }
    } else if let Some(inner) = text.strip_prefix('(') {
        let mut depth = 1;
        let end = inner.char_indices().find(|(_, c)| {
            depth += match c { '(' => 1, ')' => -1, _ => 0 };
            depth == 0
        }).map(|(i, _)| i);
        return (None, end.map_or("", |end| &inner[end + 1..]));
    } else {
        let end = text.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(text.len());
        (&text[..end], &text[end..])
    };
    (known.iter().rev().find(|(n, _)| n == name).and_then(|(_, value)| value.clone()), rest)
}

/// Split a line into its commands and these into words. None if a quotation
/// goes on in the next line.
fn commands(line: &str, known: &[(String, Word)]) -> Option<Vec<Vec<Word>>> {
    let mut all = Vec::new();
    let (mut words, mut word): (Vec<Word>, Option<Word>) = (Vec::new(), None);
    let mut quote = None;
    let mut rest = line;
    fn add(word: &mut Option<Word>, text: Option<&str>) {
        let old = word.take().unwrap_or(Some(String::new()));
        *word = Some(old.zip(text).map(|(old, text)| old + text));
    }
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        rest = after;
        match (c, quote) {
            ('\'', Some('\'')) | ('"', Some('"')) => quote = None,
            ('\'' | '"', None) => {
                add(&mut word, Some(""));
                quote = Some(c);
            }
            ('$', None | Some('"')) => {
                let (value, after) = variable(after, known);
                rest = after;
                add(&mut word, value.as_deref());
            }
            ('`', None | Some('"')) => {
                rest = after.split_once('`').map_or("", |(_, after)| after);
                add(&mut word, None);
            }
            ('\\', None | Some('"')) => {
                let next = after.chars().next().map_or(0, char::len_utf8);
                add(&mut word, Some(&after[..next]));
                rest = &after[next..];
            }
            ('#', None) if word.is_none() => break,
            (' ' | '\t', None) => words.extend(word.take()),
            (';' | '&' | '|' | '<' | '>' | '(' | ')', None) => {
                // The number in front of a redirection belongs to it.
                match word.take() {
                    Some(Some(number)) if matches!(c, '<' | '>') && number.bytes().all(|b| b.is_ascii_digit()) => {}
                    other => words.extend(other),
                }
                if matches!(c, '<' | '>') {
                    // Its file is no word of the command.
                    let target = after.trim_start_matches(['<', '>', '&', '-']).trim_start();
                    let end = target.find([' ', '\t', ';', '&', '|', ')']).unwrap_or(target.len());
                    rest = &target[end..];
                } else {
                    all.push(core::mem::take(&mut words));
                }
            }
            _ => add(&mut word, Some(&line[line.len() - after.len() - c.len_utf8()..line.len() - after.len()])),
        }
    }
    if quote.is_some() {
        return None;
    }
    words.extend(word);
    all.push(words);
    for words in &mut all {
        let keywords = words.iter().take_while(|w| {
            matches!(w.as_deref(), Some("if" | "then" | "else" | "elif" | "do" | "while" | "until" | "!" | "{"))
        }).count();
        words.drain(..keywords);
    }
    all.retain(|words| !words.is_empty());
    Some(all)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && !name.starts_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

/// An absolute path as the root file system of LXE has it.
fn valid_path(path: &str) -> Option<String> {
    let safe = path.len() > 1 && path.starts_with('/') && !path.contains(['*', '?', '[', ':', '\n'])
        && !path.split('/').any(|part| matches!(part, "." | ".."));
    let path = path.trim_end_matches('/');
    safe.then(|| match path.strip_prefix("/var/run/") {
        Some(rest) => format!("/run/{rest}"),
        None => path.strip_prefix("/var/lock/").map_or_else(|| path.into(), |rest| format!("/run/lock/{rest}")),
    })
}

fn number(text: &str) -> Option<u16> {
    text.parse().ok().filter(|id| *id != 0)
}

fn octal(text: &str) -> Option<u16> {
    u16::from_str_radix(text, 8).ok().filter(|mode| *mode <= 0o7777)
}

/// Options and names of a call. An option that is not in `with_value` stands
/// alone. None if a value that is needed is unknown.
struct Call {
    options: Vec<(String, Word)>,
    names: Vec<String>,
}

impl Call {
    fn parse(words: &[Word], with_value: &[&str]) -> Self {
        let mut call = Self { options: Vec::new(), names: Vec::new() };
        let mut words = words.iter();
        while let Some(word) = words.next() {
            // Such as $quiet
            let Some(word) = word else { continue };
            if let Some((name, value)) = word.split_once('=').filter(|_| word.starts_with("--")) {
                call.options.push((name.into(), Some(value.into())));
            } else if word.starts_with("--") {
                let value = if with_value.contains(&word.as_str()) { words.next().cloned().flatten() } else { None };
                call.options.push((word.clone(), value));
            } else if word.len() > 1 && word.starts_with('-') {
                // -rg name, -m2750
                for (i, c) in word.char_indices().skip(1) {
                    let name = format!("-{c}");
                    if with_value.contains(&name.as_str()) {
                        let joined = &word[i + c.len_utf8()..];
                        let value = if joined.is_empty() { words.next().cloned().flatten() } else { Some(joined.into()) };
                        call.options.push((name, value));
                        break;
                    }
                    call.options.push((name, None));
                }
            } else {
                call.names.push(word.clone());
            }
        }
        call
    }

    fn has(&self, names: &[&str]) -> bool {
        self.options.iter().any(|(name, _)| names.contains(&name.as_str()))
    }

    fn value(&self, names: &[&str]) -> Option<&str> {
        self.options.iter().find(|(name, _)| names.contains(&name.as_str()))?.1.as_deref()
    }

    /// The option is there, but only a shell knows its value.
    fn unclear(&self, names: &[&str]) -> bool {
        self.has(names) && self.value(names).is_none()
    }
}

fn comment(text: Option<&str>) -> String {
    text.unwrap_or("").chars().filter(|c| !matches!(c, ':' | '\n')).collect()
}

fn home(text: Option<&str>) -> String {
    text.and_then(valid_path).unwrap_or_else(|| NOWHERE.into())
}

fn shell(text: Option<&str>) -> String {
    text.and_then(valid_path).unwrap_or_else(|| NO_LOGIN.into())
}

fn adduser(words: &[Word], steps: &mut Vec<Step>) {
    let call = Call::parse(words, &["--home", "--shell", "--ingroup", "--uid", "--gid", "--gecos", "--comment",
        "--conf", "--firstuid", "--lastuid", "--firstgid", "--lastgid", "--add_extra_groups"]);
    let system = call.has(&["--system"]);
    match &call.names[..] {
        [name] if system && valid_name(name) && !call.unclear(&["--ingroup"]) => {
            // Without a group of its own, adduser takes nogroup.
            let group = match call.value(&["--ingroup"]) {
                Some(group) => Group::Named(group.into()),
                None if call.has(&["--group"]) => Group::Own,
                None => Group::Named("nogroup".into()),
            };
            let home = home(call.value(&["--home"]));
            steps.push(Step::User {
                name: name.clone(),
                id: call.value(&["--uid"]).and_then(number),
                group: group.clone(),
                comment: comment(call.value(&["--gecos", "--comment"])),
                home: home.clone(),
                shell: shell(call.value(&["--shell"])),
            });
            if home != NOWHERE && !call.has(&["--no-create-home"]) {
                let group = match group { Group::Own => name.clone(), Group::Named(group) => group };
                steps.push(Step::Folder { path: home.clone() });
                steps.push(Step::Owner { path: home, user: Some(name.clone()), group: Some(group) });
            }
        }
        [user, group] if !system && valid_name(user) && valid_name(group) => {
            steps.push(Step::Member { user: user.clone(), group: group.clone() });
        }
        // adduser --group --system NAME makes a group only without a user.
        _ => {}
    }
}

fn members(user: &str, groups: &str, steps: &mut Vec<Step>) {
    steps.extend(groups.split(',').filter(|group| valid_name(group))
        .map(|group| Step::Member { user: user.into(), group: group.into() }));
}

fn owner(path: &str, owner: &str, steps: &mut Vec<Step>) {
    let (user, group) = match owner.split_once(':') {
        Some((user, group)) => (user, if group.is_empty() { user } else { group }),
        None => (owner, ""),
    };
    let name = |name: &str| (!name.is_empty()).then(|| String::from(name));
    if let Some(path) = valid_path(path) {
        steps.push(Step::Owner { path, user: name(user), group: name(group) });
    }
}

fn read(words: &[Word], steps: &mut Vec<Step>) {
    let Some(Some(command)) = words.first() else { return };
    let words = &words[1..];
    match command.rsplit('/').next().unwrap_or("") {
        "adduser" => adduser(words, steps),
        "addgroup" | "groupadd" => {
            let call = Call::parse(words, &["--gid", "-g", "--conf", "-K", "--key"]);
            if let ([name], true) = (&call.names[..], call.has(&["--system", "-r"])) {
                if valid_name(name) {
                    steps.push(Step::Group { name: name.clone(), id: call.value(&["--gid", "-g"]).and_then(number) });
                }
            }
        }
        "useradd" => {
            let call = Call::parse(words, &["--gid", "-g", "--groups", "-G", "--home", "--home-dir", "-d", "--shell",
                "-s", "--comment", "-c", "--uid", "-u", "--base-dir", "-b", "--key", "-K"]);
            let (own, home_of) = (["--gid", "-g"], ["--home", "--home-dir", "-d"]);
            let [name] = &call.names[..] else { return };
            if !call.has(&["--system", "-r"]) || !valid_name(name) || call.unclear(&own) {
                return;
            }
            let group = match call.value(&own) {
                Some(group) => Group::Named(group.into()),
                None if call.has(&["-N", "--no-user-group"]) => Group::Named("nogroup".into()),
                None => Group::Own,
            };
            let home = home(call.value(&home_of));
            steps.push(Step::User {
                name: name.clone(),
                id: call.value(&["--uid", "-u"]).and_then(number),
                group: group.clone(),
                comment: comment(call.value(&["--comment", "-c"])),
                home: home.clone(),
                shell: shell(call.value(&["--shell", "-s"])),
            });
            if home != NOWHERE && call.has(&["-m", "--create-home"]) {
                let group = match group { Group::Own => name.clone(), Group::Named(group) => group };
                steps.push(Step::Folder { path: home.clone() });
                steps.push(Step::Owner { path: home, user: Some(name.clone()), group: Some(group) });
            }
            members(name, call.value(&["--groups", "-G"]).unwrap_or(""), steps);
        }
        "usermod" => {
            let call = Call::parse(words, &["--groups", "-G", "-c", "-d", "-g", "-s", "-u", "-l", "-e", "-f", "-p"]);
            if let ([name], true) = (&call.names[..], call.has(&["-a", "--append"])) {
                members(name, call.value(&["--groups", "-G"]).unwrap_or(""), steps);
            }
        }
        "gpasswd" => {
            let call = Call::parse(words, &["-a", "--add"]);
            if let ([group], Some(user)) = (&call.names[..], call.value(&["-a", "--add"])) {
                members(user, group, steps);
            }
        }
        // An unknown word may be the owner or the mode, so skip such calls.
        "mkdir" if words.iter().all(Option::is_some) => {
            let call = Call::parse(words, &["-m", "--mode"]);
            for path in call.names.iter().filter_map(|path| valid_path(path)) {
                steps.push(Step::Folder { path: path.clone() });
                if let Some(mode) = call.value(&["-m", "--mode"]).and_then(octal) {
                    steps.push(Step::Mode { path, mode });
                }
            }
        }
        "install" if words.iter().all(Option::is_some) => {
            let call = Call::parse(words, &["-m", "--mode", "-o", "--owner", "-g", "--group"]);
            if !call.has(&["-d", "--directory"]) {
                return;
            }
            for path in call.names.iter().filter_map(|path| valid_path(path)) {
                steps.push(Step::Folder { path: path.clone() });
                let (user, group) = (call.value(&["-o", "--owner"]), call.value(&["-g", "--group"]));
                if user.is_some() || group.is_some() {
                    steps.push(Step::Owner { path: path.clone(), user: user.map(String::from), group: group.map(String::from) });
                }
                if let Some(mode) = call.value(&["-m", "--mode"]).and_then(octal) {
                    steps.push(Step::Mode { path, mode });
                }
            }
        }
        // With -R only the folder itself: a new package has nothing in it.
        "chown" if words.iter().all(Option::is_some) => {
            let call = Call::parse(words, &[]);
            if let [who, paths @ ..] = &call.names[..] {
                paths.iter().for_each(|path| owner(path, who, steps));
            }
        }
        "chmod" if words.iter().all(Option::is_some) && !matches!(words.first(), Some(Some(w)) if w.starts_with('-')) => {
            let names: Vec<&str> = words.iter().flatten().map(String::as_str).collect();
            if let [mode, paths @ ..] = &names[..] {
                if let Some(mode) = octal(mode) {
                    steps.extend(paths.iter().filter_map(|path| valid_path(path)).map(|path| Step::Mode { path, mode }));
                }
            }
        }
        "dpkg-statoverride" if words.iter().all(Option::is_some) => {
            let call = Call::parse(words, &[]);
            if let ([user, group, mode, path], true) = (&call.names[..], call.has(&["--add"])) {
                owner(path, &format!("{user}:{group}"), steps);
                if let (Some(path), Some(mode)) = (valid_path(path), octal(mode)) {
                    steps.push(Step::Mode { path, mode });
                }
            }
        }
        "systemd-sysusers" => steps.extend(words.iter().flatten()
            .filter(|word| word.ends_with(".conf") && !word.contains('/'))
            .map(|word| Step::File(word.clone()))),
        _ => {}
    }
}

/// What a postinst does for the users of its package, in its order.
pub(crate) fn steps(script: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut known: Vec<(String, Word)> = Vec::new();
    let mut document: Option<String> = None;
    let mut open = String::new();
    let script = script.replace("\\\n", " ");
    for line in script.lines() {
        if let Some(end) = &document {
            if line.trim_start_matches('\t') == end {
                document = None;
            }
            continue;
        }
        open.push_str(line.trim());
        let Some(commands) = commands(&open, &known) else {
            open.push('\n');
            continue;
        };
        let line = core::mem::take(&mut open);
        if let Some((_, end)) = line.split_once("<<").filter(|_| !line.starts_with('#')) {
            let end = end.trim_start_matches('-').trim_start();
            let end = end.split([' ', '\t', ';', '&', '|', '>', ')']).next().unwrap_or("");
            document = Some(end.replace(['\'', '"', '\\'], "")).filter(|end| !end.is_empty());
        }
        for words in commands {
            // NAME=value with nothing after it
            if let [word] = &words[..] {
                let name = line.split('=').next().unwrap_or("");
                if line.contains('=') && valid_name(name) && line.trim_end().find([' ', '\t']).is_none_or(|i| line[..i].contains('=')) && !name.contains(['-', '.']) {
                    let value = word.as_ref().and_then(|word| word.split_once('=')).map(|(_, value)| value.into());
                    known.push((name.into(), value));
                    continue;
                }
            }
            read(&words, &mut steps);
        }
    }
    steps
}

/// The lines of a file in /usr/lib/sysusers.d.
pub(crate) fn sysusers(text: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
        // These files know no shell, so take $ and the rest literally.
        let Some(words) = commands(line, &[]).and_then(|all| all.into_iter().next()) else { continue };
        let field = |i: usize| words.get(i).cloned().flatten().filter(|word| word != "-");
        let (Some(kind), Some(name)) = (field(0), field(1).filter(|name| valid_name(name))) else { continue };
        let id = field(2);
        match kind.trim_end_matches('!') {
            "g" => steps.push(Step::Group { name, id: id.as_deref().and_then(number) }),
            "u" => {
                let (id, group) = match id.as_deref().and_then(|id| id.split_once(':')) {
                    Some((id, group)) => (number(id), Group::Named(group.into())),
                    None => (id.as_deref().and_then(number), Group::Own),
                };
                steps.push(Step::User {
                    name, id, group,
                    comment: comment(field(3).as_deref()),
                    home: field(4).as_deref().and_then(valid_path).unwrap_or_else(|| "/".into()),
                    shell: shell(field(5).as_deref()),
                });
            }
            "m" => steps.extend(id.filter(|group| valid_name(group)).map(|group| Step::Member { user: name, group })),
            _ => {}
        }
    }
    steps
}

/// The texts of /etc/passwd, group, shadow and gshadow.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Accounts {
    pub passwd: String,
    pub group: String,
    pub shadow: String,
    pub gshadow: String,
}

fn field<'a>(database: &'a str, name: &str, index: usize) -> Option<&'a str> {
    database.lines().find(|line| line.split(':').next() == Some(name))?.split(':').nth(index)
}

fn push(database: &mut String, line: &str) {
    if !database.is_empty() && !database.ends_with('\n') {
        database.push('\n');
    }
    database.push_str(line);
    database.push('\n');
}

impl Accounts {
    pub fn user(&self, name: &str) -> Option<u16> {
        name.parse().ok().or_else(|| field(&self.passwd, name, 2)?.parse().ok())
    }

    pub fn group(&self, name: &str) -> Option<u16> {
        name.parse().ok().or_else(|| field(&self.group, name, 2)?.parse().ok())
    }

    /// A number that neither a user nor a group has. Debian gives services
    /// those from 100 to 999.
    fn free(&self, wanted: Option<u16>) -> Option<u16> {
        let used = |id: u16| [&self.passwd, &self.group].iter()
            .any(|text| text.lines().any(|line| line.split(':').nth(2).and_then(|n| n.parse().ok()) == Some(id)));
        wanted.into_iter().chain(100..1000).find(|id| !used(*id))
    }

    fn add_group(&mut self, name: &str, id: Option<u16>) -> Option<u16> {
        if let Some(id) = self.group(name) {
            return Some(id);
        }
        let id = self.free(id)?;
        push(&mut self.group, &format!("{name}:x:{id}:"));
        if field(&self.gshadow, name, 0).is_none() {
            push(&mut self.gshadow, &format!("{name}:!::"));
        }
        Some(id)
    }

    /// Whether the step needed or made no change that cannot be done.
    pub fn apply(&mut self, step: &Step) -> bool {
        match step {
            Step::Group { name, id } => self.add_group(name, *id).is_some(),
            Step::User { name, id, group, comment, home, shell } => {
                if self.user(name).is_some() {
                    return true;
                }
                let Some(id) = self.free(*id) else { return false };
                let gid = match group {
                    Group::Own => self.add_group(name, Some(id)),
                    Group::Named(group) => self.group(group),
                };
                let Some(gid) = gid else { return false };
                push(&mut self.passwd, &format!("{name}:x:{id}:{gid}:{comment}:{home}:{shell}"));
                if field(&self.shadow, name, 0).is_none() {
                    push(&mut self.shadow, &format!("{name}:!:19700::::::"));
                }
                true
            }
            Step::Member { user, group } => {
                // Often a group of a package that is not there.
                if self.user(user).is_some() && self.group(group).is_some() {
                    add_member(&mut self.group, group, user);
                    add_member(&mut self.gshadow, group, user);
                }
                true
            }
            _ => true,
        }
    }
}

/// The members are the last field of both files.
fn add_member(database: &mut String, group: &str, user: &str) {
    let mut out = String::with_capacity(database.len() + user.len() + 1);
    for line in database.lines() {
        out.push_str(line);
        if line.split(':').next() == Some(group) && line.split(':').count() == 4 {
            let members = line.rsplit(':').next().unwrap_or("");
            if !members.split(',').any(|member| member == user) {
                if !members.is_empty() {
                    out.push(',');
                }
                out.push_str(user);
            }
        }
        out.push('\n');
    }
    *database = out;
}

#[cfg(not(feature = "host"))]
mod apply {
    use super::*;
    use crate::{posix, rootfs::*};
    use anyos_std::{fs, println};

    /// The path below the root file system, if no link leads out of it. With
    /// the attributes of what is there.
    fn inside(rootfs: &str, path: &str) -> Option<(String, Option<[u32; 7]>)> {
        let mut whole = String::from(rootfs);
        let mut last = None;
        for part in path.split('/').filter(|part| !part.is_empty()) {
            whole.push('/');
            whole.push_str(part);
            let mut st = [0u32; 7];
            last = (fs::lstat(&whole, &mut st) == 0).then_some(st);
            if last.is_some_and(|st| st[2] & 1 != 0) {
                return None;
            }
        }
        Some((whole, last))
    }

    fn change(rootfs: &str, accounts: &Accounts, step: &Step) -> bool {
        match step {
            Step::Folder { path } => match inside(rootfs, path) {
                Some((path, None)) => {
                    ensure_dir_recursive(&path);
                    fs::chmod(&path, posix::encode(0o755, true)) == 0
                }
                _ => true,
            },
            Step::Owner { path, user, group } => {
                let Some((path, Some(st))) = inside(rootfs, path) else { return true };
                let id = |name: &Option<String>, find: &dyn Fn(&str) -> Option<u16>, old: u32| {
                    name.as_deref().map_or(Some(old as u16), find)
                };
                match (id(user, &|n| accounts.user(n), st[3]), id(group, &|n| accounts.group(n), st[4])) {
                    (Some(user), Some(group)) => fs::chown(&path, user, group) == 0,
                    _ => false,
                }
            }
            Step::Mode { path, mode } => {
                let Some((path, Some(st))) = inside(rootfs, path) else { return true };
                fs::chmod(&path, posix::encode(*mode, st[0] == FS_TYPE_DIRECTORY)) == 0
            }
            _ => true,
        }
    }

    /// The setup of a package without users of its own is not done here.
    pub(crate) fn configure(rootfs: &str, script: &str) -> bool {
        let mut all = Vec::new();
        for step in steps(script) {
            match step {
                Step::File(name) => {
                    let path = linux_path_in_rootfs(rootfs, &format!("/usr/lib/sysusers.d/{name}"));
                    all.extend(sysusers(&read_text_file(&path).unwrap_or_default()));
                }
                step => all.push(step),
            }
        }
        let accounts = all.iter().any(|step| matches!(step, Step::User { .. } | Step::Group { .. } | Step::Member { .. }));
        let owners = all.iter().any(|step| matches!(step, Step::Owner { .. }));
        if !accounts && !owners {
            return true;
        }
        const FILES: [(&str, u16); 4] =
            [("/etc/group", 0o644), ("/etc/gshadow", 0o640), ("/etc/passwd", 0o644), ("/etc/shadow", 0o640)];
        let text = |path: &str| read_text_file(&linux_path_in_rootfs(rootfs, path));
        let [Some(group), Some(gshadow), Some(passwd), Some(shadow)] = FILES.map(|(path, _)| text(path)) else {
            println!("lxe pkg: cannot read the accounts of Linux");
            return false;
        };
        let old = Accounts { passwd, group, shadow, gshadow };
        let mut new = old.clone();
        let mut ok = all.iter().fold(true, |ok, step| new.apply(step) && ok);
        for ((path, mode), (old, new)) in FILES.into_iter().zip([(&old.group, &new.group),
            (&old.gshadow, &new.gshadow), (&old.passwd, &new.passwd), (&old.shadow, &new.shadow)]) {
            if old != new {
                let path = linux_path_in_rootfs(rootfs, path);
                ok &= write_bytes_atomic(&path, new.as_bytes()) && fs::chmod(&path, posix::encode(mode, false)) == 0;
            }
        }
        ok = all.iter().fold(ok, |ok, step| change(rootfs, &new, step) && ok);
        if !ok {
            println!("lxe pkg: could not set up every user or folder of the package");
        }
        ok
    }
}
#[cfg(not(feature = "host"))]
pub(crate) use apply::configure;

#[cfg(test)]
#[path = "system_users/tests.rs"]
mod tests;
