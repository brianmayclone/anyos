//! Commands for scripts: `rev-parse`, `hash-object` and `cat-file`.

use alloc::string::String;
use libgit::{Object, Repository};

use crate::repo_util;

pub(crate) fn cmd_rev_parse(args: &anyos_std::args::ParsedArgs) {
    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    for i in 1..args.pos_count {
        let rev = args.positional[i];
        match repo_util::resolve_rev(&repo, rev) {
            Some(oid) => anyos_std::println!("{}", oid.to_hex()),
            None => anyos_std::println!("fatal: bad revision '{}'", rev),
        }
    }
}

pub(crate) fn cmd_hash_object(args: &anyos_std::args::ParsedArgs) {
    for i in 1..args.pos_count {
        let path = args.positional[i];
        if let Ok(data) = std::fs::read(std::path::Path::new(path)) {
            let obj = Object::blob(data);
            anyos_std::println!("{}", obj.id().to_hex());
        } else {
            anyos_std::println!("fatal: Unable to read file '{}'", path);
        }
    }
}

pub(crate) fn cmd_cat_file(tokens: &[String]) {
    if tokens.len() < 3 {
        anyos_std::println!("usage: git cat-file (-t | -s | -p) <object>");
        return;
    }

    let repo = match Repository::open(".") {
        Ok(r) => r,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    let flag = tokens[1].as_str();
    let rev = tokens[2].as_str();

    let oid = match repo_util::resolve_rev(&repo, rev) {
        Some(o) => o,
        None => {
            anyos_std::println!("fatal: bad object {}", rev);
            return;
        }
    };

    let obj = match repo.read_object(&oid) {
        Ok(o) => o,
        Err(e) => {
            anyos_std::println!("fatal: {}", e);
            return;
        }
    };

    match flag {
        "-t" => anyos_std::println!("{}", obj.obj_type.as_str()),
        "-s" => anyos_std::println!("{}", obj.data.len()),
        "-p" => {
            if let Ok(text) = core::str::from_utf8(&obj.data) {
                anyos_std::print!("{}", text);
            } else {
                anyos_std::println!("(binary data, {} bytes)", obj.data.len());
            }
        }
        _ => anyos_std::println!("error: unknown flag '{}'", flag),
    }
}
