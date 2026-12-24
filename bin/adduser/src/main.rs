#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"pcd");

    if raw.contains("--help") {
        anyos_std::println!("adduser - Create a user account\n\nUsage: adduser USERNAME\n\nOptions:\n  -p PASS        Set password\n  -c NAME        Set full name\n  -d DIR         Set home directory");
        return;
    }

    if args.pos_count == 0 {
        anyos_std::println!("Usage: adduser <username> [-p password] [-c fullname] [-d homedir]");
        return;
    }

    let username = args.positional[0];
    let password = args.opt(b'p').unwrap_or("");
    let fullname = args.opt(b'c').unwrap_or(username);

    // Build default homedir if not specified
    let mut homedir_buf = [0u8; 128];
    let homedir = match args.opt(b'd') {
        Some(d) => d,
        None => {
            let prefix = b"/Users/";
            let uname = username.as_bytes();
            let total = prefix.len() + uname.len();
            if total < homedir_buf.len() {
                homedir_buf[..prefix.len()].copy_from_slice(prefix);
                homedir_buf[prefix.len()..total].copy_from_slice(uname);
                core::str::from_utf8(&homedir_buf[..total]).unwrap_or("/Users/unknown")
            } else {
                "/Users/unknown"
            }
        }
    };

    let ret = anyos_std::users::adduser(username, password, fullname, homedir);
    if ret != u32::MAX {
        anyos_std::println!("User '{}' created (uid={}).", username, ret);
    } else {
        // Check possible failure reasons
        let caps = anyos_std::process::get_capabilities();
        if caps & 1 == 0 {
            anyos_std::println!("adduser: permission denied (root required)");
        } else {
            anyos_std::println!(
                "adduser: failed to create user '{}' (user may already exist)",
                username
            );
        }
    }
}
