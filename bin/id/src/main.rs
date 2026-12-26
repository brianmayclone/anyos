#![no_std]
#![no_main]

use anyos_std::{print, println, process, users};

anyos_std::entry!(main);

const HELP: &str = "id - Print the numbers and names of the current user\n\n\
Usage: id [-u|-g] [-n]\n\n  -u  Only the user\n  -g  Only the group\n  -n  The name instead of the number";

/// The name behind a number in a list with the lines "number:name".
fn name_in(list: &str, id: u16) -> Option<&str> {
    list.lines().find_map(|line| {
        let mut parts = line.split(':');
        (parts.next()?.trim().parse() == Ok(id)).then(|| parts.next())?
    })
}

fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    let args = process::args(&mut buf);
    if args.split_whitespace().any(|a| a == "--help") {
        println!("{}", HELP);
        return;
    }
    let (mut user, mut group, mut named) = (false, false, false);
    for arg in args.split_whitespace() {
        let flags = arg.strip_prefix('-').unwrap_or("?");
        for flag in flags.chars() {
            match flag {
                'u' => user = true,
                'g' => group = true,
                'n' => named = true,
                _ => {
                    println!("id: unknown option {}", arg);
                    process::exit(1);
                }
            }
        }
    }
    if user && group || named && !user && !group {
        println!("id: use either -u or -g");
        process::exit(1);
    }

    let (uid, gid) = (process::getuid(), process::getgid());
    let mut name = [0u8; 32];
    let len = process::getusername(uid, &mut name) as usize;
    let user_name = name.get(..len).and_then(|b| core::str::from_utf8(b).ok()).filter(|n| !n.is_empty());
    let mut list = [0u8; 4096];
    let len = users::listgroups(&mut list) as usize;
    let list = list.get(..len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("");
    let group_name = name_in(list, gid);

    if user || group {
        let (id, name) = if user { (uid, user_name) } else { (gid, group_name) };
        match name {
            Some(name) if named => println!("{}", name),
            _ => println!("{}", id),
        }
        return;
    }
    print!("uid={}", uid);
    if let Some(name) = user_name {
        print!("({})", name);
    }
    print!(" gid={}", gid);
    if let Some(name) = group_name {
        print!("({})", name);
    }
    println!();
}
