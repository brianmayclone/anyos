//! The sources of the App Store that change without a system update.
use anyos_std::{fs, println, process};

pub struct Source {
    program: &'static str,
    /// Without this file there is nothing that could use the source.
    needs: &'static str,
    /// Loads the list and brings installed apps to its versions.
    update: &'static str,
    /// Loads only the list.
    list: &'static str,
}

pub const SOURCES: [Source; 1] = [Source {
    program: "/System/bin/axe",
    needs: "/System/axe/system/lib64/libart.so",
    update: "axe update",
    list: "axe refresh",
}];

impl Source {
    pub fn available(&self) -> bool {
        [self.program, self.needs].iter().all(|path| fs::stat(path, &mut [0; 7]) == 0)
    }
    pub fn run(&self) -> bool {
        // The switch is in Settings, System updates.
        let apps = libconf_schema::profile("storekeeper").read_bool("store/update_apps").unwrap_or(true);
        let command = if apps { self.update } else { self.list };
        let pid = process::spawn(self.program, command);
        if matches!(pid, 0 | u32::MAX) {
            return false;
        }
        process::set_priority(pid, crate::LOW_PRIORITY);
        let ok = process::waitpid(pid) == 0;
        println!("STOREKEEPER {} {}", command, if ok { "done" } else { "failed" });
        ok
    }
}
