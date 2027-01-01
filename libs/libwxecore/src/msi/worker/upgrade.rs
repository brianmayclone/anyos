//! A major upgrade is a verified removal whose publication is the new install.
//! Keep the old product's file and registry undo logs live until both succeed.
use super::super::{self as msi, options::Options, registry, staged};
use super::{Input, Mode, PackageSource, BAD_PACKAGE, FAILED};
use alloc::string::String;

const CONFLICT: u32 = 1638;

pub(super) struct Previous {
    code: String,
    upgrade: String,
    version: String,
    migrate: bool,
}

impl Previous {
    pub(super) fn code(&self) -> &str {
        &self.code
    }
}

// The receipt cannot reproduce a transient FindRelatedProducts result at
// uninstall. Refuse component and feature selections that depend on it.
fn check_selection(db: &msi::Streams, pool: &[&str], uses: impl Fn(&str) -> bool) -> Result<(), u32> {
    for (name, width, column) in [("!Component", 12, 4), ("!Condition", 6, 2)] {
        let Some(table) = db.get(name) else { continue };
        let rows = table.len() / width;
        if rows > msi::MAX_ROWS || rows * width != table.len() {
            return Err(BAD_PACKAGE);
        }
        for row in 0..rows {
            let expr = msi::word(table, 2 * (column * rows + row))
                .and_then(|i| pool.get(i))
                .ok_or(BAD_PACKAGE)?;
            if uses(expr) {
                return Err(CONFLICT);
            }
        }
    }
    Ok(())
}

pub(super) fn related(
    db: &msi::Streams,
    drive: &str,
    options: &mut Options,
) -> Result<Option<Previous>, u32> {
    let Some(table) = db.get("!Upgrade").filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let pool = msi::strings(db).ok_or(BAD_PACKAGE)?;
    let own = super::installed_code(db, &pool).ok_or(BAD_PACKAGE)?;
    let rows = table.len() / 16;
    if rows > 64 || table.len() != rows * 16 {
        return Err(BAD_PACKAGE);
    }
    let installed = super::products(drive)?;
    let mut previous = None;
    for row in 0..rows {
        let text = |col: usize| {
            msi::word(table, 2 * (col * rows + row))
                .and_then(|i| pool.get(i))
                .copied()
                .ok_or(BAD_PACKAGE)
        };
        let id = text(0)?;
        if !msi::product_code(id) {
            return Err(BAD_PACKAGE);
        }
        let (min, max) = (text(1)?, text(2)?);
        let flags = msi::long(table, 8 * rows + 4 * row).ok_or(BAD_PACKAGE)? ^ 0x80000000;
        if flags & msi::related::ONLY_DETECT != 0 {
            continue;
        }
        for [code, upgrade, found] in &installed {
            if !upgrade.eq_ignore_ascii_case(id)
                || code.eq_ignore_ascii_case(own)
                || !msi::related::covers(found, min, max, flags).ok_or(BAD_PACKAGE)?
            {
                continue;
            }
            // Only a single, strictly older product and whole-product removal.
            // Detection-only, conditional language lists and partial feature
            // removal must never turn into an unconditional uninstall.
            let new_version = super::property(db, &pool, "ProductVersion")
                .and_then(msi::related::version)
                .ok_or(BAD_PACKAGE)?;
            let property = text(7)?;
            if previous.is_some()
                || !msi::product_code(code)
                || msi::related::version(found).ok_or(BAD_PACKAGE)? >= new_version
                || flags & !0x301 != 0
                || !text(3)?.is_empty()
                || !matches!(text(6)?, "" | "ALL")
                || !msi::sequence::identifier(property)
                || property.bytes().any(|b| b.is_ascii_lowercase())
                || options.get(property).is_some()
            {
                return Err(CONFLICT);
            }
            let steps = msi::sequence::ordered_steps(db, &pool).ok_or(BAD_PACKAGE)?;
            let order = |name| {
                steps
                    .iter()
                    .find(|s| s.name == name && s.order > 0 && s.condition.is_empty())
                    .map(|s| s.order)
                    .ok_or(CONFLICT)
            };
            // Earlier DLL-action planning treats Upgrade properties as empty.
            // Never execute such a conditional schedule with a different value.
            let uses = |condition: &str| {
                condition
                    .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '.'))
                    .any(|word| word == property)
            };
            check_selection(db, &pool, uses)?;
            if steps.iter().any(|step| uses(step.condition))
                || order("FindRelatedProducts")? >= order("RemoveExistingProducts")?
                || installed
                    .iter()
                    .any(|[c, _, _]| c.eq_ignore_ascii_case(own))
            {
                return Err(CONFLICT);
            }
            options.values.insert(property.into(), code.clone());
            previous = Some(Previous {
                code: code.clone(),
                upgrade: upgrade.clone(),
                version: found.clone(),
                migrate: flags & 1 != 0,
            });
        }
    }
    Ok(previous)
}

