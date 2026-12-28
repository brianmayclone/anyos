//! Maps Mach-O images, resolves their libraries and applies fixups.
use crate::{debug, symbols, sys};
use libmacho::{Bind, DylibKind, Entry, Error, ExportKind, Fixup, Image, Ordinal, Section};
use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::fd::AsRawFd;
use std::sync::{Condvar, Mutex, MutexGuard};

pub enum Start {
    Main(usize),
    Raw(usize),
}

/// Where a library named by an image comes from.
#[derive(Clone, Copy, PartialEq)]
enum Provider {
    /// Implemented in this program.
    Host,
    Image(usize),
    Missing,
}

pub struct Loaded {
    pub path: CString,
    pub header: usize,
    pub slide: usize,
    pub end: usize,
    pub image: Image<'static>,
    libraries: Vec<Provider>,
    initialized: bool,
    /// Its constructors and those of its libraries are done.
    ready: bool,
    /// Made when the first address is looked up.
    places: std::cell::OnceCell<Vec<(u64, u32)>>,
}

impl Loaded {
    /// The last symbol at or before an address of the file.
    fn nearest(&self, offset: u64) -> Option<libmacho::Symbol<'static>> {
        let places = self.places.get_or_init(|| self.image.places());
        let after = places.partition_point(|p| p.0 <= offset);
        self.image.symbol(places.get(after.checked_sub(1)?)?.1)
    }
    fn section_addr(&self, s: &Section) -> usize {
        self.slide.wrapping_add(s.addr as usize)
    }
}

#[derive(Default)]
pub struct Dyld {
    pub images: Vec<&'static mut Loaded>,
    by_path: HashMap<String, usize>,
    /// Loaded images whose addresses are not filled in yet.
    unlinked: Vec<usize>,
    /// The parts of the system by the names that images use. Each symbol asks for its
    /// part, so the file system answers only once.
    system: HashMap<String, usize>,
    main_dir: String,
    /// The run paths of all images, in the order they came.
    rpaths: Vec<String>,
    /// Those of the images that are being loaded right now, each because of the one before.
    chain: Vec<Vec<String>>,
    traps: HashMap<String, usize>,
    trap_page: (usize, usize),
    /// Functions of the program that want to know about new images.
    on_add: Vec<AddImage>,
    /// Called for each image right before its constructors.
    on_start: Option<AddImage>,
    announced: usize,
    /// First class that no library provides although a class of the program
    /// is derived from it. Other missing classes are nil.
    missing_class: Option<String>,
}

type AddImage = unsafe extern "C" fn(usize, usize);

static DYLD: Mutex<Option<Dyld>> = Mutex::new(None);

type Fail = String;

fn text(e: Error) -> Fail {
    e.to_string()
}

pub struct Guard(MutexGuard<'static, Option<Dyld>>);
impl std::ops::Deref for Guard {
    type Target = Dyld;
    fn deref(&self) -> &Dyld {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut Dyld {
        self.0.as_mut().unwrap()
    }
}

pub fn try_hold() -> Option<crate::sys::fork::Held> {
    crate::sys::fork::try_hold(&DYLD)
}

pub fn lock() -> Guard {
    let mut guard = DYLD.lock().unwrap();
    guard.get_or_insert_with(Dyld::default);
    Guard(guard)
}

/// Directory with the Mach-O libraries of MXE, laid out like the root of a
/// macOS system.
pub fn library_root() -> String {
    std::env::var("MXE_ROOT").unwrap_or_else(|_| {
        let exe = std::env::current_exe().unwrap_or_default();
        let dir = exe.parent().and_then(|d| d.parent()).unwrap_or(std::path::Path::new("/"));
        dir.join(if cfg!(target_arch = "aarch64") || crate::arm64::active() { "root-arm64" } else { "root" }).to_string_lossy().into_owned()
    })
}

/// The processor whose code this process runs.
#[cfg(target_arch = "x86_64")]
fn processor() -> u32 {
    if crate::arm64::active() { libmacho::CPU_ARM64 } else { libmacho::CPU_X86_64 }
}

/// A program that has code for both runs without the translator, unless
/// `MXE_ARCH=arm64` says otherwise.
#[cfg(target_arch = "x86_64")]
fn choose(slices: &[libmacho::Slice], path: &str) -> Result<(), Fail> {
    let has = |cpu| slices.iter().any(|s| s.cpu == cpu);
    let native = has(libmacho::CPU_X86_64);
    if native && !(has(libmacho::CPU_ARM64) && std::env::var("MXE_ARCH").is_ok_and(|a| a == "arm64")) {
        return Ok(());
    }
    if !has(libmacho::CPU_ARM64) {
        return Err("no code for Intel or Apple processors in this file".into());
    }
    if !crate::arm64::AVAILABLE {
        return Err("this program is only available for Apple processors, and this MXE was built without the translator".into());
    }
    crate::arm64::activate();
    crate::arm64::keep(path);
    Ok(())
}

/// The frameworks of MXE have their files at the top and not in `Versions/A`.
pub fn unversioned(path: &str) -> Cow<'_, str> {
    let version = path.split_once(".framework/Versions/").and_then(|(at, rest)| Some((at, rest.split_once('/')?.1)));
    version.map_or(Cow::Borrowed(path), |(at, rest)| Cow::Owned(format!("{at}.framework/{rest}")))
}

/// Where a library of the system lies. anyOS has a /System of its own, which
/// contains these libraries, so a path may already be complete.
fn system_library(name: &str) -> Option<String> {
    let root = library_root();
    let inside = name.strip_prefix(&*root).is_some_and(|rest| rest.starts_with('/'));
    let system = name.starts_with("/usr/lib/") || name.starts_with("/System/");
    (system && !inside).then(|| format!("{root}{}", unversioned(name)))
}

fn dirname(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(dir, _)| dir)
}

