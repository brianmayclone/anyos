//! Which script of a document may run next (HTML, 8.1.4 and 13.2.7).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

/// The modules of a document by address. `None` is still loading, the others
/// know what they import statically. A failed module imports nothing.
#[derive(Default)]
pub(crate) struct ModuleGraph(BTreeMap<String, Option<Vec<String>>>);

impl ModuleGraph {
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// Note a request. Returns false if the module is known already.
    pub(crate) fn request(&mut self, address: &str) -> bool {
        if self.0.contains_key(address) {
            return false;
        }
        self.0.insert(address.into(), None);
        true
    }

    pub(crate) fn arrived(&mut self, address: &str, imports: Vec<String>) {
        self.0.insert(address.into(), Some(imports));
    }

    pub(crate) fn loading(&self) -> usize {
        self.0.values().filter(|module| module.is_none()).count()
    }

    /// Whether everything the module imports statically has arrived.
    /// Preloaded modules and targets of `import()` do not hold it back.
    fn complete(&self, root: &str) -> bool {
        let mut seen = BTreeSet::new();
        let mut open = alloc::vec![root];
        while let Some(address) = open.pop() {
            match self.0.get(address) {
                Some(None) => return false,
                Some(Some(imports)) if seen.insert(address) => open.extend(imports.iter().map(String::as_str)),
                _ => {}
            }
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Slot<'a> {
    /// Async, or already executed.
    Skip,
    Loading,
    Classic,
    Module(&'a str),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Next {
    Run(usize),
    Wait,
    Finished,
}

/// Parser-blocking scripts come first, then deferred ones and modules, each
/// group in document order. `deferred` tells the group of a loading script.
pub(crate) fn next<'a>(slots: impl Iterator<Item = (Slot<'a>, bool)> + Clone, graph: &ModuleGraph) -> Next {
    for group in [false, true] {
        for (index, (slot, deferred)) in slots.clone().enumerate() {
            if deferred != group {
                continue;
            }
            match slot {
                Slot::Skip => {}
                Slot::Module(address) if !graph.complete(address) => return Next::Wait,
                Slot::Loading => return Next::Wait,
                _ => return Next::Run(index),
            }
        }
    }
    Next::Finished
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_waits_only_for_what_it_needs() {
        let mut graph = ModuleGraph::default();
        for name in ["app", "part", "preloaded"] {
            assert!(graph.request(name));
        }
        assert!(!graph.request("app"));
        let slots = [(Slot::Module("app"), true), (Slot::Classic, false), (Slot::Skip, false)];
        assert_eq!(next(slots.into_iter(), &graph), Next::Run(1));
        let slots = [(Slot::Module("app"), true), (Slot::Skip, false), (Slot::Classic, true)];
        assert_eq!(next(slots.into_iter(), &graph), Next::Wait);
        graph.arrived("app", alloc::vec!["part".into()]);
        assert_eq!(next(slots.into_iter(), &graph), Next::Wait);
        graph.arrived("part", alloc::vec!["app".into()]);
        assert_eq!(next(slots.into_iter(), &graph), Next::Run(0));
        assert_eq!(graph.loading(), 1);
        assert_eq!(next([(Slot::Loading, false), (Slot::Classic, false)].into_iter(), &graph), Next::Wait);
        assert_eq!(next([(Slot::Skip, true)].into_iter(), &graph), Next::Finished);
    }
}
