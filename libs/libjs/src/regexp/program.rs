//! Turns an expression into simple steps for the matcher.
use alloc::{string::String, vec::Vec};

use super::{is_whitespace, is_word_char, Node, RegexFlags, Start};

/// No set of first characters is known.
pub(super) const UNKNOWN: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
pub(super) enum Step {
    Char(char),
    /// One character of `sets`.
    Set(u32),
    /// The same towards the start of the text, inside of a lookbehind.
    SetBack(u32),
    /// `^` and `$`; also at the ends of lines if set.
    Start(bool),
    End(bool),
    /// `\b`, or `\B` if not set.
    Boundary(bool),
    Jump(u32),
    /// Go on, and at `other` if that fails. `first` in `firsts` tells what
    /// the text has to go on with here.
    Try { other: u32, first: u32 },
    /// Remember the place as one end of a group.
    Save(u32),
    /// Characters of one set in a row. `then` in `firsts` tells what follows.
    Run { set: u32, min: u32, max: u32, lazy: bool, then: u32 },
    LoopStart(u32),
    LoopTest(u32),
    LoopEnter(u32),
    LoopEnd(u32),
    /// A lookahead or lookbehind. Its steps come next, up to `end`.
    Look { negative: bool, end: u32 },
    /// The text of the group in `same` that has matched.
    Same { groups: u32, back: bool },
    /// The expression, or a lookahead or lookbehind, matches.
    Done,
}

/// The characters one place of the expression accepts.
#[derive(Debug, Clone)]
pub(super) struct Set {
    ascii: u128,
    node: Node,
    dot_all: bool,
}

impl Set {
    fn new(node: &Node, dot_all: bool) -> Self {
        let mut set = Self { ascii: 0, node: node.clone(), dot_all };
        for c in 0..128u8 {
            if set.accepts(c.into()) {
                set.ascii |= 1 << c;
            }
        }
        set
    }

    fn accepts(&self, c: char) -> bool {
        match &self.node {
            Node::Literal(wanted) => c == *wanted,
            Node::LiteralI(lower, upper) => c == *lower || c == *upper,
            Node::Dot => self.dot_all || !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'),
            Node::Digit => c.is_ascii_digit(),
            Node::NotDigit => !c.is_ascii_digit(),
            Node::Word => is_word_char(c),
            Node::NotWord => !is_word_char(c),
            Node::Whitespace => is_whitespace(c),
            Node::NotWhitespace => !is_whitespace(c),
            Node::CharClass { members, negated } => super::any_matches(members, c) != *negated,
            _ => false,
        }
    }

    #[inline]
    pub(super) fn has(&self, c: char) -> bool {
        match (c as u32) < 128 {
            true => self.ascii >> c as u32 & 1 != 0,
            false => self.accepts(c),
        }
    }
}

/// A repeated part of more than one character.
#[derive(Debug, Clone)]
pub(super) struct Loop {
    pub min: u32,
    pub max: u32,
    pub lazy: bool,
    /// Groups inside, from the first up to the last. Each round forgets them.
    pub groups: (u32, u32),
    /// What a round starts with, in `firsts`.
    pub first: u32,
    pub test: u32,
    pub exit: u32,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Program {
    pub steps: Vec<Step>,
    pub sets: Vec<Set>,
    pub firsts: Vec<Start>,
    pub loops: Vec<Loop>,
    pub same: Vec<Vec<u32>>,
}

struct Compiler<'a> {
    program: Program,
    flags: RegexFlags,
    names: &'a [(String, u32)],
    /// Groups met since the innermost loop started.
    groups: (u32, u32),
}

impl Program {
    pub(super) fn new(nodes: &[Node], flags: RegexFlags, names: &[(String, u32)]) -> Self {
        let mut compiler = Compiler { program: Self::default(), flags, names, groups: NO_GROUPS };
        compiler.sequence(nodes, false);
        compiler.add(Step::Done);
        compiler.program
    }
}

const NO_GROUPS: (u32, u32) = (u32::MAX, 0);

