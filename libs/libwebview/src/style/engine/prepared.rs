// Rule index — O(1) lookup by tag / ID / class
// ---------------------------------------------------------------------------

type Specificity = (u32, u32, u32);
type RuleMatch = (Specificity, usize);

const NORMAL: u8 = 1;
const IMPORTANT: u8 = 2;
const CUSTOM_NORMAL: u8 = 4;
const CUSTOM_IMPORTANT: u8 = 8;
/// Values that other declarations of the same element refer to.
const BASIS_NORMAL: u8 = 16;
const BASIS_IMPORTANT: u8 = 32;
/// Values in line heights or widths of letters.
const LINES: u8 = 64;
/// A value refers to the layers below.
const REVERTS: u8 = 128;

/// Relative lengths need the final font size, logical sizes the final axes
/// and light-dark() the final color scheme.
fn is_basis(property: &Property) -> bool {
    matches!(property, Property::FontSize | Property::FontFamily | Property::WritingMode | Property::ColorScheme | Property::Font)
}

/// A selector list can match different targets with different specificities.
/// Index each branch once instead of rescanning the list for every candidate.
#[derive(Clone, Copy)]
struct IndexedSelector {
    rule: usize,
    branch: usize,
    specificity: Specificity,
    sets_content: bool,
    phases: u8,
    /// What the element and those around it must have, see `Needs`.
    needs: Needs,
    /// Asks for `:root`.
    root: bool,
}

/// Names without which a selector cannot match. Most candidates fail here,
/// without a look at the selector itself.
#[derive(Clone, Copy, Default)]
struct Needs {
    /// One bit for each name of the element.
    own: u64,
    /// Places of names of its ancestors in `Names`, 0 for none.
    above: [u16; 4],
}

/// The names of all ancestors of an element, as a Bloom filter.
#[derive(Clone)]
struct Names([u64; 64]);

impl Names {
    fn place(key: u64) -> u16 {
        (key as u16 & 0xfff).max(1)
    }

    fn insert(&mut self, key: u64) {
        let place = Self::place(key) as usize;
        self.0[place / 64] |= 1 << (place % 64);
    }

    fn may_have(&self, places: &[u16; 4]) -> bool {
        places.iter().all(|&place| place == 0 || self.0[place as usize / 64] >> (place % 64) & 1 != 0)
    }
}

/// Whether the rest of the compound describes another element, the slot or
/// the host around the one that is styled.
fn describes_other(class: &PseudoClass) -> bool {
    matches!(class, PseudoClass::Slotted(_) | PseudoClass::Part(_))
}

fn own_bit(key: u64) -> u64 {
    1 << (key >> 12 & 63)
}

/// Tag, ID and classes of a compound, named as in `element_keys`.
fn compound_keys(part: &SimpleSelector) -> impl Iterator<Item = u64> + '_ {
    part.id.iter().map(|id| mix_text(BY_ID, id))
        .chain(part.classes.iter().map(|class| mix_text(BY_CLASS, class)))
        .chain(part.tag.map(|tag| mix(BY_TAG, tag as u64)))
}

impl Needs {
    fn of(selector: &Selector) -> Self {
        // `:host` and `::slotted()` leave the tree of the element.
        fn leaves_tree(part: &SimpleSelector) -> bool {
            part.pseudo_classes.iter().any(|class| matches!(class,
                PseudoClass::Host | PseudoClass::HostMatches(_) | PseudoClass::Slotted(_) | PseudoClass::Part(_)))
        }
        let mut needs = Self::default();
        let mut rest = selector;
        let mut subject = true;
        let mut ancestor = true;
        let mut used = 0;
        loop {
            let (part, left) = match rest {
                Selector::Universal => return needs,
                Selector::Simple(part) => (part, None),
                Selector::Descendant(left, part) | Selector::Child(left, part) => (part, Some((left, true))),
                Selector::AdjacentSibling(left, part) | Selector::GeneralSibling(left, part) => (part, Some((left, false))),
            };
            if leaves_tree(part) {
                return if subject { Self::default() } else { needs };
            }
            if subject {
                needs.own = compound_keys(part).fold(0, |bits, key| bits | own_bit(key));
            } else if ancestor {
                for key in compound_keys(part) {
                    if used < needs.above.len() {
                        needs.above[used] = Names::place(key);
                        used += 1;
                    }
                }
            }
            let Some((left, above)) = left else { return needs };
            // Ancestors of a sibling are ancestors of the element as well.
            (rest, ancestor, subject) = (left, above, false);
        }
    }
}

/// Whether the result can change without a change to the element, its
/// ancestors or their preceding siblings, see `StyleReuse`.
fn is_distant(selector: &Selector) -> bool {
    fn simple(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().any(|class| match class {
            PseudoClass::Has(_)
            | PseudoClass::Valid
            | PseudoClass::Invalid
            | PseudoClass::Default
            | PseudoClass::Indeterminate => true,
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list)
                | PseudoClass::HostMatches(list) | PseudoClass::Slotted(list) => {
                list.iter().any(is_distant)
            }
            _ => false,
        })
    }
    match selector {
        Selector::Universal => false,
        Selector::Simple(part) => simple(part),
        Selector::Descendant(left, part)
        | Selector::Child(left, part)
        | Selector::AdjacentSibling(left, part)
        | Selector::GeneralSibling(left, part) => simple(part) || is_distant(left),
    }
}

/// Whether more decides than the names and attributes of the element and its
/// ancestors: siblings, positions, contents or a state.
fn asks_beyond(selector: &Selector) -> bool {
    fn simple(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().any(|class| match class {
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => list.iter().any(asks_beyond),
            PseudoClass::Link | PseudoClass::Root => false,
            _ => true,
        })
    }
    match selector {
        Selector::Universal => false,
        Selector::Simple(part) => simple(part),
        Selector::Descendant(left, part) | Selector::Child(left, part) => simple(part) || asks_beyond(left),
        Selector::AdjacentSibling(..) | Selector::GeneralSibling(..) => true,
    }
}

/// Whether generated content can show an attribute through this value.
fn shows_attribute(decl: &Declaration) -> bool {
    matches!(decl.property, Property::Content | Property::CustomProperty(_))
        && custom_property_value_to_string(&decl.value).is_some_and(|text| text.to_ascii_lowercase().contains("attr("))
}

/// Whether the state of a form decides, which more than attributes tell.
fn asks_forms(selector: &Selector) -> bool {
    fn simple(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().any(|class| match class {
            PseudoClass::Has(list) => list.iter().flatten().any(|(_, step)| simple(step)),
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list)
                | PseudoClass::HostMatches(list) | PseudoClass::Slotted(list) => list.iter().any(asks_forms),
            other => is_form_state(other),
        })
    }
    match selector {
        Selector::Universal => false,
        Selector::Simple(part) => simple(part),
        Selector::Descendant(left, part)
        | Selector::Child(left, part)
        | Selector::AdjacentSibling(left, part)
        | Selector::GeneralSibling(left, part) => simple(part) || asks_forms(left),
    }
}

fn is_form_state(class: &PseudoClass) -> bool {
    matches!(class, PseudoClass::Valid | PseudoClass::Invalid | PseudoClass::Default | PseudoClass::Indeterminate)
}

/// Stands for elements that are new or have another place among the others.
const ANY_PLACE: u64 = 1;

