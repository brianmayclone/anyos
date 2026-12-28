//! `config`: reads and writes the settings of a repository.

use alloc::format;
use libgit::Repository;

pub(crate) fn cmd_config(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    if args.pos_count < 2 || args.has(b'l') {
        // --list
        if let Ok(config) = libgit::config::read_config(&repo) {
            for entry in &config.entries {
                let section = if let Some(ref sub) = entry.subsection {
                    format!("{}.{}", entry.section, sub)
                } else {
                    entry.section.clone()
                };
                anyos_std::println!("{}.{}={}", section, entry.key, entry.value);
            }
        }
    } else if args.pos_count == 2 {
        let key = args.positional[1];
        if let Some(dot) = key.rfind('.') {
            if let Ok(config) = libgit::config::read_config(&repo) {
                if let Some(val) = config.get(&key[..dot], &key[dot + 1..]) {
                    anyos_std::println!("{}", val);
                }
            }
        }
    } else if args.pos_count >= 3 {
        let key = args.positional[1];
        let value = args.positional[2];
        if let Some(dot) = key.rfind('.') {
            let config_path = repo.gitdir.join("config");
            let mut content = std::fs::read_to_string(&config_path).unwrap_or_default();
            content.push_str(&format!(
                "[{}]\n\t{} = {}\n",
                &key[..dot],
                &key[dot + 1..],
                value
            ));
            let _ = std::fs::write(&config_path, content.as_bytes());
        }
    }
}