pub fn start(path: &str) -> Result<Start, Fail> {
    let mut dyld = lock();
    dyld.main_dir = dirname(path).to_string();
    let main = dyld.load(path)?;
    dyld.finish()?;
    if let Some(class) = &dyld.missing_class {
        return Err(format!("this program needs a class that is not available yet: {class}"));
    }
    let loaded = &dyld.images[main];
    if loaded.image.filetype != Image::EXECUTE {
        return Err("not a program".into());
    }
    Ok(match loaded.image.entry {
        Entry::Main { offset, .. } => Start::Main(loaded.header + offset as usize),
        Entry::Thread { address } => Start::Raw(loaded.slide.wrapping_add(address as usize)),
        Entry::None => return Err("no entry point".into()),
    })
}

fn read_file(path: &str) -> Result<(std::fs::File, &'static [u8]), Fail> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len() as usize;
    if len == 0 {
        return Err(text(Error::NotMachO));
    }
    let map = unsafe {
        libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), 0)
    };
    if map == libc::MAP_FAILED {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // Names and tables are used for the lifetime of the process.
    Ok((file, unsafe { std::slice::from_raw_parts(map as *const u8, len) }))
}

fn protection(prot: u32) -> c_int {
    let prot = if crate::arm64::active() && prot & 4 != 0 { prot & 3 | 1 } else { prot };
    (if prot & 1 != 0 { libc::PROT_READ } else { 0 })
        | (if prot & 2 != 0 { libc::PROT_WRITE } else { 0 })
        | (if prot & 4 != 0 { libc::PROT_EXEC } else { 0 })
}

fn page_up(n: usize) -> usize {
    (n + 4095) & !4095
}

impl Dyld {
    /// Loads an image with everything it depends on and returns its index.
    fn load(&mut self, path: &str) -> Result<usize, Fail> {
        if let Some(&index) = self.by_path.get(path) {
            return Ok(index);
        }
        let (file, data) = read_file(path)?;
        #[cfg(target_arch = "aarch64")]
        let slice = libmacho::arm64_slice(data).map_err(text)?;
        #[cfg(target_arch = "x86_64")]
        let slices = libmacho::slices(data).map_err(text)?;
        if self.images.is_empty() {
            #[cfg(target_arch = "x86_64")]
            choose(&slices, path)?;
            crate::sys::fork::init();
            crate::place::release();
        }
        #[cfg(target_arch = "x86_64")]
        let slice = slices.iter().find(|s| s.cpu == processor()).ok_or("no code for this kind of program in this file")?;
        let image = Image::parse(&data[slice.offset as usize..][..slice.size as usize]).map_err(text)?;
        if image.encrypted {
            return Err("this copy is protected by the App Store and cannot run here".into());
        }
        let (low, high) = image.span().map_err(text)?;
        let slide = map(&image, &file, slice.offset, low, (high - low) as usize)?;
        let header = slide.wrapping_add(image.header_address().map_err(text)? as usize);
        debug!("{path} at {header:#x}");
        let index = self.images.len();
        self.images.push(Box::leak(Box::new(Loaded {
            path: CString::new(path).map_err(|e| e.to_string())?,
            header,
            slide,
            end: slide.wrapping_add(high as usize),
            image,
            libraries: Vec::new(),
            initialized: false,
            ready: false,
            places: Default::default(),
        })));
        self.by_path.insert(path.to_string(), index);

        let dir = dirname(path).to_string();
        let own_rpaths: Vec<_> = self.images[index].image.rpaths.clone().into_iter().map(|p| self.expand(p, &dir)).collect();
        self.rpaths.extend(own_rpaths.iter().cloned());
        self.chain.push(own_rpaths);
        let result = self.load_libraries(index, &dir);
        self.chain.pop();
        result?;
        self.unlinked.push(index);
        Ok(index)
    }

    fn load_libraries(&mut self, index: usize, dir: &str) -> Result<(), Fail> {
        let dylibs = self.images[index].image.dylibs.clone();
        for lib in dylibs {
            let provider = self.library(lib.path, dir)?;
            if provider == Provider::Missing {
                if lib.kind != DylibKind::Weak && !lib.path.starts_with("/usr/lib/") && !lib.path.starts_with("/System/") {
                    return Err(format!("library {} was not found", lib.path));
                }
                debug!("{}: not available", lib.path);
            }
            self.images[index].libraries.push(provider);
        }
        Ok(())
    }

