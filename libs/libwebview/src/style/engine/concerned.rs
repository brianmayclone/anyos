// SPDX-License-Identifier: MIT
// Which elements the change of another one can concern.

/// Where the subject of a selector stands, seen from an element that one of
/// the parts further left matches.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Path {
    /// It is this element.
    Itself,
    /// A sibling behind it.
    Beside,
    /// A child.
    Child,
    /// Anywhere below it.
    Below,
    /// Below a sibling behind it.
    BelowBeside,
}

const BESIDE: u8 = 1;
const CHILD: u8 = 2;
const BELOW: u8 = 4;
const BELOW_BESIDE: u8 = 8;
const ANYWHERE: u8 = BESIDE | CHILD | BELOW | BELOW_BESIDE;

impl Path {
    /// For the part on the left of a combinator.
    fn sibling(self) -> Self {
        match self {
            Path::Itself | Path::Beside => Path::Beside,
            Path::Child | Path::Below | Path::BelowBeside => Path::BelowBeside,
        }
    }

    fn child(self) -> Self {
        match self {
            Path::Itself | Path::Beside => Path::Child,
            _ => Path::Below,
        }
    }

    /// What another name of the element concerns besides itself.
    fn of_name(self) -> u8 {
        match self {
            Path::Itself => 0,
            Path::Beside => BESIDE,
            Path::Child => CHILD,
            Path::Below => BELOW,
            Path::BelowBeside => BELOW_BESIDE,
        }
    }

    /// The same for another place among the siblings. That changes what holds
    /// for all siblings behind as well.
    fn of_place(self) -> u8 {
        match self {
            Path::Itself | Path::Beside => BESIDE,
            Path::Child => CHILD | BELOW_BESIDE,
            Path::Below => BELOW | BELOW_BESIDE,
            Path::BelowBeside => BELOW_BESIDE,
        }
    }
}

/// Which elements a change elsewhere can concern, named by the key their
/// selectors require. The key 0 stands for any element.
#[derive(Clone, Default)]
struct Invalidation {
    /// Class, ID or attribute of an element with the key of another element
    /// and where that one stands.
    tokens: Vec<(u64, u64, u8)>,
    /// Selectors that look into the `class` attribute, with the same.
    class_tests: Vec<(crate::css::AttrSelector, u64, u8)>,
    /// Elements whose selectors count or follow siblings.
    structure: Vec<(u64, u8)>,
    /// What an element needs to take part in the answer of a `:has()`.
    within: Vec<u64>,
}

impl Invalidation {
    fn collect(&mut self, selector: &Selector) {
        let slotted = |leaf: &&SimpleSelector| {
            leaf.pseudo_classes.iter().any(describes_other)
        };
        let leaf = leaf_simple(selector).filter(|leaf| !slotted(leaf)).and_then(required_key).unwrap_or(0);
        let known = self.within.len();
        self.walk(selector, Path::Itself, leaf);
        if is_distant(selector) && (looks_inside(selector) || !asks_forms(selector) && anchors_of(selector, &mut Vec::new())) {
            // The `inner_index` and the anchors know better where to look.
            self.within.truncate(known);
        }
    }

    fn walk(&mut self, selector: &Selector, path: Path, leaf: u64) {
        match selector {
            Selector::Universal => {}
            Selector::Simple(part) => self.compound(part, path, leaf),
            Selector::Descendant(rest, part) => {
                self.walk(rest, Path::Below, leaf);
                self.compound(part, path, leaf);
            }
            Selector::Child(rest, part) => {
                self.walk(rest, path.child(), leaf);
                self.compound(part, path, leaf);
            }
            Selector::AdjacentSibling(rest, part) | Selector::GeneralSibling(rest, part) => {
                self.structure.push((leaf, path.of_place()));
                self.walk(rest, path.sibling(), leaf);
                self.compound(part, path, leaf);
            }
        }
    }