impl Compiler<'_> {
    fn add(&mut self, step: Step) -> usize {
        self.program.steps.push(step);
        self.program.steps.len() - 1
    }

    fn here(&self) -> u32 {
        self.program.steps.len() as u32
    }

    fn set(&mut self, node: &Node) -> u32 {
        self.program.sets.push(Set::new(node, self.flags.dot_all));
        self.program.sets.len() as u32 - 1
    }

    /// What a match of these nodes starts with, if they can not be empty.
    fn first(&mut self, nodes: &[Node], back: bool) -> u32 {
        if back {
            return UNKNOWN;
        }
        let start = Start::of(nodes, self.flags);
        if start.any {
            return UNKNOWN;
        }
        self.program.firsts.push(Start { anchored: false, ..start });
        self.program.firsts.len() as u32 - 1
    }

    fn sequence(&mut self, nodes: &[Node], back: bool) {
        for at in 0..nodes.len() {
            let at = if back { nodes.len() - 1 - at } else { at };
            self.node(&nodes[at], &nodes[at + 1..], back);
        }
    }

    fn group(&mut self, index: u32, body: &[Node], back: bool) {
        self.groups = (self.groups.0.min(index), self.groups.1.max(index));
        self.add(Step::Save(index * 2 + back as u32));
        self.sequence(body, back);
        self.add(Step::Save(index * 2 + !back as u32));
    }

    fn look(&mut self, body: &[Node], negative: bool, back: bool) {
        let look = self.add(Step::Look { negative, end: 0 });
        self.sequence(body, back);
        self.add(Step::Done);
        self.program.steps[look] = Step::Look { negative, end: self.here() };
    }

    /// `rest` is what follows in the same sequence.
    fn node(&mut self, node: &Node, rest: &[Node], back: bool) {
        match node {
            Node::Literal(c) if !back => {
                self.add(Step::Char(*c));
            }
            node if is_single(node) => {
                let set = self.set(node);
                self.add(if back { Step::SetBack(set) } else { Step::Set(set) });
            }
            Node::AnchorStart => {
                self.add(Step::Start(self.flags.multiline));
            }
            Node::AnchorEnd => {
                self.add(Step::End(self.flags.multiline));
            }
            Node::WordBoundary => {
                self.add(Step::Boundary(true));
            }
            Node::NotWordBoundary => {
                self.add(Step::Boundary(false));
            }
            Node::Group { index, body } | Node::NamedGroup { index, body, .. } => self.group(*index, body, back),
            Node::NonCapGroup { body } => self.sequence(body, back),
            Node::Lookahead(body) => self.look(body, false, false),
            Node::NegLookahead(body) => self.look(body, true, false),
            Node::Lookbehind(body) => self.look(body, false, true),
            Node::NegLookbehind(body) => self.look(body, true, true),
            Node::Backref(index) => self.same(alloc::vec![*index], back),
            Node::NamedBackref(name) => {
                let groups = self.names.iter().filter(|(known, _)| known == name).map(|(_, index)| *index).collect();
                self.same(groups, back);
            }
            Node::Alternation(branches) => self.branches(branches, back),
            Node::Quantifier { min, max, lazy, child } => {
                let max = max.unwrap_or(u32::MAX);
                match &child[..] {
                    [single] if is_single(single) && !back => {
                        let (set, then) = (self.set(single), self.first(rest, back));
                        self.add(Step::Run { set, min: *min, max, lazy: *lazy, then });
                    }
                    _ => self.repeat(child, *min, max, *lazy, back),
                }
            }
            _ => {}
        }
    }

    fn same(&mut self, groups: Vec<u32>, back: bool) {
        self.program.same.push(groups);
        self.add(Step::Same { groups: self.program.same.len() as u32 - 1, back });
    }

    fn branches(&mut self, branches: &[Vec<Node>], back: bool) {
        let mut ends = Vec::new();
        for (at, branch) in branches.iter().enumerate() {
            if at + 1 == branches.len() {
                self.sequence(branch, back);
                break;
            }
            let first = self.first(branch, back);
            let attempt = self.add(Step::Try { other: 0, first });
            self.sequence(branch, back);
            ends.push(self.add(Step::Jump(0)));
            self.program.steps[attempt] = Step::Try { other: self.here(), first };
        }
        let end = self.here();
        for jump in ends {
            self.program.steps[jump] = Step::Jump(end);
        }
    }

    fn repeat(&mut self, child: &[Node], min: u32, max: u32, lazy: bool, back: bool) {
        let id = self.program.loops.len();
        let first = self.first(child, back);
        self.program.loops.push(Loop { min, max, lazy, groups: NO_GROUPS, first, test: self.here() + 1, exit: 0 });
        self.add(Step::LoopStart(id as u32));
        self.add(Step::LoopTest(id as u32));
        self.add(Step::LoopEnter(id as u32));
        let outside = core::mem::replace(&mut self.groups, NO_GROUPS);
        self.sequence(child, back);
        self.add(Step::LoopEnd(id as u32));
        let exit = self.here();
        let known = &mut self.program.loops[id];
        (known.groups, known.exit) = (self.groups, exit);
        self.groups = (outside.0.min(self.groups.0), outside.1.max(self.groups.1));
    }
}

/// Whether the node stands for exactly one character.
fn is_single(node: &Node) -> bool {
    matches!(node, Node::Literal(_) | Node::LiteralI(..) | Node::CharClass { .. } | Node::Dot
        | Node::Word | Node::NotWord | Node::Digit | Node::NotDigit | Node::Whitespace | Node::NotWhitespace)
}