    /// Where `@rpath` may be: the image that asks comes first with its paths in
    /// their order, then whoever has loaded it, up to the program. Who asks is
    /// not known for `dlopen`, so the paths of all others follow.
    fn run_paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = self.chain.iter().rev().flatten().cloned().collect();
        if let Some(main) = self.images.first() {
            paths.extend(main.image.rpaths.iter().map(|p| self.expand(p, &self.main_dir)));
        }
        paths.extend(self.rpaths.iter().rev().cloned());
        let mut seen = std::collections::HashSet::new();
        paths.retain(|p| seen.insert(p.clone()));
        paths
    }

    /// Fills in the addresses of all new images, libraries first. Only now, as
    /// an image may use a name from any other one without saying from which.
    fn finish(&mut self) -> Result<(), Fail> {
        while !self.unlinked.is_empty() {
            let index = self.unlinked.remove(0);
            self.link(index)?;
        }
        Ok(())
    }

    /// `library` for the program: all of it or nothing.
    fn open(&mut self, name: &str, dir: &str) -> Result<Provider, Fail> {
        let (images, rpaths) = (self.images.len(), self.rpaths.len());
        self.library(name, dir).and_then(|p| self.finish().map(|()| p)).inspect_err(|_| self.forget(images, rpaths))
    }

    fn expand(&self, path: &str, dir: &str) -> String {
        for (prefix, base) in [("@executable_path", &*self.main_dir), ("@loader_path", dir)] {
            if let Some(rest) = path.strip_prefix(prefix) {
                return format!("{base}{rest}");
            }
        }
        path.to_string()
    }

    fn library(&mut self, name: &str, dir: &str) -> Result<Provider, Fail> {
        if symbols::is_host_library(name) {
            return Ok(Provider::Host);
        }
        if let Some(&index) = self.system.get(name) {
            return Ok(Provider::Image(index));
        }
        let mut candidates = Vec::new();
        if let Some(rest) = name.strip_prefix("@rpath") {
            candidates.extend(self.run_paths().iter().map(|r| format!("{r}{rest}")));
        } else if let Some(path) = system_library(name) {
            candidates.push(path);
        } else {
            candidates.push(self.expand(name, dir));
            // A relative path also counts from each folder of the run path.
            if !name.starts_with(['/', '@']) {
                candidates.extend(self.run_paths().iter().map(|r| format!("{r}/{name}")));
            }
        }
        for path in candidates {
            if let Ok(path) = std::fs::canonicalize(&path) {
                let (images, rpaths) = (self.images.len(), self.rpaths.len());
                let index = self.load(&path.to_string_lossy()).inspect_err(|_| self.forget(images, rpaths))?;
                if system_library(name).is_some() {
                    self.system.insert(name.to_string(), index);
                }
                return Ok(Provider::Image(index));
            }
        }
        Ok(Provider::Missing)
    }

    /// Takes back what a load has added that failed halfway, as if nobody had
    /// asked for it. Its memory stays: thread-local variables may point there.
    fn forget(&mut self, images: usize, rpaths: usize) {
        self.images.truncate(images);
        self.rpaths.truncate(rpaths);
        self.unlinked.retain(|&i| i < images);
        self.by_path.retain(|_, i| *i < images);
        self.system.retain(|_, i| *i < images);
    }

    fn link(&mut self, index: usize) -> Result<(), Fail> {
        let this: *const Loaded = &*self.images[index];
        // Images are never freed or moved, see `load`.
        let this: &'static Loaded = unsafe { &*this };
        this.image
            .for_each_fixup(&mut |fixup| {
                let slot = |at: u64| this.slide.wrapping_add(at as usize) as *mut usize;
                match fixup {
                    Fixup::Rebase { auth: Some(_), .. } | Fixup::Bind { auth: Some(_), .. } => {
                        #[cfg(target_arch = "aarch64")]
                        return Err(Error::Unsupported("authenticated arm64e pointers"));
                        #[cfg(target_arch = "x86_64")]
                        return Err(Error::Unsupported("signed pointers on x86-64"));
                    }
                    Fixup::Rebase { at, target, high, .. } => unsafe {
                        let value = this.slide.wrapping_add(target as usize) | (high as usize) << 56;
                        slot(at).write_unaligned(value);
                    },
                    Fixup::Bind { at, bind, .. } => {
                        let value = self.bind(index, &bind);
                        unsafe { slot(at).write_unaligned(value) }
                    }
                    Fixup::Coalesce { at, bind } => {
                        if let Some(value) = self.weak(bind.name) {
                            unsafe { slot(at).write_unaligned(value.wrapping_add(bind.addend as usize)) }
                        }
                    }
                }
                Ok(())
            })
            .map_err(text)?;
        let get = if crate::arm64::active() && this.image.sections.iter().any(|s| s.kind() == Section::TLV_DESCRIPTORS) {
            let Ok(Provider::Image(jump)) = self.library(crate::arm64::JUMP, "") else { return Err("a part of MXE is missing".into()) };
            self.export(jump, "__tlv_bootstrap", 0).unwrap_or(0)
        } else {
            sys::tlv::mxe_tlv_get as *const () as usize
        };
        sys::tlv::register(this, get)?;
        self.protect(index);
        Ok(())
    }

    /// Constant data was writable for the fixups only.
    fn protect(&self, index: usize) {
        const READ_ONLY: u32 = 0x10;
        let loaded = &self.images[index];
        for s in loaded.image.segments.iter().filter(|s| s.flags & READ_ONLY != 0 && s.vmsize != 0) {
            let start = loaded.slide.wrapping_add(s.vmaddr as usize);
            unsafe { libc::mprotect(start as *mut c_void, page_up(s.vmsize as usize), libc::PROT_READ) };
        }
    }

    fn bind(&mut self, index: usize, bind: &Bind) -> usize {
        if let Some(part) = symbols::part_of_system(bind.name).filter(|_| symbols::find(bind.name).is_none()) {
            // Loaded with the first program that needs it, then found below.
            // As a library of the image it is also initialized before it.
            match self.library(part, "") {
                Ok(p @ Provider::Image(i)) if i != index && !self.images[index].libraries.contains(&p) => {
                    self.images[index].libraries.push(p);
                }
                Ok(_) => {}
                Err(e) => debug!("{part}: {e}"),
            }
        }
        let found = match bind.ordinal {
            Ordinal::This => self.export(index, bind.name, 0),
            Ordinal::MainExecutable => self.export(0, bind.name, 0),
            Ordinal::Flat => self.flat(bind.name),
            Ordinal::Weak => self.weak(bind.name).or_else(|| self.flat(bind.name)),
            Ordinal::Library(n) => match self.images[index].libraries.get(n) {
                // Names have moved between frameworks. Another one may have it here.
                Some(&p) => self.provided(p, bind.name, 0).or_else(|| match p {
                    Provider::Host => None,
                    // The newer names of LAPACK are the same functions here.
                    _ => self.flat(bind.name).or_else(|| self.flat(&format!("{}_", bind.name.strip_suffix("$NEWLAPACK")?))),
                }),
                None => None,
            },
        };
        let system = |n: usize| self.images[index].image.dylibs.get(n).is_some_and(|l| symbols::is_host_library(&unversioned(&l.path)) || l.path.starts_with("/usr/lib/system/"));
        let found = match bind.ordinal {
            Ordinal::Library(n) if found.is_none() && system(n) => self.more(bind.name),
            Ordinal::Flat if found.is_none() => self.more(bind.name),
            _ => found,
        };
        match found {
            Some(address) => address.wrapping_add(bind.addend as usize),
            None => {
                let library = match bind.ordinal {
                    Ordinal::Library(n) => self.images[index].image.dylibs.get(n).map_or("", |l| l.path),
                    _ => "",
                };
                // Programs should test the optional ones, but not all do so for each name.
                if bind.optional {
                    debug!("without {} from {library}", bind.name);
                    return 0;
                }
                debug!("missing {} from {library}", bind.name);
                let framework = library.rsplit('/').next().unwrap_or(library);
                if let Some(class) = bind.name.strip_prefix("_OBJC_METACLASS_$_") {
                    self.missing_class.get_or_insert_with(|| format!("{class} ({framework})"));
                }
                if let Some(class) = bind.name.strip_prefix("_OBJC_CLASS_$_") {
                    // As for a class that an older macOS does not have.
                    eprintln!("mxe: {class} ({framework}) is not available yet");
                    return 0;
                }
                if is_constant(bind.name) {
                    return self.constant(bind.name);
                }
                self.trap(bind.name, library)
            }
        }
    }

    fn provided(&self, provider: Provider, name: &str, depth: u32) -> Option<usize> {
        match provider {
            Provider::Host => symbols::find(name).or_else(|| self.part(name)),
            Provider::Image(i) => self.export(i, name, depth),
            Provider::Missing => None,
        }
    }

    fn part_or_load(&mut self, name: &str) -> Result<Provider, Fail> {
        symbols::part_of_system(name).map_or(Ok(Provider::Missing), |part| self.library(part, ""))
    }

    fn part(&self, name: &str) -> Option<usize> {
        let path = symbols::part_of_system(name)?;
        let index = self.images.iter().position(|l| l.path.to_bytes().ends_with(path.as_bytes()))?;
        self.export(index, name, 0)
    }

    /// The part of libSystem that is a library of its own because few need it.
    fn more(&mut self, name: &str) -> Option<usize> {
        match self.library("/usr/lib/system/libsystem_more.dylib", "") {
            Ok(Provider::Image(i)) => self.export(i, name, 0).or_else(|| self.export(i, name.split_once('$')?.0, 0)),
            _ => None,
        }
    }

    /// Finds a name exported by an image or by a library it re-exports.
    fn export(&self, index: usize, name: &str, depth: u32) -> Option<usize> {
        if depth > 16 {
            return None;
        }
        let loaded = &self.images[index];
        if let Ok(Some(export)) = loaded.image.export(name) {
            let at = |offset: u64| loaded.header.wrapping_add(offset as usize);
            return match export.kind {
                ExportKind::Regular(o) | ExportKind::ThreadLocal(o) => Some(at(o)),
                ExportKind::Absolute(v) => Some(v as usize),
                ExportKind::Resolver { resolver, .. } => {
                    Some(unsafe { crate::arm64::call(at(resolver), &[]) })
                }
                ExportKind::Reexport { ordinal, name: other } => {
                    let name = if other.is_empty() { name } else { other };
                    let provider = *loaded.libraries.get((ordinal as usize).checked_sub(1)?)?;
                    self.provided(provider, name, depth + 1)
                }
            };
        }
        if !loaded.image.has_export_trie() {
            let found = loaded.image.symbols().find(|s| {
                s.name == name && s.is_external() && s.is_defined() && !s.is_debug()
            });
            if let Some(s) = found {
                return Some(loaded.slide.wrapping_add(s.value as usize));
            }
        }
        loaded
            .image
            .dylibs
            .iter()
            .zip(&loaded.libraries)
            .filter(|(d, _)| d.kind == DylibKind::Reexport)
            .find_map(|(_, &p)| self.provided(p, name, depth + 1))
    }

    fn flat(&self, name: &str) -> Option<usize> {
        (0..self.images.len()).find_map(|i| self.export(i, name, 0)).or_else(|| symbols::find(name))
    }

    /// First definition among images that take part in C++ coalescing.
    fn weak(&self, name: &str) -> Option<usize> {
        let takes_part = |l: &Loaded| l.image.flags & (Image::FLAG_WEAK_DEFINES | Image::FLAG_BINDS_TO_WEAK) != 0;
        let candidates = || (0..self.images.len()).filter(|&i| takes_part(&self.images[i]));
        // An ordinary definition overrides weak ones in any image.
        let strong = candidates().find(|&i| matches!(self.images[i].image.export(name), Ok(Some(e)) if !e.weak));
        strong
            .or_else(|| candidates().find(|&i| matches!(self.images[i].image.export(name), Ok(Some(_)))))
            .and_then(|i| self.export(i, name, 0))
    }

    /// A text with its own name in place of a constant that no library has. As
    /// a key or the name of a message it matches nothing.
    fn constant(&mut self, name: &str) -> usize {
        if let Some(&address) = self.traps.get(name) {
            return address;
        }
        const CLASS: &str = "___CFConstantStringClassReference";
        let Some(class) = self.flat(CLASS) else { return Box::leak(Box::new(0usize)) as *const usize as usize };
        let text = CString::new(name.strip_prefix('_').unwrap_or(name)).unwrap_or_default();
        const BYTES_WITH_END: usize = 0x7c8;
        let length = text.as_bytes().len();
        let object: &'static [usize; 4] = Box::leak(Box::new([class, BYTES_WITH_END, text.into_raw() as usize, length]));
        let address = Box::leak(Box::new(object.as_ptr() as usize)) as *const usize as usize;
        self.traps.insert(name.to_string(), address);
        address
    }

    /// Code address that names the missing function when it is called.
    fn trap(&mut self, name: &str, library: &str) -> usize {
        if let Some(&address) = self.traps.get(name) {
            return address;
        }
        let message = CString::new(format!("{} ({})", name.strip_prefix('_').unwrap_or(name), library)).unwrap_or_default();
        const SIZE: usize = 32;
        let (page, used) = self.trap_page;
        let (page, used) = if page == 0 || used + SIZE > 4096 {
            let page = {
                #[cfg(target_arch = "x86_64")]
                if crate::arm64::active() { crate::arm64::native_pages(1) as *mut c_void } else { allocate_trap_page() }
                #[cfg(target_arch = "aarch64")]
                allocate_trap_page()
            };
            fn allocate_trap_page() -> *mut c_void { unsafe {
                libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0)
            } }
            assert!(page != libc::MAP_FAILED, "out of memory");
            (page as usize, 0)
        } else {
            unsafe { libc::mprotect(page as *mut c_void, 4096, libc::PROT_READ | libc::PROT_WRITE) };
            (page, used)
        };
        let mut code = Vec::with_capacity(SIZE);
        #[cfg(target_arch = "x86_64")]
        {
            code.extend([0x48, 0x83, 0xec, 0x08]); // sub rsp, 8
            code.extend([0x48, 0xbf]); // mov rdi, message
            code.extend((message.into_raw() as usize).to_le_bytes());
            code.extend([0x48, 0xb8]); // mov rax, missing
            code.extend((missing as extern "C" fn(*const c_char) -> usize as usize).to_le_bytes());
            code.extend([0xff, 0xd0, 0x48, 0x83, 0xc4, 0x08, 0xc3]); // call rax; add rsp, 8; ret
        }
        #[cfg(target_arch = "aarch64")]
        {
            // Load the message and tail-call missing, preserving the caller's LR.
            for word in [0x58000080u32, 0x580000b0, 0xd61f0200, 0xd503201f] {
                code.extend(word.to_le_bytes()); // ldr x0,+16; ldr x16,+20; br x16; nop
            }
            code.extend((message.into_raw() as usize).to_le_bytes());
            code.extend((missing as *const () as usize).to_le_bytes());
        }
        let address = page + used;
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr(), address as *mut u8, code.len());
            #[cfg(target_arch = "aarch64")]
            {
                extern "C" { fn __clear_cache(start: usize, end: usize); }
                __clear_cache(address, address + code.len());
            }
            libc::mprotect(page as *mut c_void, 4096, libc::PROT_READ | libc::PROT_EXEC);
        }
        self.trap_page = (page, used + SIZE);
        self.traps.insert(name.to_string(), address);
        address
    }

    pub fn containing(&self, address: usize) -> Option<usize> {
        self.images.iter().position(|l| (l.header..l.end).contains(&address))
    }
}

