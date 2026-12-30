//! Read-only inspection of a package supplied to the host test.
use super::*;

// Relate a deferred declaration to the last earlier immediate declaration
// using the same Binary key. Neither execution nor a property write is implied.
fn deferred_sources<'a>(
    pool: &[&'a str],
    table: &[u8],
    actions: &Actions,
    steps: &[super::super::sequence::Step<'a>],
) -> Vec<(i16, &'a str, &'a str, i16, &'a str)> {
    let source = |row: usize| {
        let key = word(table, 2 * (2 * actions.len() + row))?;
        pool.get(key).copied().filter(|s| !s.is_empty())
    };
    let mut previous = BTreeMap::new();
    let mut links = Vec::new();
    for group in steps.chunk_by(|a, b| a.order == b.order) {
        if group[0].order <= 0 {
            continue;
        }
        for step in group {
            let Some(&(3137, 0, row)) = actions.get(step.name) else { continue };
            let Some(key) = source(row) else { continue };
            if let Some(&(order, name)) = previous.get(key) {
                links.push((step.order, step.name, key, order, name));
                if links.len() == 128 {
                    return links;
                }
            }
        }
        for step in group {
            let Some(&(kind, 0, row)) = actions.get(step.name) else { continue };
            if super::super::sequence::immediate_dll(kind) && !disabled_dll(actions, step) {
                if let Some(key) = source(row) {
                    previous.insert(key, (step.order, step.name));
                }
            }
        }
    }
    links
}

#[test]
#[ignore = "WXE_TEST_STORAGES_MSI must point to a package"]
fn steps_of_a_package() {
    use std::os::unix::fs::FileExt;
    let file = std::fs::File::open(std::env::var("WXE_TEST_STORAGES_MSI").unwrap()).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    let db = super::super::compound::decode_metadata(size, |at, out: &mut [u8]| file.read_exact_at(out, at as u64).ok()).unwrap();
    let pool = strings(&db).unwrap();
    let mut options = super::super::options::Options::default();
    std::println!("installshield {:?}", super::super::installshield::validate(&db, &pool).is_some());
    std::println!("source {:?}", super::super::properties::reads_source(&db, &pool));
    let table = db.get("!CustomAction").unwrap();
    let actions = index(&db, &pool, table);
    let steps = ordered_steps(&db, &pool);
    std::println!("index {:?}", actions.is_some());
    std::println!("steps {:?}", steps.is_some());
    if let (Some(actions), Some(steps)) = (&actions, &steps) {
        for (order, name, key, earlier, action) in deferred_sources(&pool, table, actions, steps) {
            std::println!("deferred {order} {name} Binary {key:?} earlier {earlier} {action}");
        }
        let cost = steps.iter().find(|s| s.order > 0 && s.name == "CostFinalize");
        let groups = continue_group::orders(&db, &pool, table, actions, steps).unwrap_or_default();
        let mut recognized = Vec::new();
        for group in steps.chunk_by(|a, b| a.order == b.order) {
            if group.len() > 1 && group[0].order > 0 && cost.is_some_and(|c| group[0].order < c.order)
                && module_inputs(&db, &pool, table, actions, group) == Some(true)
            {
                recognized.push(group[0].order);
            }
        }
        // Bound diagnostic output even when every row shares one number.
        let mut shown = 0;
        'groups: for (i, step) in steps.iter().enumerate() {
            if step.order <= 0 {
                continue;
            }
            let peers = steps[i + 1..].iter().take_while(|s| s.order == step.order);
            for other in peers {
                if shown == 128 {
                    std::println!("additional sequence pairs omitted");
                    break 'groups;
                }
                shown += 1;
                let result = if groups.contains(&step.order) {
                    if step.condition.is_empty() && other.condition.is_empty() {
                        "ordered Continue calls"
                    } else {
                        "one inactive DLL on fresh install"
                    }
                } else if recognized.contains(&step.order) {
                    "module inputs"
                } else if disabled_dll(actions, step) || disabled_dll(actions, other) {
                    "disabled"
                } else {
                    match independent(&pool, table, actions, step, other) {
                        Some(true) => "independent",
                        Some(false) => "unresolved",
                        None => "invalid",
                    }
                };
                std::println!("tie {} {} {} {}", step.order, step.name, other.name, result);
            }
        }
    }
    let early = early_for(&db, &options, |_| Some(true));
    std::println!("early {:?}", early);
    // Match run_early's completed prefix. A fallback can return an empty
    // list even if the full live plan rejected an ambiguous action order.
    if let Some(mut done) = early {
        let cost = match done.last() {
            Some(last) => cost_prefix(&db, last, |_| Some(true)),
            None => Some(Vec::new()),
        };
        std::println!("cost {:?}", cost);
        if let Some(cost) = cost {
            options.cost_action = cost.last().map(|name| std::string::String::from(*name));
            done.extend(cost);
            std::println!("whole {:?}", live_steps(&db, &options, &done, &|_| Some(true), true));
            std::println!("late {:?}", before_files(&db, &options, &done, |_| Some(true)));
        }
    }
    std::println!("after {:?}", after_commit(&db));
    for step in steps.unwrap_or_default() {
        std::println!("{} {} {:?} first={:?} given={:?}", step.order, step.name, step.condition,
            super::super::sequence::first_condition(&db, &pool, step.condition),
            super::super::sequence::given_condition(&db, &pool, &options, step.condition));
    }
}

#[test]
fn deferred_sources_require_an_earlier_position_and_same_key() {
    let names = &["First", "Prepare", "Disabled", "Peer", "Apply", "Other", "Commit"];
    let db = tests::sample(&[
        ("CustomAction", &[
            names, &["#1", "#65", "#321", "#1", "#3137", "#3137", "#3649"],
            &["Lib", "Lib", "Lib", "Lib", "Lib", "lib", "Lib"],
            &["A", "B", "C", "D", "E", "F", "G"], &[""; 14],
        ]),
        ("InstallExecuteSequence", &[
            names, &["", "", "0", "", "", "", ""],
            &["#1", "#2", "#3", "#4", "#4", "#5", "#6"],
        ]),
    ]);
    let pool = strings(&db).unwrap();
    let table = db.get("!CustomAction").unwrap();
    let actions = index(&db, &pool, table).unwrap();
    let steps = ordered_steps(&db, &pool).unwrap();
    assert_eq!(deferred_sources(&pool, table, &actions, &steps),
               [(4, "Apply", "Lib", 2, "Prepare")]);
}