/// What must happen to an element before it can answer one step of a `:has()`
/// differently: the names of which it has one, or 0 for anything at all.
fn step_names(step: &SimpleSelector, names: &mut Vec<u64>) {
    /// Other elements decide as well, or states that no name tells.
    fn open(part: &SimpleSelector) -> bool {
        part.pseudo_classes.iter().any(|class| match class {
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
                list.iter().any(|inner| !matches!(inner, Selector::Simple(part) if !open(part)))
            }
            PseudoClass::HostMatches(_) | PseudoClass::Host | PseudoClass::Slotted(_) | PseudoClass::Part(_)
                | PseudoClass::Has(_) => true,
            _ => false,
        })
    }
    /// Names of which every matching element has one.
    fn required(part: &SimpleSelector) -> Option<Vec<u64>> {
        part.id.as_ref().map(|id| mix_text(BY_ID, id))
            .or_else(|| part.classes.first().map(|class| mix_text(BY_CLASS, class)))
            .or_else(|| part.attrs.first().map(|attr| mix_folded(BY_ATTRIBUTE, &attr.name)))
            .or_else(|| part.tag.map(|tag| mix(BY_TAG, tag as u64)))
            .map(|name| vec![name])
            .or_else(|| part.pseudo_classes.iter().find_map(|class| match class {
                PseudoClass::Is(list) | PseudoClass::Where(list) => list.iter()
                    .map(|inner| if let Selector::Simple(part) = inner { required(part) } else { None })
                    .collect::<Option<Vec<_>>>()
                    .map(|names| names.concat()),
                _ => None,
            }))
    }
    /// Attributes and elements that decide about a state, also those of other
    /// elements. False if there is more to it.
    fn state_names(class: &PseudoClass, names: &mut Vec<u64>) -> bool {
        let attributes: &[&str] = match class {
            PseudoClass::Checked => {
                names.extend([Tag::Option, Tag::Optgroup, Tag::Select].map(|tag| mix(BY_TAG, tag as u64)));
                &["checked"]
            }
            PseudoClass::Disabled | PseudoClass::Enabled => &["disabled"],
            PseudoClass::Link => &["href"],
            // Never matches, so no change can matter.
            PseudoClass::Visited => &[],
            PseudoClass::Required | PseudoClass::Optional => &["required"],
            PseudoClass::ReadOnly | PseudoClass::ReadWrite => &["readonly", "disabled", "contenteditable", "type"],
            PseudoClass::PlaceholderShown => &["placeholder"],
            PseudoClass::Modal => &["open"],
            PseudoClass::PopoverOpen => &[crate::dom::POPOVER],
            PseudoClass::Defined => &[crate::dom::DEFINED],
            // Selectors with these belong to the `forms_index`.
            other if is_form_state(other) => &[],
            PseudoClass::Unsupported => &[],
            _ => return false,
        };
        names.extend(attributes.iter().map(|name| mix_folded(BY_ATTRIBUTE, name)));
        true
    }
    /// Every name that takes part, false if that is not all.
    fn mentioned(part: &SimpleSelector, names: &mut Vec<u64>) -> bool {
        names.extend(part.id.iter().map(|id| mix_text(BY_ID, id)));
        names.extend(part.classes.iter().map(|class| mix_text(BY_CLASS, class)));
        names.extend(part.attrs.iter().map(|attr| mix_folded(BY_ATTRIBUTE, &attr.name)));
        part.pseudo_classes.iter().all(|class| match class {
            PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => list.iter()
                .all(|inner| matches!(inner, Selector::Simple(part) if mentioned(part, names))),
            // A pass with other states starts over.
            PseudoClass::Hover | PseudoClass::Active | PseudoClass::Focus | PseudoClass::FocusVisible
            | PseudoClass::FocusWithin | PseudoClass::FirstChild | PseudoClass::LastChild | PseudoClass::Nth(_)
            | PseudoClass::OnlyChild | PseudoClass::OnlyOfType | PseudoClass::FirstOfType | PseudoClass::LastOfType
            | PseudoClass::Empty | PseudoClass::Root => true,
            other => state_names(other, names),
        })
    }
    if open(step) {
        names.push(0);
    } else if let Some(required) = required(step) {
        names.extend(required);
    } else {
        names.push(ANY_PLACE);
        if !mentioned(step, names) {
            names.push(0);
        }
    }
}

/// Everything about an element that `required_key` can ask for.
fn element_keys(tag: Tag, attrs: &[crate::dom::Attr], keys: &mut Vec<u64>) {
    keys.clear();
    keys.push(mix(BY_TAG, tag as u64));
    for attr in attrs {
        if attr.name.eq_ignore_ascii_case("id") {
            keys.push(mix_text(BY_ID, &attr.value));
        } else if attr.name.eq_ignore_ascii_case("class") {
            keys.extend(attr.value.split_ascii_whitespace().map(|class| mix_text(BY_CLASS, class)));
        }
        keys.push(mix_folded(BY_ATTRIBUTE, &attr.name));
        keys.push(mix_folded(mix_folded(BY_VALUE, &attr.name), &attr.value));
    }
}

/// The selectors by what an element needs at least to match them.
#[derive(Clone, Default)]
struct RuleIndex {
    selectors: Vec<IndexedSelector>,
    /// Hash of the required tag, ID, class or attribute with the selector,
    /// in order. Different names with one hash only cost a comparison.
    keyed: Vec<(u64, u32)>,
    /// Where each group of hashes with equal upper bits starts in `keyed`.
    starts: Vec<u32>,
    /// Rules of shadow trees for their host and the contents of their slots.
    outside: Vec<usize>,
    /// Selectors with `::part()`, which only concern elements that are one.
    parts: Vec<usize>,
    /// Rules without a required key (universal or pseudo-class only).
    wildcard: Vec<usize>,
}

const GROUP_BITS: u32 = 11;
const BY_TAG: u64 = 1;
const BY_ID: u64 = 2;
const BY_CLASS: u64 = 3;
const BY_ATTRIBUTE: u64 = 4;
const BY_VALUE: u64 = 5;
const BY_PRESENCE: u64 = 6;

/// Attribute names, and the values compared here, ignore the case.
fn mix_folded(mut hash: u64, text: &str) -> u64 {
    for chunk in text.as_bytes().chunks(8) {
        let mut word = [0u8; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        word.make_ascii_lowercase();
        hash = mix(hash, u64::from_le_bytes(word));
    }
    mix(hash, text.len() as u64)
}

/// Which attributes can affect the computed style of *some* element through a
/// selector, derived once from the active stylesheets.  Lets a DOM attribute
/// mutation skip the full restyle when no selector keys on that attribute
/// (the common case for framework-driven `data-*` / `aria-*` toggles that are
/// not referenced by any CSS rule).
#[derive(Clone, Default)]
pub struct AttrRecalcFeatures {
    /// Lowercased attribute names referenced by `[attr...]` selectors anywhere
    /// (author + UA sheets), including inside `:is()/:where()/:not()/:has()`.
    attr_names: BTreeSet<String>,
    /// The tests of the style attribute. Scripts set it all the time, while
    /// these rarely look for more than one word in it.
    style_tests: Vec<crate::css::AttrSelector>,
    /// Any `.class` selector (or `[class...]`) exists.
    uses_class: bool,
    /// Any `#id` selector (or `[id...]`) exists.
    uses_id: bool,
    needs_positions: bool,
    needs_chain: bool,
    /// How far selectors count siblings from the end, and those of one type.
    /// :last-child always takes part.
    reverse: u64,
    reverse_of_type: u64,
    /// What `:has()` looks for at any depth, by `required_key`.
    within: Vec<u64>,
}

impl AttrRecalcFeatures {
    fn extend(&mut self, other: &Self) {
        for name in &other.attr_names {
            if !self.attr_names.contains(name) {
                self.attr_names.insert(name.clone());
            }
        }
        self.style_tests.extend_from_slice(&other.style_tests);
        self.uses_class |= other.uses_class;
        self.uses_id |= other.uses_id;
        self.needs_positions |= other.needs_positions;
        self.needs_chain |= other.needs_chain;
        self.reverse = self.reverse.max(other.reverse);
        self.reverse_of_type = self.reverse_of_type.max(other.reverse_of_type);
        self.within.extend_from_slice(&other.within);
    }

    fn collect_selector(&mut self, sel: &Selector) {
        self.needs_positions |= matches!(
            sel,
            Selector::AdjacentSibling(..) | Selector::GeneralSibling(..)
        );
        self.needs_chain |= matches!(sel, Selector::Descendant(..) | Selector::GeneralSibling(..));
        match sel {
            Selector::Simple(s) => self.collect_simple(s),
            Selector::Descendant(rest, leaf)
            | Selector::Child(rest, leaf)
            | Selector::AdjacentSibling(rest, leaf)
            | Selector::GeneralSibling(rest, leaf) => {
                self.collect_selector(rest);
                self.collect_simple(leaf);
            }
            Selector::Universal => {}
        }
    }

    fn collect_simple(&mut self, s: &SimpleSelector) {
        if !s.classes.is_empty() {
            self.uses_class = true;
        }
        if s.id.is_some() {
            self.uses_id = true;
        }
        for a in &s.attrs {
            // Component libraries repeat a few names in thousands of rules.
            if self.attr_names.contains(&a.name) && !matches!(a.name.as_str(), "class" | "id" | "style") {
                continue;
            }
            let name = a.name.to_ascii_lowercase();
            match name.as_str() {
                "class" => self.uses_class = true,
                "id" => self.uses_id = true,
                "style" => self.style_tests.push(a.clone()),
                _ => {}
            }
            self.attr_names.insert(name);
        }
        // Functional pseudo-classes embed further selectors that may key on
        // attributes / classes / ids of the subject element.
        for pc in &s.pseudo_classes {
            match pc {
                PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list)
                | PseudoClass::HostMatches(list) | PseudoClass::Slotted(list) => {
                    for inner in list {
                        self.collect_selector(inner);
                    }
                }
                PseudoClass::Part(_) => {
                    self.attr_names.extend(["part", "exportparts"].map(String::from));
                }
                PseudoClass::Has(list) => {
                    self.within.extend(list.iter().filter_map(|chain| inside_key(chain)));
                    for (_, step) in list.iter().flatten() {
                        self.collect_simple(step);
                    }
                }
                PseudoClass::Nth(nth) => {
                    self.needs_positions |= !nth.of_type;
                    if nth.from_end {
                        let reach = if nth.of_type { &mut self.reverse_of_type } else { &mut self.reverse };
                        *reach = nth.horizon().max(*reach);
                    }
                }
                PseudoClass::LastOfType | PseudoClass::OnlyOfType => {
                    self.reverse_of_type = self.reverse_of_type.max(1);
                }
                _ => {}
            }
        }
    }

    /// Whether changing the given (lowercased) attribute can change which
    /// selectors match — and therefore the computed style — of any element.
    fn selector_keys_on(&self, name_lower: &str) -> bool {
        match name_lower {
            "class" => self.uses_class,
            "id" => self.uses_id,
            other => self.attr_names.contains(other),
        }
    }
}