/// Whether a name of a framework stands for a constant and not for a function.
/// Nearly all constants are texts.
fn is_constant(name: &str) -> bool {
    let name = name.strip_prefix('_').unwrap_or(name);
    let capital = |n: usize| name.as_bytes().get(n).is_some_and(u8::is_ascii_uppercase);
    if name.starts_with('k') && capital(1) {
        return true;
    }
    const WITHOUT_FUNCTIONS: [&str; 6] = ["VN", "CI", "CB", "UN", "MP", "CH"];
    let class = capital(0) && capital(1) && capital(2);
    // Families of AppKit that hold nothing but names.
    const FAMILIES: [&str; 7] = ["NSPasteboardType", "NSSharingServiceName", "NSDraggingImageComponent", "NSImageName", "NSAccessibility", "NSDevice", "NSFullScreenMode"];
    const FUNCTIONS: [&str; 6] = ["NSAccessibilityPost", "NSAccessibilityAction", "NSAccessibilityRole", "NSAccessibilityUn", "NSAccessibilityFrame", "NSAccessibilityPoint"];
    if FAMILIES.iter().any(|f| name.starts_with(f)) && (name.ends_with("Attribute") || !FUNCTIONS.iter().any(|f| name.starts_with(f))) {
        return true;
    }
    class && (WITHOUT_FUNCTIONS.iter().any(|p| name.starts_with(p)) || ["Key", "Notification", "Name", "Attribute"].iter().any(|e| name.ends_with(e)))
}