pub(super) fn replace(
    drive: &str,
    previous: Option<Previous>,
    install: impl FnOnce() -> Result<(), u32>,
) -> Result<(), u32> {
    let Some(previous) = previous else {
        return install();
    };
    let code = previous.code;
    let (dir, data, stored) = super::cached(drive, &code, true)?.ok_or(FAILED)?;
    let PackageSource::Memory(bytes) = data else {
        return Err(CONFLICT);
    };
    let db = msi::compound::decode(&bytes).ok_or(BAD_PACKAGE)?;
    let pool = msi::strings(&db).ok_or(BAD_PACKAGE)?;
    // Enumeration reads metadata from all candidate files. Check the identity
    // again against the actual, receipt-verified package before removing it.
    if super::property(&db, &pool, "UpgradeCode") != Some(previous.upgrade.as_str())
        || super::property(&db, &pool, "ProductVersion") != Some(previous.version.as_str())
    {
        return Err(CONFLICT);
    }
    let mut options = Options::default();
    super::restore_options(&mut options, &stored)?;
    if previous.migrate && (options.get("ADDLOCAL").is_some() || options.get("ADVERTISE").is_some())
    {
        return Err(CONFLICT);
    }
    msi::folders::choose(Some(&stored));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            msi::folders::choose(None);
        }
    }
    let _reset = Reset;
    let options = super::prepare(
        &mut super::Terminal::default(),
        &db,
        options,
        2,
        drive,
        &mut None,
    )?;
    let old = Old {
        drive,
        dir: &dir,
        code: &code,
        stored: &stored,
        source: Input::Memory(&bytes),
    };
    if msi::media::table(&db, &pool).is_some_and(|m| msi::media::external(&m)) {
        let payload = super::external(&db, 2, drive, Some(&dir))?;
        let mut package =
            msi::plan_with(&db, &options, |_| Some(payload.inputs())).ok_or(BAD_PACKAGE)?;
        package
            .files
            .sort_by(|a, b| payload.order(&a.1).cmp(&payload.order(&b.1)));
        old.remove(package, install)
    } else {
        old.remove(msi::plan(&db, &options).ok_or(BAD_PACKAGE)?, install)
    }
}

struct Old<'a> {
    drive: &'a str,
    dir: &'a str,
    code: &'a str,
    stored: &'a str,
    source: Input<'a>,
}

impl Old<'_> {
    fn remove<T: staged::Source>(
        &self,
        mut package: msi::Package<T>,
        install: impl FnOnce() -> Result<(), u32>,
    ) -> Result<(), u32> {
        if !package.code.eq_ignore_ascii_case(self.code)
            || package.directory != self.dir
            || !package.selfreg.is_empty()
            || !package.readonly.is_empty()
            || !package.services.is_empty()
            || !package.script.is_empty()
            || !package.fonts.is_empty()
        {
            return Err(CONFLICT);
        }
        // Recreate the old receipt before computing shared ownership. A
        // pre-redirection install must also undo removal in its original view.
        let mut selected = super::selection(&package)?;
        if !msi::class_receipt::select(&mut selected, &mut package.registry, Some(self.stored)) {
            return Err(CONFLICT);
        }
        msi::folders::choose(None);
        registry::shared_assignments(&mut package.registry);
        staged::apply(
            &package,
            self.drive,
            self.stored,
            self.source,
            Mode::Verify,
            || false,
        )
        .map_err(|_| FAILED)?;
        let mut error = FAILED;
        staged::apply(
            &package,
            self.drive,
            self.stored,
            self.source,
            Mode::Remove,
            || {
                let mut journal = registry::Journal::default();
                let mut update = |v: &registry::Value, remove| super::update_value(v, remove, true);
                if !journal.apply(&package.registry, true, &mut update) {
                    return false;
                }
                if let Err(status) = install() {
                    error = status;
                    journal.undo(&mut update);
                    return false;
                }
                true
            },
        )
        .map_err(|reason| {
            if reason == msi::transaction::ROLLBACK {
                anyos_std::fs::write(2, b"[wxe-msi] previous product rollback incomplete\n");
                return FAILED;
            }
            error
        })
    }
}