    fn compound(&mut self, part: &SimpleSelector, path: Path, leaf: u64) {
        // What stands next to `::slotted()` describes the slot. Its contents
        // are elsewhere in the tree.
        let slot = part.pseudo_classes.iter().any(describes_other);
        let place = if slot { ANYWHERE } else { path.of_place() };
        let name = if slot { ANYWHERE } else { path.of_name() };
        if name != 0 {
            self.tokens.extend(part.id.iter().map(|id| (mix_text(BY_ID, id), leaf, name)));
            self.tokens.extend(part.classes.iter().map(|class| (mix_text(BY_CLASS, class), leaf, name)));
            for attr in &part.attrs {
                if attr.op == AttrOp::Exists {
                    self.tokens.push((mix_folded(BY_PRESENCE, &attr.name), leaf, name));
                } else if attr.name.eq_ignore_ascii_case("class") {
                    self.class_tests.push((attr.clone(), leaf, name));
                } else {
                    self.tokens.push((mix_folded(BY_ATTRIBUTE, &attr.name), leaf, name));
                }
            }
        }
        for class in &part.pseudo_classes {
            match class {
                PseudoClass::Link | PseudoClass::Defined if name != 0 => {
                    let attribute = if matches!(class, PseudoClass::Link) { "href" } else { "\0defined" };
                    self.tokens.push((mix_folded(BY_PRESENCE, attribute), leaf, name));
                }
                PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
                    let path = if slot { Path::Below } else { path };
                    list.iter().for_each(|inner| self.walk(inner, path, leaf));
                }
                // Between a host and its tree stands the shadow root.
                PseudoClass::HostMatches(list) => {
                    let path = if path == Path::Itself && !slot { path } else { Path::Below };
                    list.iter().for_each(|inner| self.walk(inner, path, leaf));
                }
                PseudoClass::Slotted(list) => list.iter().for_each(|inner| self.walk(inner, path, leaf)),
                PseudoClass::Part(_) => self.tokens.push((mix_folded(BY_ATTRIBUTE, "exportparts"), leaf, ANYWHERE)),
                PseudoClass::FirstChild | PseudoClass::LastChild | PseudoClass::Nth(_) | PseudoClass::OnlyChild
                | PseudoClass::OnlyOfType | PseudoClass::FirstOfType | PseudoClass::LastOfType | PseudoClass::Empty => {
                    self.structure.push((leaf, place));
                }
                PseudoClass::Has(list) => {
                    list.iter().flatten().for_each(|(_, step)| step_names(step, &mut self.within));
                }
                // Form states are looked up in every pass. All others follow
                // from attributes that concern the whole subtree.
                _ => {}
            }
        }
    }

    fn finish(&mut self) {
        self.tokens.sort_unstable();
        self.tokens.dedup();
        self.structure.sort_unstable();
        self.structure.dedup();
        self.within.sort_unstable();
        self.within.dedup();
    }

    /// The keys of the elements at `place` that another one concerns whose
    /// names were these before and are those now.
    fn renamed(&self, old: &Tokens, new: &Tokens, place: u8) -> Vec<u64> {
        let gone = old.names.iter().filter(|token| new.names.binary_search(token).is_err());
        let came = new.names.iter().filter(|token| old.names.binary_search(token).is_err());
        let mut keys: Vec<u64> = gone.chain(came).flat_map(|token| self.concerned(token.0, place)).collect();
        if old.class != new.class {
            let (old, new) = (old.class.as_deref(), new.class.as_deref());
            keys.extend(self.class_tests.iter()
                .filter(|(test, _, at)| at & place != 0 && attribute_matches(test, old) != attribute_matches(test, new))
                .map(|entry| entry.1));
        }
        keys
    }

    /// The keys of the elements at `place` that a token of another one concerns.
    fn concerned(&self, token: u64, place: u8) -> impl Iterator<Item = u64> + '_ {
        let first = self.tokens.partition_point(|entry| entry.0 < token);
        self.tokens[first..].iter().take_while(move |entry| entry.0 == token)
            .filter(move |entry| entry.2 & place != 0).map(|entry| entry.1)
    }

    /// The keys of the elements at `place` for which it matters where another
    /// one stands among its siblings.
    fn counting(&self, place: u8) -> impl Iterator<Item = u64> + '_ {
        self.structure.iter().filter(move |entry| entry.1 & place != 0).map(|entry| entry.0)
    }
}