/// Names the place of an address for messages about errors.
pub fn describe(address: usize) -> Option<String> {
    // Several threads may ask at once. One that has the lock itself, stopped by
    // a signal, must not wait for ever.
    let dyld = (0..2000).find_map(|_| {
        DYLD.try_lock().ok().or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(1));
            None
        })
    })?;
    let dyld = dyld.as_ref()?;
    let loaded = &dyld.images[dyld.containing(address)?];
    let offset = address.wrapping_sub(loaded.slide) as u64;
    let nearest = loaded.nearest(offset);
    let file = loaded.path.to_string_lossy();
    let file = file.rsplit('/').next().unwrap_or("");
    Some(nearest.map_or(format!("{file}+{offset:#x}"), |s| format!("{file} {}+{:#x}", s.name, offset - s.value)))
}

/// Ends the program. With `MXE_TOLERANT=1` it goes on with 0, to find out in
/// one run what else is missing.
extern "C" fn missing(name: *const c_char) -> usize {
    static NAMED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let tolerant = std::env::var_os("MXE_TOLERANT").is_some();
    if let Ok(mut named) = NAMED.lock() {
        if !named.contains(&(name as usize)) {
            named.push(name as usize);
            let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
            crate::report::tell(&format!("mxe: this program needs a function that is not available yet: {name}\n"));
        }
    }
    if !tolerant {
        unsafe { crate::sys::extra::abort() }
    }
    0
}

