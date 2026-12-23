//! Real images from `DMG_SAMPLES=FOLDER`. They are not in the repository.
use libdmg::{Error, Result, Source};
use libmxecore::{apps, inspect, plan, Entry};

struct File(std::fs::File);
impl Source for File {
    fn len(&self) -> u64 {
        self.0.metadata().map_or(0, |m| m.len())
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        std::os::unix::fs::FileExt::read_exact_at(&self.0, buf, at).map_err(|_| Error::Io)
    }
}

#[test]
fn samples() {
    let Some(folder) = std::env::var_os("DMG_SAMPLES") else { return };
    for file in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
        if file.extension().is_none_or(|e| e != "dmg") {
            continue;
        }
        let volume = libdmg::open(Box::new(File(std::fs::File::open(&file).unwrap()))).unwrap();
        for node in apps(&volume) {
            let app = inspect(&volume, node).unwrap();
            let plan = plan(&volume, &app);
            let links = plan.as_ref().map(|p| p.iter().filter(|e| matches!(e, Entry::Link(..))).count());
            println!("{} | {} | {} | {} | intel {} arm {} | {} files, {} bytes, links {:?}, icon {:?}", app.name, app.id,
                app.version, app.executable, app.intel, app.arm, app.files, app.size, links, app.icon.as_ref().map(|i| (i[6], i.len())));
            assert_eq!(plan.unwrap().len(), app.files);
            assert!(app.icon.is_some());
        }
    }
}
