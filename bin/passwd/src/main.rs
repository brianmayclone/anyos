#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"po");

    if raw.contains("--help") {
        anyos_std::println!("passwd - Change user password\n\nUsage: passwd [USERNAME]\n\nOptions:\n  -p PASS        New password\n  -o PASS        Old password");
        return;
    }

    let caller_uid = anyos_std::process::getuid();
    let is_root = caller_uid == 0;

    // Determine target username
    let username = if args.pos_count > 0 {
        args.positional[0]
    } else {
        // Default: change own password — get current username
        let mut name_buf = [0u8; 32];
        let nlen = anyos_std::process::getusername(caller_uid, &mut name_buf);
        if nlen == u32::MAX || nlen == 0 {
            anyos_std::println!("passwd: cannot determine current user");
            return;
        }
        // Copy to a static buffer since we need it beyond this scope
        unsafe {
            static mut OWN_NAME: [u8; 32] = [0u8; 32];
            let len = nlen as usize;
            OWN_NAME[..len].copy_from_slice(&name_buf[..len]);
            core::str::from_utf8_unchecked(&OWN_NAME[..len])
        }
    };

    // Check if -p flag was provided (CLI mode)
    if let Some(new_password) = args.opt(b'p') {
        // CLI mode: passwd <user> -p <new> [-o <old>]
        if new_password.is_empty() {
            anyos_std::println!("passwd: password cannot be empty");
            return;
        }
        let old_password = args.opt(b'o').unwrap_or("");
        let ret = anyos_std::users::chpasswd(username, old_password, new_password);
        if ret == 0 {
            anyos_std::println!("passwd: password updated for '{}'", username);
            forget_hint(caller_uid, username);
        } else if ret == anyos_std::users::NOT_SAVED {
            anyos_std::println!("passwd: the new password could not be saved, the old one still works");
        } else if !is_root {
            anyos_std::println!("passwd: authentication failed or permission denied");
        } else {
            anyos_std::println!("passwd: failed to update password for '{}'", username);
        }
        return;
    }

    // Interactive mode: prompt for passwords via stdin
    anyos_std::println!("Changing password for '{}'", username);

    // Everyone but the administrator has to know the old password.
    let read = anyos_std::users::read_password;
    let old_pw = if is_root { Some(Default::default()) } else { read("Current password: ") };
    let Some(old_pw) = old_pw else { return };
    let Some(new_pw) = read("New password: ") else { return };
    if new_pw.is_empty() {
        anyos_std::println!("passwd: password cannot be empty");
        return;
    }
    // The kernel would cut it off without a word.
    if new_pw.len() > 64 {
        anyos_std::println!("passwd: password is too long, 64 bytes at most");
        return;
    }
    let Some(confirm) = read("Confirm new password: ") else { return };
    if new_pw != confirm {
        anyos_std::println!("passwd: passwords do not match");
        return;
    }

    let ret = anyos_std::users::chpasswd(username, &old_pw, &new_pw);
    if ret == 0 {
        anyos_std::println!("passwd: password updated for '{}'", username);
        forget_hint(caller_uid, username);
    } else if ret == anyos_std::users::NOT_SAVED {
        anyos_std::println!("passwd: the new password could not be saved, the old one still works");
    } else if !is_root {
        anyos_std::println!("passwd: authentication failed or permission denied");
    } else {
        anyos_std::println!("passwd: failed to update password for '{}'", username);
    }
}

/// The hint of the account on the sign-in screen belonged to the old password.
/// Only root changes the password of another account.
fn forget_hint(caller: u16, username: &str) {
    let mut own = [0u8; 32];
    let len = anyos_std::process::getusername(caller, &mut own) as usize;
    if own.get(..len) == Some(username.as_bytes()) {
        let _ = libconf_schema::profile("passwd").write_string("password_hint", "");
        return;
    }
    let mut list = anyos_std::vec![0u8; 16384];
    let len = (anyos_std::users::listusers(&mut list) as usize).min(list.len());
    let uid = core::str::from_utf8(&list[..len]).ok().and_then(|text| {
        text.lines().find_map(|line| {
            let mut fields = line.split(':');
            let uid = fields.next()?.parse::<u16>().ok()?;
            (fields.next() == Some(username)).then_some(uid)
        })
    });
    if let (Some(uid), Ok(mut client)) = (uid, libconf::ConfClient::connect("passwd")) {
        let _ = client.set_for_user(uid, "profiles/password_hint", libconf::ConfValue::String("".into()));
    }
}