/// Reserves the address range, then places each segment. Returns the slide.
fn map(image: &Image, file: &std::fs::File, slice: u64, low: u64, size: usize) -> Result<usize, Fail> {
    let movable = image.filetype != Image::EXECUTE || image.flags & Image::FLAG_PIE != 0;
    let error = || std::io::Error::last_os_error().to_string();
    let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
    let fixed = if movable { 0 } else { libc::MAP_FIXED_NOREPLACE };
    let hint = match movable {
        #[cfg(target_arch = "x86_64")]
        true if crate::arm64::active() => crate::arm64::image_place(size),
        true => 0,
        false => low as usize,
    };
    // Pages have 16 KB on Apple processors.
    let spare = if movable && (cfg!(target_arch = "aarch64") || crate::arm64::active()) { 16 << 10 } else { 0 };
    let base = unsafe { libc::mmap(hint as *mut c_void, size + spare, libc::PROT_NONE, flags | fixed, -1, 0) };
    if base == libc::MAP_FAILED {
        return Err(error());
    }
    let base = if spare != 0 { (base as usize).next_multiple_of(spare) as *mut c_void } else { base };
    if !movable && base as usize != low as usize {
        return Err("the fixed address of this program is in use".into());
    }
    let slide = (base as usize).wrapping_sub(low as usize);
    for s in image.segments.iter().filter(|s| s.vmsize != 0 && s.initprot | s.maxprot != 0) {
        let start = slide.wrapping_add(s.vmaddr as usize);
        let prot = protection(s.initprot);
        if prot & libc::PROT_WRITE != 0 && prot & libc::PROT_EXEC != 0 {
            return Err("a segment is writable and executable".into());
        }
        let in_file = page_up(s.filesize as usize);
        if s.filesize != 0 {
            let offset = (slice + s.fileoff) as i64;
            if offset % 4096 != 0 {
                return Err("program is not aligned in its file".into());
            }
            let r = unsafe {
                libc::mmap(start as *mut c_void, s.filesize as usize, prot,
                    libc::MAP_PRIVATE | libc::MAP_FIXED, file.as_raw_fd(), offset)
            };
            if r == libc::MAP_FAILED {
                return Err(error());
            }
            let tail = in_file - s.filesize as usize;
            if tail != 0 && prot & libc::PROT_WRITE != 0 {
                unsafe { std::ptr::write_bytes((start + s.filesize as usize) as *mut u8, 0, tail) };
            }
        }
        #[cfg(target_arch = "x86_64")]
        if s.initprot & 4 != 0 && crate::arm64::active() {
            crate::arm64::add_image(start, s.filesize as usize);
        }
        let total = page_up(s.vmsize as usize);
        if total > in_file {
            let r = unsafe {
                libc::mprotect((start + in_file) as *mut c_void, total - in_file, prot)
            };
            if r != 0 {
                return Err(error());
            }
        }
    }
    Ok(slide)
}

enum Step {
    /// The constructors that follow belong to this image.
    Image(usize, usize),
    Run(usize),
}