/// Sets of custom properties are kept as 64 bits. Different names may share
/// one, which only costs an unnecessary update.
fn variable_bit(name: &str) -> u64 {
    1 << (mix_text(0x7a, name) >> 58)
}

fn references(value: &CssValue) -> u64 {
    let text;
    let mut rest = match value {
        CssValue::Keyword(value) | CssValue::ViewportMath(value) => value.as_str(),
        CssValue::Var(..) => {
            text = custom_property_value_to_string(value).unwrap_or_default();
            &text
        }
        _ => return 0,
    };
    let mut bits = 0;
    if !rest.as_bytes().contains(&b'(') {
        return 0;
    }
    while let Some(start) = rest.find("var(") {
        rest = &rest[start + 4..];
        let end = rest.find([',', ')']).unwrap_or(rest.len());
        bits |= variable_bit(rest[..end].trim());
    }
    bits
}

fn references_of(declarations: &[Declaration]) -> u64 {
    declarations.iter().fold(0, |bits, decl| bits | references(&decl.value))
}

fn definition(decl: &Declaration) -> Option<(u64, u64)> {
    let Property::CustomProperty(name) = &decl.property else { return None };
    Some((variable_bit(name), references(&decl.value))).filter(|(_, bits)| *bits != 0)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RuleOwner {
    UserAgent,
    Author(Option<usize>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuleScope {
    UserAgent,
    Document,
    Shadow(usize),
    Inactive,
}

/// The rules one sheet contributes, from `start` on.
#[derive(Clone)]
struct SheetRun {
    start: usize,
    owner: RuleOwner,
    parts: alloc::sync::Arc<SheetParts>,
}

/// What the style sheets of a page decide about the elements of a drawing.
pub(crate) const SVG_PAINTS: [Property; 5 + crate::css::SVG_LOOKS.len()] = [
    Property::SvgFill, Property::SvgStroke, Property::Display, Property::Visibility, Property::Opacity,
    Property::SvgLook(0), Property::SvgLook(1), Property::SvgLook(2), Property::SvgLook(3), Property::SvgLook(4),
    Property::SvgLook(5), Property::SvgLook(6), Property::SvgLook(7), Property::SvgLook(8), Property::SvgLook(9),
    Property::SvgLook(10),
];
type SvgPaints<'a> = [Option<&'a Declaration>; SVG_PAINTS.len()];

#[derive(Clone)]
pub struct PreparedStylesheets {
    has_utility_css: bool,
    pub(crate) has_svg_paint: bool,
    /// Owners of applied top-level sheets. Imported rules belong to their
    /// containing sheet and must not extend document.styleSheets.
    pub(crate) sheet_owners: Vec<usize>,
    /// Those of them that scripts may read, with their text.
    pub(crate) sheet_texts: Vec<(usize, Arc<str>)>,
    rules: Vec<(Rule, usize)>,
    rule_owners: Vec<RuleOwner>,
    /// The applied sheets in the order of their rules.
    runs: Vec<SheetRun>,
    /// The last registration of each custom property, by name.
    registered: Vec<crate::css::PropertyRule>,
    /// Names of the cascade layers, lowest first.
    layer_order: Vec<String>,
    /// The custom properties each rule refers to.
    rule_references: Vec<u64>,
    /// Names of custom properties with those that their values refer to.
    definitions: Vec<(u64, u64)>,
    rule_index: RuleIndex,
    pseudo_index: Option<alloc::boxed::Box<RuleIndex>>,
    distant_index: RuleIndex,
    /// Those that only look inside or beside the element, see `looks_inside`.
    inner_index: RuleIndex,
    inner_beside: bool,
    anchors: Anchors,
    /// Selectors that ask for the state of a form.
    forms_index: RuleIndex,
    /// See `asks_beyond`.
    beyond_index: RuleIndex,
    /// Generated content shows attributes.
    shows_attributes: bool,
    /// The rules that paint an inline SVG, and those that hide parts of it.
    paint_index: RuleIndex,
    hide_index: RuleIndex,
    layer_count: usize,
    invalidation: Invalidation,
    attr_features: AttrRecalcFeatures,
}

/// What follows from the applied rules of one sheet, no matter where it is
/// used. Components bring the same sheet for each of their instances, and
/// most sheets are still there when the next one arrives.
struct SheetParts {
    rules: Vec<Rule>,
    main: RuleIndex,
    pseudo: RuleIndex,
    distant: RuleIndex,
    inner: RuleIndex,
    inner_beside: bool,
    anchors: Anchors,
    forms: RuleIndex,
    beyond: RuleIndex,
    shows_attributes: bool,
    paint: RuleIndex,
    hide: RuleIndex,
    /// Some rule generates content or styles a first letter.
    generates: bool,
    has_svg_paint: bool,
    has_utility_css: bool,
    references: Vec<u64>,
    definitions: Vec<(u64, u64)>,
    attr_features: AttrRecalcFeatures,
    invalidation: Invalidation,
}

/// Address of the first rule, extent, and which media blocks apply.
type SheetKey = (usize, usize, usize, bool, u64);

/// Parts of the sheets of the previous preparation. They own their rules, so
/// that an address cannot come to stand for another sheet.
#[derive(Clone, Default)]
pub struct SheetCache(BTreeMap<SheetKey, alloc::sync::Arc<SheetParts>>);

impl SheetParts {
    fn new(sheet: &Stylesheet, applies: &[bool]) -> Self {
        // Apply matching media blocks where they occurred. Appending them
        // after the sheet would override later rules of equal specificity.
        let mut rules = Vec::with_capacity(sheet.rules.len());
        let mut cursor = 0;
        for (media, applies) in sheet.media_rules.iter().zip(applies) {
            let at = media.insert_at.clamp(cursor, sheet.rules.len());
            rules.extend_from_slice(&sheet.rules[cursor..at]);
            cursor = at;
            if *applies {
                rules.extend_from_slice(&media.rules);
            }
        }
        rules.extend_from_slice(&sheet.rules[cursor..]);

        let mut parts = Self {
            main: RuleIndex::default(),
            pseudo: RuleIndex::default(),
            distant: RuleIndex::default(),
            inner: RuleIndex::default(),
            inner_beside: false,
            anchors: Anchors::default(),
            forms: RuleIndex::default(),
            beyond: RuleIndex::default(),
            shows_attributes: rules.iter().flat_map(|rule| rule.declarations.iter()).any(shows_attribute),
            paint: RuleIndex::default(),
            hide: RuleIndex::default(),
            generates: false,
            has_svg_paint: false,
            has_utility_css: has_utility_css(sheet),
            references: rules.iter().map(|rule| references_of(&rule.declarations)).collect(),
            definitions: rules.iter().flat_map(|rule| rule.declarations.iter()).filter_map(definition).collect(),
            attr_features: AttrRecalcFeatures::default(),
            invalidation: Invalidation::default(),
            rules: Vec::new(),
        };
        for (at, rule) in rules.iter().enumerate() {
            let plain = |selector: &Selector| selector.pseudo_element().is_none();
            parts.main.add(at, rule, plain);
            parts.pseudo.add(at, rule, |selector| !plain(selector));
            parts.distant.add(at, rule, |selector| is_distant(selector) && !asks_forms(selector) && !looks_inside(selector));
            let inner = |selector: &Selector| is_distant(selector) && !asks_forms(selector) && looks_inside(selector);
            parts.inner.add(at, rule, inner);
            parts.inner_beside |= rule.selectors.iter().any(|selector| inner(selector) && looks_beside(selector));
            parts.anchors.add(at, rule);
            parts.forms.add(at, rule, asks_forms);
            parts.beyond.add(at, rule, asks_beyond);
            parts.generates |= !rule.selectors.iter().all(plain)
                && rule.declarations.iter().any(|d| matches!(d.property, Property::Content));
            parts.generates |= rule.selectors.iter().any(|sel| sel.pseudo_element().is_some_and(parts::needs_no_content));
            // A page draws hundreds of icons, and few of its rules have
            // anything to do with them. The defaults of HTML do not concern SVG.
            let sets = |wanted: fn(&Property) -> bool| rule.declarations.iter().any(|d| wanted(&d.property));
            let paints = sets(|property| matches!(property, Property::SvgFill | Property::SvgStroke | Property::SvgLook(_)));
            let hides = sets(|property| matches!(property, Property::Display | Property::Visibility | Property::Opacity));
            parts.has_svg_paint |= paints || hides;
            if rule.container_query.is_none() {
                if paints {
                    parts.paint.add(at, rule, plain);
                }
                if hides && !sheet.user_agent {
                    parts.hide.add(at, rule, plain);
                }
            }
            // Media-excluded rules cannot affect style, so leaving them out
            // keeps the set tight without losing correctness.
            for selector in rule.selectors.iter() {
                parts.attr_features.collect_selector(selector);
                parts.invalidation.collect(selector);
            }
        }
        parts.invalidation.finish();
        parts.rules = rules;
        parts
    }
}

/// Include inactive media rules: an authored responsive class must
/// stay inactive outside its breakpoint. Unrelated CSS may arrive
/// before the utility sheet, so its presence alone is insufficient.
fn has_utility_css(sheet: &Stylesheet) -> bool {
    sheet.rules.iter().chain(sheet.media_rules.iter().flat_map(|m| m.rules.iter()))
        .any(|rule| rule.selectors.iter().filter_map(leaf_simple).any(|leaf| {
            leaf.classes.iter().any(|class| {
                let name = class.rsplit(':').next().unwrap_or(class);
                tailwind_display_utility(name).is_some()
                    || tailwind_max_width_value(name).is_some()
                    || name.starts_with("fb-col-")
                    || name.split_once('-').is_some_and(|(key, value)| {
                        matches!(key, "p" | "px" | "py" | "pt" | "pr" | "pb" | "pl"
                            | "m" | "mx" | "my" | "mt" | "mr" | "mb" | "ml" | "w" | "h" | "gap")
                            && tailwind_spacing_value(Some(value)).is_some()
                    })
            })
        }))
}

impl PreparedStylesheets {
    pub fn prepare(stylesheets: &[&Stylesheet], viewport_width: i32, viewport_height: i32) -> Self {
        Self::prepare_with(&mut SheetCache::default(), stylesheets, viewport_width, viewport_height)
    }

    /// Prepare with what `cache` still knows about the sheets.
    pub fn prepare_with(
        cache: &mut SheetCache,
        stylesheets: &[&Stylesheet],
        viewport_width: i32,
        viewport_height: i32,
    ) -> Self {
        Self::prepare_for(cache, stylesheets, viewport_width, viewport_height, crate::css::Medium::Screen, 100)
    }

    pub(crate) fn prepare_for(
        cache: &mut SheetCache,
        stylesheets: &[&Stylesheet],
        viewport_width: i32,
        viewport_height: i32,
        medium: crate::css::Medium,
        scale_percent: u32,
    ) -> Self {
        let mut global_layer_order: Vec<String> = Vec::new();
        for sheet in stylesheets {
            for layer_name in &sheet.layer_order {
                if !global_layer_order
                    .iter()
                    .any(|existing| existing == layer_name)
                {
                    global_layer_order.push(layer_name.clone());
                }
            }
        }

        let global_layer_order = crate::css::arrange_layers(&global_layer_order);
        let mut known = core::mem::take(&mut cache.0);
        let mut applies = Vec::new();
        let mut prepared = Self {
            has_utility_css: false,
            has_svg_paint: false,
            sheet_owners: stylesheets.iter().filter_map(|sheet| match sheet.source_order.as_slice() {
                [id, usize::MAX] => Some(*id),
                _ => None,
            }).collect(),
            sheet_texts: stylesheets.iter().filter_map(|sheet| match sheet.source_order.as_slice() {
                [id, usize::MAX] => Some((*id, sheet.text.clone()?)),
                _ => None,
            }).collect(),
            rules: Vec::new(),
            rule_owners: Vec::new(),
            runs: Vec::with_capacity(stylesheets.len()),
            registered: {
                let mut names = BTreeMap::new();
                names.extend(stylesheets.iter().flat_map(|sheet| &sheet.properties).map(|rule| (rule.name.as_str(), rule)));
                names.into_values().cloned().collect()
            },
            layer_order: Vec::new(),
            rule_references: Vec::new(),
            definitions: Vec::new(),
            rule_index: RuleIndex::default(),
            pseudo_index: None,
            distant_index: RuleIndex::default(),
            inner_index: RuleIndex::default(),
            inner_beside: false,
            anchors: Anchors::default(),
            forms_index: RuleIndex::default(),
            beyond_index: RuleIndex::default(),
            shows_attributes: false,
            paint_index: RuleIndex::default(),
            hide_index: RuleIndex::default(),
            layer_count: global_layer_order.len(),
            attr_features: AttrRecalcFeatures::default(),
            invalidation: Invalidation::default(),
        };
        let mut pseudo_index = RuleIndex::default();
        let mut generates = false;
        for sheet in stylesheets {
            applies.clear();
            applies.extend(sheet.media_rules.iter()
                .map(|media| media.query.matches_at(medium, viewport_width, viewport_height, scale_percent)));
            let first = sheet.rules.first().or_else(|| sheet.media_rules.iter().find_map(|media| media.rules.first()));
            let Some(first) = first else { continue };
            let key = (
                first.selectors.as_ptr() as usize,
                sheet.rules.len(),
                sheet.media_rules.len(),
                sheet.user_agent,
                applies.iter().fold(0, |hash, applies| mix(hash, 1 + *applies as u64)),
            );
            let seen = cache.0.get(&key).cloned();
            let new = seen.is_none();
            let parts = seen.or_else(|| known.remove(&key))
                .unwrap_or_else(|| alloc::sync::Arc::new(SheetParts::new(sheet, &applies)));
            let start = prepared.rules.len();
            prepared.rule_index.append(&parts.main, start);
            pseudo_index.append(&parts.pseudo, start);
            prepared.distant_index.append(&parts.distant, start);
            prepared.inner_index.append(&parts.inner, start);
            prepared.inner_beside |= parts.inner_beside;
            prepared.anchors.append(&parts.anchors, start);
            prepared.forms_index.append(&parts.forms, start);
            prepared.beyond_index.append(&parts.beyond, start);
            prepared.shows_attributes |= parts.shows_attributes;
            prepared.paint_index.append(&parts.paint, start);
            prepared.hide_index.append(&parts.hide, start);
            prepared.rule_references.extend_from_slice(&parts.references);
            let owner = if sheet.user_agent { RuleOwner::UserAgent } else { RuleOwner::Author(sheet.owner()) };
            prepared.rule_owners.resize(start + parts.rules.len(), owner);
            prepared.runs.push(SheetRun { start, owner, parts: alloc::sync::Arc::clone(&parts) });
            prepared.rules.extend(parts.rules.iter().enumerate().map(|(at, rule)| {
                let mut rule = rule.clone();
                rule.layer_index = rule.layer_name.as_ref()
                    .and_then(|name| global_layer_order.iter().position(|existing| existing == name));
                (rule, start + at)
            }));
            if new {
                generates |= parts.generates;
                prepared.has_utility_css |= parts.has_utility_css;
                prepared.has_svg_paint |= parts.has_svg_paint;
                prepared.definitions.extend_from_slice(&parts.definitions);
                prepared.attr_features.extend(&parts.attr_features);
                prepared.invalidation.tokens.extend_from_slice(&parts.invalidation.tokens);
                prepared.invalidation.class_tests.extend_from_slice(&parts.invalidation.class_tests);
                prepared.invalidation.structure.extend_from_slice(&parts.invalidation.structure);
                prepared.invalidation.within.extend_from_slice(&parts.invalidation.within);
                cache.0.insert(key, parts);
            }
        }
        for index in [&mut prepared.rule_index, &mut prepared.distant_index, &mut prepared.inner_index, &mut prepared.anchors.index, &mut prepared.forms_index, &mut prepared.beyond_index, &mut prepared.paint_index, &mut prepared.hide_index] {
            index.finish();
        }
        prepared.invalidation.finish();
        prepared.pseudo_index = generates.then(|| {
            pseudo_index.finish();
            alloc::boxed::Box::new(pseudo_index)
        });
        prepared.layer_order = global_layer_order;
        prepared
    }

    /// The custom properties whose computed value may differ between the lists.
    fn changed_variables(&self, old: &Variables, new: &Variables) -> u64 {
        if old == new {
            return 0;
        }
        let missing = |list: &Variables, other: &Variables| {
            list.iter()
                .filter(|(name, value)| own_custom_property(other, name) != Some(value.as_str()))
                .fold(0, |bits, (name, _)| bits | variable_bit(name.trim_start_matches(OWN_ONLY)))
        };
        let mut bits = if old.len().min(new.len()) >= SORTED_CUSTOM_PROPERTIES {
            differing_names(old, new, |name| variable_bit(name.trim_start_matches(OWN_ONLY)))
        } else {
            missing(old, new) | missing(new, old)
        };
        loop {
            let before = bits;
            for &(name, used) in &self.definitions {
                if used & bits != 0 {
                    bits |= name;
                }
            }
            if bits == before {
                return bits;
            }
        }
    }

    /// Whether a change to the given (lowercased) attribute can affect the
    /// computed style of any element via a selector in the active sheets.
    pub fn attribute_can_affect_style(&self, name_lower: &str) -> bool {
        self.attr_features.selector_keys_on(name_lower)
    }

    /// The declared value of each of `SVG_PAINTS` for the elements of `dom`.
    /// Reuse the active media rules, selector index and cascade priorities.
    /// HTML keeps SVG contents as raw markup instead of HTML layout nodes.
    pub(crate) fn svg_paints(&self, dom: &Dom, source: &Dom, ancestors: &[usize], start: usize) -> Vec<SvgPaints<'_>> {
        let state = SelectorState::default();
        let context = SelectorContext::new(dom, &state, &self.attr_features, false);
        let mut owners = BTreeMap::new();
        let mut scope_of = |rule: usize| self.rule_scope(rule, source, &mut owners,
            |root| ancestors.iter().position(|id| *id == root));
        let mut candidates = Vec::new();
        let mut paints = Vec::new();
        for (id, node) in dom.nodes.iter().enumerate() {
            let mut winners = [None; SVG_PAINTS.len()];
            if let crate::dom::NodeType::Element { tag, attrs } = &node.node_type {
                // Of the ancestors only the paint is inherited here.
                let indexes = [(&self.paint_index, false), (&self.hide_index, true)];
                for (index, hiding) in indexes.into_iter().take(if id < start { 1 } else { 2 }) {
                    index.candidates(*tag, attrs, &mut candidates);
                    for &key in &candidates {
                        let item = index.selectors[key];
                        let (rule, order) = &self.rules[item.rule];
                        let scope = scope_of(item.rule);
                        if scope == RuleScope::Inactive {
                            continue;
                        }
                        for d in rule.declarations.iter() {
                            // Each index answers for its own properties.
                            let hides = matches!(d.property, Property::Display | Property::Visibility | Property::Opacity);
                            let Some(at) = SVG_PAINTS.iter().position(|paint| *paint == d.property).filter(|_| hides == hiding) else {
                                continue;
                            };
                            let winner = &mut winners[at];
                            let key = (
                                d.important,
                                scope_rank(scope, &context, dom, id, d.important),
                                cascade_layer_key(rule.layer_index, d.important, self.layer_count),
                                item.specificity,
                                *order,
                            );
                            if winner.as_ref().is_some_and(|(best, _)| key < *best)
                                || !context.matches_scoped(&rule.selectors[item.branch], dom, id, scope, false)
                            {
                                continue;
                            }
                            *winner = Some((key, d));
                        }
                    }
                }
            }
            paints.push(winners.map(|item| item.map(|(_, value)| value)));
        }
        paints
    }

    fn rule_scopes(&self, dom: &Dom, map_root: impl Fn(usize) -> Option<usize>) -> Vec<RuleScope> {
        let mut owners = BTreeMap::new();
        let mut scopes = Vec::with_capacity(self.rules.len());
        for run in self.runs.iter().filter(|run| !run.parts.rules.is_empty()) {
            let scope = self.rule_scope(run.start, dom, &mut owners, &map_root);
            scopes.resize(run.start + run.parts.rules.len(), scope);
        }
        scopes
    }

    /// The tree a rule applies to. `owners` remembers those of style elements.
    fn rule_scope(
        &self,
        rule: usize,
        dom: &Dom,
        owners: &mut BTreeMap<usize, RuleScope>,
        map_root: impl Fn(usize) -> Option<usize>,
    ) -> RuleScope {
        match self.rule_owners[rule] {
            RuleOwner::UserAgent => RuleScope::UserAgent,
            RuleOwner::Author(None) => RuleScope::Document,
            RuleOwner::Author(Some(id)) => *owners.entry(id).or_insert_with(|| {
                // Detached style elements (including old component trees)
                // may remain in the arena after replacement.
                let mut current = Some(id);
                for _ in 0..dom.nodes.len() {
                    let Some(node) = current else { break };
                    if node == 0 {
                        break;
                    }
                    current = dom.nodes.get(node).and_then(|n| n.parent);
                }
                if current != Some(0) {
                    return RuleScope::Inactive;
                }
                match shadow_root(dom, id) {
                    Some(root) => map_root(root).map_or(RuleScope::Inactive, RuleScope::Shadow),
                    None => RuleScope::Document,
                }
            }),
        }
    }

    fn as_rule_refs(&self) -> Vec<(&Rule, usize)> {
        self.rules
            .iter()
            .map(|(rule, order)| (rule, *order))
            .collect()
    }
}

impl RuleIndex {
    fn build(all_rules: &[(&Rule, usize)], pseudo: bool) -> Self {
        let mut index = Self::default();
        for (at, (rule, _)) in all_rules.iter().enumerate() {
            index.add(at, rule, |selector| selector.pseudo_element().is_some() == pseudo);
        }
        index.finish();
        index
    }

    /// Match one required key per selector. A rule with a selector
    /// list still gets one entry for each alternative. For example
    /// div.sports need only be checked for nodes with class sports.
    fn add(&mut self, rule_idx: usize, rule: &Rule, wanted: impl Fn(&Selector) -> bool) {
        if !rule.selectors.iter().any(&wanted) {
            return;
        }
        let sets_content = rule.declarations.iter().any(|d| matches!(d.property, Property::Content));
        let mut phases = 0;
        for decl in rule.declarations.iter() {
            phases |= if decl.important { IMPORTANT } else { NORMAL };
            if matches!(decl.property, Property::CustomProperty(_)) {
                phases |= if decl.important { CUSTOM_IMPORTANT } else { CUSTOM_NORMAL };
            }
            if in_lines(decl) {
                phases |= LINES;
            }
            if reverts_layer(decl) {
                phases |= REVERTS;
            }
            if is_basis(&decl.property) {
                phases |= if decl.important { BASIS_IMPORTANT } else { BASIS_NORMAL };
            }
        }
        for (branch, selector) in rule.selectors.iter().enumerate() {
            if !wanted(selector) {
                continue;
            }
            let key = self.selectors.len();
            self.selectors.push(IndexedSelector {
                rule: rule_idx,
                branch,
                specificity: selector.specificity(),
                sets_content: sets_content || selector.pseudo_element().is_some_and(parts::needs_no_content),
                phases,
                needs: Needs::of(selector),
                root: leaf_simple(selector).is_some_and(|leaf| leaf.pseudo_classes.iter().any(|class| matches!(class, PseudoClass::Root))),
            });
            // The parts next to `::slotted()` belong to the slot.
            let slotted = |leaf: &&SimpleSelector| {
                leaf.pseudo_classes.iter().any(describes_other)
            };
            let hashes = leaf_simple(selector).filter(|leaf| !slotted(leaf)).and_then(required_keys);
            if let Some(hashes) = hashes {
                self.keyed.extend(hashes.into_iter().map(|hash| (hash, key as u32)));
                continue;
            }
            let outside = leaf_simple(selector).is_some_and(|leaf| {
                leaf.pseudo_classes.iter().any(|class| matches!(class,
                    PseudoClass::Host | PseudoClass::HostMatches(_) | PseudoClass::Slotted(_)))
            });
            let part = leaf_simple(selector).is_some_and(|leaf| {
                leaf.pseudo_classes.iter().any(|class| matches!(class, PseudoClass::Part(_)))
            });
            if part { self.parts.push(key) } else if outside { self.outside.push(key) } else { self.wildcard.push(key) }
        }
    }

    /// Append the unfinished index of rules that start at `first` here.
    fn append(&mut self, part: &Self, first: usize) {
        let base = self.selectors.len();
        self.selectors.extend(part.selectors.iter().map(|item| IndexedSelector { rule: item.rule + first, ..*item }));
        self.keyed.extend(part.keyed.iter().map(|&(hash, key)| (hash, key + base as u32)));
        self.outside.extend(part.outside.iter().map(|key| key + base));
        self.parts.extend(part.parts.iter().map(|key| key + base));
        self.wildcard.extend(part.wildcard.iter().map(|key| key + base));
    }

    fn finish(&mut self) {
        self.keyed.sort_unstable();
        self.starts = Vec::with_capacity((1 << GROUP_BITS) + 1);
        for (at, (hash, _)) in self.keyed.iter().enumerate() {
            let group = (hash >> (64 - GROUP_BITS)) as usize;
            while self.starts.len() <= group {
                self.starts.push(at as u32);
            }
        }
        self.starts.resize((1 << GROUP_BITS) + 1, self.keyed.len() as u32);
    }

    /// The selectors that require something the element has.
    fn keyed_candidates(&self, tag: Tag, attrs: &[crate::dom::Attr], buf: &mut Vec<usize>) {
        self.keyed_candidates_in(tag, attrs, &[], buf);
    }

    /// The same, but others than those in `spans` may be left out. No spans
    /// at all stand for everything.
    fn keyed_candidates_in(&self, tag: Tag, attrs: &[crate::dom::Attr], spans: &[(u32, u32)], buf: &mut Vec<usize>) {
        buf.clear();
        if self.keyed.is_empty() {
            return;
        }
        let mut keys = Vec::with_capacity(16);
        element_keys(tag, attrs, &mut keys);
        let own = keys.iter().fold(0, |bits, &key| bits | own_bit(key));
        let append = |hash: u64| {
            let group = (hash >> (64 - GROUP_BITS)) as usize;
            let entries = &self.keyed[self.starts[group] as usize..self.starts[group + 1] as usize];
            let first = entries.partition_point(|entry| entry.0 < hash);
            let mut add = |entries: &[(u64, u32)], end: u32| {
                buf.extend(entries.iter().take_while(|entry| entry.0 == hash && entry.1 < end).map(|entry| entry.1 as usize)
                    .filter(|&key| self.selectors[key].needs.own & !own == 0));
            };
            let mut entries = &entries[first..];
            // A few are looked at faster than they are searched.
            if spans.is_empty() || entries.get(4 * spans.len()).is_none_or(|entry| entry.0 != hash) {
                add(entries, u32::MAX);
                return;
            }
            for &(start, end) in spans {
                entries = &entries[entries.partition_point(|&entry| entry < (hash, start))..];
                add(entries, end);
            }
        };
        keys.into_iter().for_each(append);
    }

    /// Whether a node has what some selector requires.
    fn concerns(&self, dom: &Dom, id: NodeId, buf: &mut Vec<usize>) -> bool {
        let NodeType::Element { tag, attrs } = &dom.nodes[id].node_type else { return false };
        self.keyed_candidates(*tag, attrs, buf);
        !buf.is_empty()
    }

    fn candidates(&self, tag: Tag, attrs: &[crate::dom::Attr], buf: &mut Vec<usize>) {
        self.keyed_candidates(tag, attrs, buf);
        buf.extend_from_slice(&self.wildcard);
        buf.extend_from_slice(&self.outside);
        buf.extend_from_slice(&self.parts);
    }
}

fn required_key(leaf: &SimpleSelector) -> Option<u64> {
    // Class and ID values are case-sensitive. Only HTML
    // attribute names use the folded-key lookup.
    if let Some(id) = &leaf.id {
        return Some(mix_text(BY_ID, id));
    }
    if let Some(class) = leaf.classes.first() {
        return Some(mix_text(BY_CLASS, class));
    }
    if let Some((attr, value)) = leaf.attrs.iter().find_map(|attr| {
        Some((attr, attr.value.as_ref().filter(|_| attr.op == AttrOp::Exact)?))
    }) {
        return Some(mix_folded(mix_folded(BY_VALUE, &attr.name), value));
    }
    if let Some(attr) = leaf.attrs.first() {
        return Some(mix_folded(BY_ATTRIBUTE, &attr.name));
    }
    leaf.tag.map(|tag| mix(BY_TAG, tag as u64))
}

/// Keys of which an element has at least one if it matches. Nested rules
/// become `:is()`, which often holds the only names. None if there are none.
fn required_keys(leaf: &SimpleSelector) -> Option<Vec<u64>> {
    if let Some(key) = required_key(leaf) {
        return Some(vec![key]);
    }
    let of_list = |list: &Vec<Selector>| {
        let mut keys = Vec::new();
        for selector in list {
            let inner = leaf_simple(selector)?;
            let elsewhere = |class: &PseudoClass| describes_other(class)
                || matches!(class, PseudoClass::Host | PseudoClass::HostMatches(_));
            if inner.pseudo_classes.iter().any(elsewhere) {
                return None;
            }
            keys.extend(required_keys(inner)?);
        }
        keys.sort_unstable();
        keys.dedup();
        Some(keys)
    };
    leaf.pseudo_classes.iter().find_map(|class| match class {
        PseudoClass::Is(list) | PseudoClass::Where(list) => of_list(list),
        _ => None,
    })
}

/// Keep the strongest matching selector per rule. Slots are reused across
/// nodes without clearing a rule-sized array. Always check the rule id since
/// the previous node may have matched a different set, in a different order.
fn record_match(matches: &mut Vec<RuleMatch>, slots: &mut [usize], item: IndexedSelector) {
    let slot = &mut slots[item.rule];
    if let Some((specificity, rule)) = matches.get_mut(*slot) {
        if *rule == item.rule {
            *specificity = (*specificity).max(item.specificity);
            return;
        }
    }
    *slot = matches.len();
    matches.push((item.specificity, item.rule));
}

fn cascade_layer_key(layer_index: Option<usize>, important: bool, layer_count: usize) -> usize {
    if !important {
        layer_index.unwrap_or(layer_count)
    } else if let Some(idx) = layer_index {
        layer_count.saturating_sub(idx)
    } else {
        0
    }
}

// On a host, outer-tree normal rules take priority over shadow rules,
// while important declarations reverse that order.
fn scope_rank(scope: RuleScope, context: &SelectorContext, dom: &Dom, node: NodeId, important: bool) -> i32 {
    let home = context.scopes.get(node).copied().flatten();
    let tree = match scope {
        RuleScope::UserAgent => return if important { 3 } else { 0 },
        RuleScope::Shadow(root) => Some(root),
        _ => None,
    };
    if tree == home {
        return if important { 1 } else { 2 };
    }
    // `::part()` in a tree further out: the outer one decides, unless the
    // declarations are important.
    let mut hosts = context.hosts_of_part(dom, node);
    match hosts.position(|host| context.scopes.get(host).copied().flatten() == tree) {
        Some(steps) => if important { -(steps as i32) } else { 3 + steps as i32 },
        None => if important { 2 } else { 1 },
    }
}

fn sort_matches_for_phase(
    matches: &mut Vec<((u32, u32, u32), usize)>,
    all_rules: &[(&Rule, usize)],
    important: bool,
    layer_count: usize,
    rule_scopes: &[RuleScope],
    context: &SelectorContext,
    dom: &Dom,
    node: NodeId,
) {
    if matches.len() < 2 {
        return;
    }
    matches.sort_by(|a, b| {
        let (rule_a, order_a) = all_rules[a.1];
        let (rule_b, order_b) = all_rules[b.1];
        scope_rank(rule_scopes[a.1], context, dom, node, important)
            .cmp(&scope_rank(rule_scopes[b.1], context, dom, node, important))
            .then_with(|| cascade_layer_key(rule_a.layer_index, important, layer_count)
                .cmp(&cascade_layer_key(rule_b.layer_index, important, layer_count)))
            .then(a.0.cmp(&b.0))
            .then(order_a.cmp(&order_b))
    });
}

fn resolve_pseudo_matches(
    dom: &Dom,
    node_id: NodeId,
    custom_props: &[Variables],
    base: &ComputedStyle,
    matches: &mut Vec<RuleMatch>,
    all_rules: &[(&Rule, usize)],
    layer_count: usize,
    root_fs: FontSize,
    rule_scopes: &[RuleScope],
    selector_context: &SelectorContext,
    part: PseudoElement,
    lines: &mut NormalLines,
) -> Option<ComputedStyle> {
    // A pseudo-element is a child. Cloning the originating element also
    // copied its positioning, insets, transforms and percentage sizes.
    let mut ps = default_style().with_medium_borders();
    ps.display = Display::Inline;
    inherit_unset(&mut ps, base, 0);
    inherit_text_details(&mut ps, base);
    parts::set_defaults(part, &mut ps);
    // The pseudo-element inherits its originating element's computed custom
    // properties. Never let local overrides leak back to siblings or the host.
    let mut local;
    let own_only = custom_props.first().is_some_and(|root| root.first().is_some_and(|(name, _)| name.starts_with(OWN_ONLY)));
    let vars = if own_only && !custom_props[node_id].is_empty() || matches.iter().any(|&(_, idx)| {
        all_rules[idx].0.declarations.iter().any(|decl| matches!(decl.property, Property::CustomProperty(_)))
    }) {
        local = custom_props[node_id].to_vec();
        if own_only {
            local.retain(|(name, _)| initial_of_own_only(&custom_props[0], name).is_none());
        }
        for important in [false, true] {
            sort_matches_for_phase(matches, all_rules, important, layer_count, rule_scopes, selector_context, dom, node_id);
            for &(_, idx) in matches.iter() {
                apply_custom_props_from_decls(&all_rules[idx].0.declarations, important, &mut local);
            }
        }
        &local[..]
    } else {
        &custom_props[node_id][..]
    };
    let mut flags = 0;
    let mut below = Below::wanted_by(matches.iter().any(|&(_, idx)| all_rules[idx].0.declarations.iter().any(reverts_layer)));
    for (basis, important) in [(true, false), (true, true), (false, false), (false, true)] {
        sort_matches_for_phase(matches, all_rules, important, layer_count, rule_scopes, selector_context, dom, node_id);
        below.restart();
        for &(_, idx) in matches.iter() {
            below.enter(|| (
                scope_rank(rule_scopes[idx], selector_context, dom, node_id, important),
                cascade_layer_key(all_rules[idx].0.layer_index, important, layer_count),
            ), &ps, flags);
            apply_decls(
                &mut ps, &all_rules[idx].0.declarations, rule_scopes[idx] == RuleScope::UserAgent,
                important, basis, Some(base), dom,
                node_id, vars, custom_props, base.font_size, root_fs, &mut flags, below.get(),
            );
        }
    }
    if matches.is_empty() || ps.generated.content.is_none() && !parts::needs_no_content(part) {
        return None;
    }
    if ps.text_decoration == TextDeco::None {
        propagate_decoration(&mut ps, base);
    }
    ps.own_color = flags & SET_COLOR != 0;
    ps.own_visibility = flags & SET_VISIBILITY != 0;
    lines.settle(&mut ps);
    ps.finish_borders();
    ps.settle();
    Some(ps)
}

/// Replace each light-dark() by the colour for the scheme of the element,
/// https://www.w3.org/TR/css-color-5/#light-dark
pub(crate) fn pick_scheme(mut text: String, dark: bool) -> String {
    const NAME: &str = "light-dark(";
    // Every round removes one, so nested ones end as well.
    while text.contains('(') {
        let Some(start) = text.to_ascii_lowercase().find(NAME) else { break };
        let inner = start + NAME.len();
        let (mut open, mut comma, mut end) = (1, None, text.len());
        for (at, byte) in text.bytes().enumerate().skip(inner) {
            match byte {
                b'(' => open += 1,
                b')' => open -= 1,
                b',' if open == 1 && comma.is_none() => comma = Some(at),
                _ => {}
            }
            if open == 0 {
                end = at;
                break;
            }
        }
        // Without a second colour the declaration has no valid value.
        let picked = match comma {
            Some(comma) if dark => text[comma + 1..end].trim(),
            Some(comma) => text[inner..comma].trim(),
            None => "",
        };
        let rest = text.get(end + 1..).unwrap_or("");
        text = alloc::format!("{}{}{}", &text[..start], picked, rest);
    }
    text
}

fn apply_decl_with_vars(
    style: &mut ComputedStyle,
    decl: &Declaration,
    user_agent: bool,
    parent_style: Option<&ComputedStyle>,
    dom: &Dom,
    node_id: usize,
    node_cp: &[(String, String)],
    ancestors_cp: &[Variables],
    parent_fs: FontSize,
    root_fs: FontSize,
    set_flags: &mut u32,
    below: Option<&(ComputedStyle, u32)>,
) {
    // https://www.w3.org/TR/css-variables-1/#substitute-a-var
    let text = match &decl.value {
        CssValue::Var(..) => custom_property_value_to_string(&decl.value),
        CssValue::Keyword(text) if text.contains('(') && crate::css::is_deferred(&text.to_ascii_lowercase()) => Some(text.clone()),
        _ => None,
    };
    let resolved;
    let decl = if let Some(text) = text {
        let text = resolve_nested_vars(&text, dom, node_id, node_cp, ancestors_cp)
            .map(|text| pick_scheme(text, style.color_scheme == ColorSchemeVal::Dark));
        let wide = text.as_deref().is_none_or(custom_property_is_wide_keyword);
        if let Some(parts) = text.as_deref().filter(|_| !wide)
            .and_then(|text| crate::css::expand_resolved(&decl.property, text))
        {
            for part in &parts {
                apply_decl_with_vars(
                    style, part, user_agent, parent_style, dom, node_id, node_cp, ancestors_cp, parent_fs, root_fs, set_flags,
                    below,
                );
            }
            return;
        }
        let value = match text {
            Some(text) if !wide => crate::css::parse_value(&decl.property, &text),
            // A missing variable makes the declaration behave like `unset`.
            text => CssValue::Keyword(text.map_or(String::from("unset"), |text| text.trim().to_ascii_lowercase())),
        };
        resolved = Declaration { property: decl.property.clone(), value, important: decl.important };
        &resolved
    } else {
        decl
    };
    if let Some(keyword) = wide_keyword(&decl.value) {
        apply_wide_keyword(style, &decl.property, keyword, parent_style, dom.tag(node_id), set_flags, below);
        return;
    }
    if let (Property::Content, CssValue::Keyword(raw)) = (&decl.property, &decl.value) {
        let (text, url) = parse_generated_content(raw, Some((dom, node_id)));
        style.generated.content = text;
        style.generated.content_url = crate::style::rare::content_image(url);
        return;
    }
    *set_flags |= decl_set_flag(&decl.property);
    apply_from_origin(style, decl, parent_style, parent_fs, root_fs, user_agent);
}

fn apply_wide_keyword(
    style: &mut ComputedStyle,
    property: &Property,
    keyword: WideKeyword,
    parent: Option<&ComputedStyle>,
    tag: Option<Tag>,
    set_flags: &mut u32,
    below: Option<&(ComputedStyle, u32)>,
) {
    if matches!(property, Property::Font | Property::FontDetails) {
        let parts: &[Property] = if *property == Property::Font { &[Property::FontSize] } else {
            &[Property::FontFamily, Property::FontWeight, Property::FontStretch, Property::FontStyle, Property::FontVariant,
                Property::LineHeight]
        };
        for part in parts {
            apply_wide_keyword(style, part, keyword, parent, tag, set_flags, below);
        }
        return;
    }
    // Without a layer below there is only the style of the browser.
    let keyword = if keyword == WideKeyword::RevertLayer && below.is_none() { WideKeyword::Revert } else { keyword };
    if let (WideKeyword::RevertLayer, Some((below, flags))) = (keyword, below) {
        let kept = if *property == Property::All {
            reset_all(style, keyword, parent, below);
            EARLY_FLAGS
        } else {
            copy_property(style, below, property);
            if matches!(property, Property::Margin | Property::MarginTop | Property::MarginBlock) {
                style.ua_margin_top = below.ua_margin_top;
            }
            !decl_set_flag(property)
        };
        *set_flags = *set_flags & kept | flags & !kept;
        return;
    }
    // Both the browser's own style and the initial values are rarely needed.
    let (origin, origin_flags) = match tag {
        Some(tag) if keyword == WideKeyword::Revert => {
            let (style, flags) = ua_style_and_flags(tag);
            (style.with_medium_borders(), flags)
        }
        // `default_style` starts most elements as a block.
        _ => (ComputedStyle { display: Display::Inline, ..default_style().with_medium_borders() }, 0),
    };
    if *property == Property::All {
        reset_all(style, keyword, parent, &origin);
        style.ua_margin_top = false;
        let set = if keyword == WideKeyword::Initial { !0 } else { origin_flags | SET_TEXT_DECO };
        *set_flags = *set_flags & EARLY_FLAGS | set & !EARLY_FLAGS;
        return;
    }
    // Explicit inheritance takes the length, not the parent's origin.
    if matches!(property, Property::Margin | Property::MarginTop | Property::MarginBlock) {
        style.ua_margin_top = false;
    }
    let flag = decl_set_flag(property);
    let inherits = match keyword {
        WideKeyword::Initial => false,
        WideKeyword::Inherit => true,
        WideKeyword::Unset | WideKeyword::RevertLayer => is_inherited(property),
        WideKeyword::Revert => is_inherited(property) && origin_flags & flag == 0,
    };
    if !inherits {
        *set_flags |= flag;
        copy_property(style, &origin, property);
        return;
    }
    // A later inherited value cancels any earlier explicit one. Update
    // immediately for em units and pseudo-elements, and repeat in DOM order
    // for children created before their parents.
    if is_inherited(property) {
        *set_flags &= !flag;
    } else {
        *set_flags |= flag;
    }
    style.inherit_position |= *property == Property::Position;
    if let Some(parent) = parent {
        copy_property(style, parent, property);
    }
}

fn apply_custom_props_from_decls(
    declarations: &[Declaration],
    important: bool,
    node_cp: &mut Vec<(String, String)>,
) {
    let properties = declarations.iter().filter_map(|decl| {
        if decl.important != important {
            return None;
        }
        let Property::CustomProperty(name) = &decl.property else { return None };
        Some((name, &decl.value))
    });
    // Inserting a large initial theme one name at a time repeatedly shifts
    // the same strings. Sort references once, last declaration first among
    // equal names, and allocate only the winning values.
    if node_cp.is_empty() && declarations.len() >= SORTED_CUSTOM_PROPERTIES {
        let mut batch: Vec<_> = properties.rev().collect();
        batch.sort_by(|a, b| a.0.cmp(b.0));
        batch.dedup_by(|a, b| a.0 == b.0);
        node_cp.extend(batch.into_iter().filter_map(|(name, value)| {
            Some((name.clone(), custom_property_value_to_string(value)?))
        }));
    } else {
        for (name, value) in properties {
            if let Some(value) = custom_property_value_to_string(value) {
                store_custom_prop(node_cp, name, &value);
            }
        }
    }
}

/// Whether the value has the unit `lh`, `rlh` or `ch`.
fn in_lines(decl: &Declaration) -> bool {
    let (CssValue::ViewportMath(text) | CssValue::Keyword(text)) = &decl.value else { return false };
    text.match_indices("lh").chain(text.match_indices("ch")).any(|(at, _)| {
        text[..at].trim_end_matches('r').ends_with(|c: char| c.is_ascii_digit() || c == '.')
            && !text[at + 2..].starts_with(|c: char| c.is_ascii_alphanumeric())
    })
}

/// What `lh` and `ch` are going to be for an element. The
/// declarations are in the order of the cascade, those of a font already done.
fn coming_font_basis<'a>(
    style: &ComputedStyle,
    declarations: impl Iterator<Item = (&'a Declaration, bool)>,
    parent_style: Option<&ComputedStyle>,
    dom: &Dom,
    node_id: usize,
    node_cp: &[(String, String)],
    ancestors_cp: &[Variables],
    root_fs: FontSize,
) -> super::lengths::FontBasis {
    let mut trial = style.clone();
    let mut flags = 0;
    for (decl, important) in declarations {
        if decl.important == important && matches!(decl.property, Property::LineHeight | Property::FontDetails) {
            // Its own `lh` refers to the lines of the parent.
            apply_decl_with_vars(
                &mut trial, decl, false, parent_style, dom, node_id, node_cp, ancestors_cp, style.font_size, root_fs, &mut flags, None,
            );
        }
    }
    if flags & SET_LINE_HEIGHT == 0 {
        if let Some(parent) = parent_style {
            trial.line_height_factor = parent.line_height_factor;
            trial.line_height = parent.line_height;
        }
    }
    resolve_line_height(&mut trial);
    let (bold, italic) = (trial.font_weight.is_bold(), trial.font_style == FontStyleVal::Italic);
    let font = trial.font_family.as_deref()
        .and_then(|family| crate::lookup_web_font_variant(family, trial.font_cut(), italic))
        .unwrap_or(0);
    super::lengths::note_measured();
    let zero = crate::layout::measure_text_fine("0", trial.font_size, font, bold, italic).0;
    super::lengths::FontBasis { line: trial.line_height, zero, ..super::lengths::font_basis() }
}

/// Apply the declarations of one importance: first those that determine the
/// basis of relative values, in a later call all others. Custom properties
/// have been cascaded before.
fn apply_decls(
    style: &mut ComputedStyle,
    declarations: &[Declaration],
    user_agent: bool,
    important: bool,
    basis: bool,
    parent_style: Option<&ComputedStyle>,
    dom: &Dom,
    node_id: usize,
    node_cp: &[(String, String)],
    ancestors_cp: &[Variables],
    parent_fs: FontSize,
    root_fs: FontSize,
    set_flags: &mut u32,
    below: Option<&(ComputedStyle, u32)>,
) {
    for decl in declarations {
        if decl.important == important
            && is_basis(&decl.property) == basis
            && !matches!(decl.property, Property::CustomProperty(_))
        {
            apply_decl_with_vars(
                style,
                decl,
                user_agent,
                parent_style,
                dom,
                node_id,
                node_cp,
                ancestors_cp,
                parent_fs,
                root_fs,
                set_flags,
                below,
            );
        }
    }
}

/// Extract the leaf (rightmost) SimpleSelector from a combinator chain.
/// Returns None for Universal selectors.
fn leaf_simple(sel: &Selector) -> Option<&SimpleSelector> {
    match sel {
        Selector::Simple(s) => Some(s),
        Selector::Descendant(_, leaf)
        | Selector::Child(_, leaf)
        | Selector::AdjacentSibling(_, leaf)
        | Selector::GeneralSibling(_, leaf) => Some(leaf),
        Selector::Universal => None,
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
#[test]
fn shadow_style_rules_keep_their_own_tree_scope() {
    let mut dom = crate::html::parse(r#"
        <html><head><style id="outer-style"></style></head><body>
        <p id="outer">Outer</p>
        <first-component id="first">
            <div id="first-shadow">
                <style id="first-style"></style><p id="one">One</p>
                <second-component id="second">
                    <div id="second-shadow"><style id="second-style"></style><p id="two">Two</p></div>
                </second-component>
            </div>
        </first-component>
        </body></html>
    "#);
    let id = |name: &str| (0..dom.nodes.len()).find(|&i| dom.attr(i, "id") == Some(name)).unwrap();
    let (outer_style, first_style, second_style, outer, first, second, one, two, first_shadow, second_shadow) =
        (id("outer-style"), id("first-style"), id("second-style"), id("outer"),
         id("first"), id("second"), id("one"), id("two"), id("first-shadow"), id("second-shadow"));
    dom.set_attr(first_shadow, "\0shadow", "open");
    dom.set_attr(second_shadow, "\0shadow", "closed");
    let mut outer_css = crate::css::parse_stylesheet("p { color: #ff0000; } body p { background-color: black; } first-component { color: #112233; background-color: black !important; }");
    outer_css.source_order = vec![outer_style, usize::MAX];
    let mut first_css = crate::css::parse_stylesheet(
        ":host { display:block; color: #00ff00; background-color: white !important; } :host > p { background-color: white; } p { color: #00ff00; } body p { background-color: red; }"
    );
    first_css.source_order = vec![first_style, usize::MAX];
    let mut second_css = crate::css::parse_stylesheet(
        ":host { display:block; } p { color: #0000ff; background-color: silver; } first-component p { background-color: red; }"
    );
    second_css.source_order = vec![second_style, usize::MAX];
    let (styles, _) = resolve_styles(&dom, &[&outer_css, &first_css, &second_css], 800, 600, &mut Vec::new());
    assert_eq!(styles[outer].color, 0xffff0000);
    assert_eq!(styles[first].display, Display::Block);
    assert_eq!(styles[first].color, 0xff112233);
    assert_eq!(styles[first].background_color, 0xffffffff);
    assert_eq!(styles[second].display, Display::Block);
    assert_eq!(styles[one].color, 0xff00ff00);
    assert_eq!(styles[one].background_color, 0xffffffff);
    assert_eq!(styles[two].color, 0xff0000ff);
    assert_eq!(styles[two].background_color, 0xffc0c0c0);

    dom.remove_child(first, first_shadow);
    let (styles, _) = resolve_styles(&dom, &[&outer_css, &first_css, &second_css], 800, 600, &mut Vec::new());
    assert_eq!(styles[outer].color, 0xffff0000);
    assert_eq!(styles[first].color, 0xff112233);
    assert_eq!(styles[first].background_color, 0xff000000);
}