/// Whether the file is a library for this processor. Loads nothing.
pub fn can_load(name: &str) -> bool {
    let path = system_library(name).unwrap_or_else(|| name.to_string());
    #[cfg(target_arch = "aarch64")]
    return symbols::is_host_library(name)
        || read_file(&path).is_ok_and(|(_, data)| libmacho::arm64_slice(data).is_ok());
    #[cfg(target_arch = "x86_64")]
    return symbols::is_host_library(name)
        || read_file(&path).ok().and_then(|(_, data)| libmacho::slices(data).ok()).is_some_and(|s| s.iter().any(|s| s.cpu == processor()));
}

/// Whether the program itself, not one of its libraries, names a library below `folder`.
pub fn program_uses(folder: &str) -> bool {
    lock().images.first().is_some_and(|l| l.image.dylibs.iter().any(|d| d.path.starts_with(folder)))
}

/// Runs constructors of all new images, dependencies first.
pub fn run_initializers() {
    fn visit(dyld: &mut Dyld, index: usize, order: &mut Vec<usize>) {
        if std::mem::replace(&mut dyld.images[index].initialized, true) {
            return;
        }
        for p in dyld.images[index].libraries.clone() {
            if let Provider::Image(i) = p {
                visit(dyld, i, order);
            }
        }
        order.push(index);
    }
    let mut dyld = lock();
    let mut order = Vec::new();
    for i in 0..dyld.images.len() {
        visit(&mut dyld, i, &mut order);
    }
    let mut functions = Vec::new();
    for &i in &order {
        let loaded = &dyld.images[i];
        functions.push(Step::Image(loaded.header, loaded.slide));
        for s in &loaded.image.sections {
            let (at, size) = (loaded.section_addr(s), s.size as usize);
            match s.kind() {
                Section::MOD_INIT_POINTERS => functions.extend(
                    (0..size / 8).map(|n| Step::Run(unsafe { ((at + n * 8) as *const usize).read_unaligned() })),
                ),
                Section::INIT_OFFSETS => functions.extend((0..size / 4).map(|n| Step::Run(unsafe {
                    loaded.header + ((at + n * 4) as *const u32).read_unaligned() as usize
                }))),
                _ => {}
            }
        }
    }
    let news: Vec<_> = dyld.images[dyld.announced..].iter().map(|l| (l.header, l.slide)).collect();
    dyld.announced = dyld.images.len();
    let listeners = dyld.on_add.clone();
    // Constructors may call dlopen, so the lock must be free.
    drop(dyld);
    for (header, slide) in news {
        listeners.iter().for_each(|f| unsafe { f(header, slide) });
    }
    extern "C" {
        static environ: *const *const c_char;
    }
    for step in functions {
        let f = match step {
            Step::Run(f) => f,
            Step::Image(header, slide) => {
                let listener = lock().on_start;
                if let Some(f) = listener {
                    unsafe { f(header, slide) };
                }
                continue;
            }
        };
        unsafe {
            let v = &*crate::entry::vectors();
            crate::arm64::call(f, &[v.argc as usize, v.argv as usize, environ as usize, v.apple as usize]);
        }
    }
    let mut dyld = lock();
    order.iter().for_each(|&i| dyld.images[i].ready = true);
}

/// The thread that runs constructors for `dlopen`, and how deep: they may call it again.
static STARTING: Mutex<(usize, usize)> = Mutex::new((0, 0));
static STARTED: Condvar = Condvar::new();

/// Runs the constructors that image `index` needs. If another thread is at it,
/// waits for it, so nobody uses a library that is not ready.
fn make_ready(index: usize) {
    thread_local!(static ME: u8 = const { 0 });
    if lock().images[index].ready {
        return;
    }
    let me = ME.with(|m| m as *const u8 as usize);
    let mut turn = STARTED.wait_while(STARTING.lock().unwrap(), |t| t.1 != 0 && t.0 != me).unwrap();
    *turn = (me, turn.1 + 1);
    drop(turn);
    run_initializers();
    STARTING.lock().unwrap().1 -= 1;
    STARTED.notify_all();
}

pub mod api {
    //! `dlopen` family and `_dyld_*`.
    use super::*;
    use std::cell::Cell;

    thread_local!(static ERROR: Cell<*const c_char> = const { Cell::new(std::ptr::null()) });

    fn set_error(message: String) {
        // A program reads the message at any later time. It is small and rare.
        ERROR.set(CString::new(message).unwrap_or_default().into_raw());
    }

    const HOST: usize = 1;
    const SELF: usize = usize::MAX - 2;
    const DEFAULT: usize = usize::MAX - 1;
    const NEXT: usize = usize::MAX;
    const MAIN_ONLY: usize = usize::MAX - 4;

    /// Handles are image index + 2. The host libraries share handle 1.
    pub unsafe extern "C" fn dlopen(path: *const c_char, mode: c_int) -> usize {
        const NOLOAD: c_int = 0x10;
        if path.is_null() {
            return DEFAULT;
        }
        let name = CStr::from_ptr(path).to_string_lossy();
        let mut dyld = lock();
        let dir = dyld.main_dir.clone();
        let known = dyld.images.len();
        let result = dyld.open(&name, &dir);
        drop(dyld);
        match result {
            Ok(Provider::Host) => HOST,
            Ok(Provider::Image(i)) if i < known || mode & NOLOAD == 0 => {
                make_ready(i);
                i + 2
            }
            Ok(_) => {
                set_error(format!("dlopen({name}): library was not found"));
                0
            }
            Err(e) => {
                set_error(format!("dlopen({name}): {e}"));
                0
            }
        }
    }

    pub unsafe extern "C" fn dlclose(_handle: usize) -> c_int {
        0
    }

    pub unsafe extern "C" fn dlerror() -> *const c_char {
        ERROR.replace(std::ptr::null())
    }

    pub unsafe extern "C" fn dlsym(handle: usize, name: *const c_char) -> usize {
        let name = format!("_{}", CStr::from_ptr(name).to_string_lossy());
        let mut dyld = lock();
        if symbols::is_quick(&name) {
            let _ = dyld.part_or_load(&name).and_then(|_| dyld.finish());
        }
        let found = match handle {
            HOST => dyld.provided(Provider::Host, &name, 0),
            DEFAULT | NEXT | SELF => dyld.flat(&name),
            MAIN_ONLY => dyld.export(0, &name, 0),
            h if h >= 2 && h - 2 < dyld.images.len() => dyld.export(h - 2, &name, 0).or_else(|| {
                // A handle also covers the libraries of the image.
                dyld.images[h - 2].libraries.iter().find_map(|&p| dyld.provided(p, &name, 0))
            }),
            _ => None,
        };
        let found = found.or_else(|| crate::gl::find(&name[1..]));
        found.unwrap_or_else(|| {
            set_error(format!("dlsym({}): symbol not found", &name[1..]));
            0
        })
    }

    /// `struct dyld_unwind_sections`
    #[repr(C)]
    pub struct UnwindSections {
        header: usize,
        dwarf: (usize, usize),
        compact: (usize, usize),
    }

    pub unsafe extern "C" fn find_unwind_sections(address: usize, out: *mut UnwindSections) -> bool {
        let dyld = lock();
        let Some(loaded) = dyld.containing(address).map(|i| &dyld.images[i]) else { return false };
        let find = |name| {
            let s = loaded.image.sections.iter().find(|s| s.segment == "__TEXT" && s.name == name);
            s.map_or((0, 0), |s| (loaded.section_addr(s), s.size as usize))
        };
        *out = UnwindSections { header: loaded.header, dwarf: find("__eh_frame"), compact: find("__unwind_info") };
        true
    }

    /// Calls the function for all images that are there and for later ones.
    pub unsafe extern "C" fn on_add_image(f: AddImage) {
        let mut dyld = lock();
        dyld.on_add.push(f);
        let known: Vec<_> = dyld.images[..dyld.announced].iter().map(|l| (l.header, l.slide)).collect();
        drop(dyld);
        known.into_iter().for_each(|(header, slide)| f(header, slide));
    }

    /// For the Objective-C runtime, which runs `+load` methods at this time.
    pub unsafe extern "C" fn on_start_image(f: AddImage) {
        lock().on_start = Some(f);
    }

    #[repr(C)]
    pub struct DlInfo {
        file: *const c_char,
        base: usize,
        name: *const c_char,
        address: usize,
    }

    pub unsafe extern "C" fn dladdr(address: usize, info: *mut DlInfo) -> c_int {
        let dyld = lock();
        let Some(loaded) = dyld.containing(address).map(|i| &dyld.images[i]) else { return 0 };
        let offset = address.wrapping_sub(loaded.slide) as u64;
        let nearest = loaded.nearest(offset);
        *info = DlInfo { file: loaded.path.as_ptr(), base: loaded.header, name: std::ptr::null(), address: 0 };
        if let Some(s) = nearest {
            // Names lie NUL-terminated in the mapped file.
            (*info).name = s.name.strip_prefix('_').unwrap_or(s.name).as_ptr() as *const c_char;
            (*info).address = loaded.slide.wrapping_add(s.value as usize);
        }
        1
    }

    pub extern "C" fn image_count() -> u32 {
        lock().images.len() as u32
    }
    pub extern "C" fn image_header(index: u32) -> usize {
        lock().images.get(index as usize).map_or(0, |l| l.header)
    }
    pub extern "C" fn image_slide(index: u32) -> usize {
        lock().images.get(index as usize).map_or(0, |l| l.slide)
    }
    pub extern "C" fn image_name(index: u32) -> *const c_char {
        lock().images.get(index as usize).map_or(std::ptr::null(), |l| l.path.as_ptr())
    }
    pub unsafe extern "C" fn executable_path(buffer: *mut c_char, size: *mut u32) -> c_int {
        let dyld = lock();
        let path = dyld.images[0].path.as_bytes_with_nul();
        if (*size as usize) < path.len() {
            *size = path.len() as u32;
            return -1;
        }
        std::ptr::copy_nonoverlapping(path.as_ptr() as *const c_char, buffer, path.len());
        0
    }
}

#[cfg(test)]
mod tests {
    use super::is_constant;
    #[test]
    fn constants_are_told_from_functions() {
        for name in ["_kSecAttrTokenID", "_kCATransactionDisableActions", "_VNBarcodeSymbologyQR", "_NSURLContentTypeKey", "_CIDetectorTypeFace", "_NSPasteboardTypeSound", "_NSDeviceSize", "_NSAccessibilityLanguageTextAttribute"] {
            assert!(is_constant(name), "{name}");
        }
        for name in ["_kill", "_kevent", "_CGDisplayBounds", "_NSStringFromClass", "_Ares_Key", "_notify_post", "_UTTypeCopyDescription", "_objc_msgSend", "_NSAccessibilityPostNotification", "_NSAccessibilityRoleDescription"] {
            assert!(!is_constant(name), "{name}");
        }
    }
}
