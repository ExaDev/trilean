//! Reading a pattern as an unflagged ECMAScript `RegExp` does: the grammar of the specification with its Annex B additions, over UTF-16 code units.

use std::ops::Range;

use super::EcmaScriptError;
use crate::ast::CharRange;
use crate::parser::{MAX_NESTING_DEPTH, MAX_PATTERN_UNITS};
use crate::shorthand::{ShorthandClassLetter, ecmascript_member_ranges, normalise};

/// A node of a pattern, with the modifiers in force where it stands already applied to it.
#[derive(Clone, Debug)]
pub(super) enum Node {
    Empty,
    Char {
        unit: u16,
        ignore_case: bool,
    },
    /// The code units in `ranges` (ascending and merged), or every other one when `negated`.
    Class {
        ranges: Vec<CharRange>,
        negated: bool,
        ignore_case: bool,
    },
    LineStart {
        multiline: bool,
    },
    LineEnd {
        multiline: bool,
    },
    WordBoundary {
        negated: bool,
    },
    /// A capturing group, numbered from zero in the order the groups open.
    Capture {
        index: usize,
        body: Box<Node>,
    },
    Look {
        behind: bool,
        negated: bool,
        body: Box<Node>,
    },
    /// The text of whichever of `groups` has captured: more than one only for a name that several alternatives give.
    BackReference {
        groups: Vec<usize>,
        ignore_case: bool,
    },
    Concat(Vec<Node>),
    Alternation(Vec<Node>),
    Repeat {
        body: Box<Node>,
        min: u32,
        max: Option<u32>,
        greedy: bool,
        /// The groups inside `body`, which each repetition starts with unset.
        captures: Range<usize>,
    },
}

pub(super) struct Parsed {
    pub node: Node,
    /// The number of capturing groups.
    pub groups: usize,
}

#[derive(Clone, Copy, Default)]
struct Flags {
    ignore_case: bool,
    multiline: bool,
    dot_all: bool,
}

enum ClassAtom {
    Single(u16),
    Set(Vec<CharRange>),
}

impl ClassAtom {
    fn ranges(self) -> Vec<CharRange> {
        match self {
            Self::Single(unit) => vec![single(unit)],
            Self::Set(ranges) => ranges,
        }
    }
}

fn single(unit: u16) -> CharRange {
    CharRange {
        from: unit,
        to: unit,
    }
}

const fn ascii(byte: u8) -> u16 {
    byte as u16
}

fn as_ascii(unit: u16) -> Option<u8> {
    u8::try_from(unit).ok().filter(u8::is_ascii)
}

/// The code units that end a line: LF, CR, LS and PS.
pub(super) const LINE_TERMINATORS: [CharRange; 3] = [
    CharRange {
        from: 0x0A,
        to: 0x0A,
    },
    CharRange {
        from: 0x0D,
        to: 0x0D,
    },
    CharRange {
        from: 0x2028,
        to: 0x2029,
    },
];

/// Whether a code point may start a group name (`start`) or continue one. None for a character outside ASCII that is not a letter: telling those apart needs the Unicode identifier tables.
fn is_name_character(point: u32, start: bool) -> Option<bool> {
    let character = char::from_u32(point);
    match character {
        None => Some(false),
        Some(character) if character.is_ascii() => Some(
            character == '$'
                || character == '_'
                || character.is_ascii_alphabetic()
                || (!start && character.is_ascii_digit()),
        ),
        // The zero width non-joiner and joiner continue a name.
        Some('\u{200C}' | '\u{200D}') => Some(!start),
        Some(character) if character.is_alphabetic() => Some(true),
        Some(_) => None,
    }
}

struct Parser<'a> {
    pattern: &'a [u16],
    pos: usize,
    depth: usize,
    /// The number of the next capturing group to open.
    next_group: usize,
    /// The number of capturing groups in the whole pattern, which decides whether `\2` is a backreference.
    groups: usize,
    /// Every group name in the pattern with its group's number.
    names: Vec<(Vec<u32>, usize)>,
    /// Whether the pattern has a named group anywhere, which makes `\k` a reference.
    named: bool,
    flags: Flags,
}

/// The names of the groups inside one part of a pattern, which two parts of one alternative may not share.
type Names = Vec<Vec<u32>>;

type Result<T> = std::result::Result<T, EcmaScriptError>;

impl<'a> Parser<'a> {
    fn new(pattern: &'a [u16]) -> Self {
        Self {
            pattern,
            pos: 0,
            depth: 0,
            next_group: 0,
            groups: 0,
            names: Vec::new(),
            named: false,
            flags: Flags::default(),
        }
    }

    fn invalid<T>(&self, index: usize, reason: &'static str) -> Result<T> {
        Err(EcmaScriptError::Invalid { index, reason })
    }

    fn peek(&self) -> Option<u16> {
        self.pattern.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u16> {
        self.pattern.get(self.pos + offset).copied()
    }

    fn peek_is(&self, offset: usize, byte: u8) -> bool {
        self.peek_at(offset) == Some(ascii(byte))
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek_is(0, byte);
        if found {
            self.pos += 1;
        }
        found
    }

    /// Counts the capturing groups and collects their names before the pattern is read, since an escape may refer to a group that opens after it.
    fn scan_groups(&mut self) {
        let mut in_class = false;
        let mut at = 0;
        while let Some(&unit) = self.pattern.get(at) {
            match as_ascii(unit) {
                Some(b'\\') => at += 1,
                Some(b'[') => in_class = true,
                Some(b']') => in_class = false,
                Some(b'(') if !in_class => {
                    self.pos = at + 1;
                    if !self.eat(b'?') {
                        self.groups += 1;
                    } else if self.eat(b'<') && !self.peek_is(0, b'=') && !self.peek_is(0, b'!') {
                        self.named = true;
                        // A name that does not read is refused where the group is read.
                        if let Ok(name) = self.group_name() {
                            self.names.push((name, self.groups));
                        }
                        self.groups += 1;
                    }
                }
                _ => {}
            }
            at += 1;
        }
        self.pos = 0;
    }

    fn hex(&self, from: usize, count: usize) -> Option<u32> {
        let digits = self.pattern.get(from..from.checked_add(count)?)?;
        digits.iter().try_fold(0u32, |value, &unit| {
            let digit = char::from(as_ascii(unit)?).to_digit(16)?;
            value.checked_mul(16)?.checked_add(digit)
        })
    }

    /// The code point of the `\u` escape inside a group name, the cursor being after the `u`: `\uHHHH`, a pair of those for a surrogate pair, or `\u{H...}`.
    fn name_escape(&mut self) -> Option<u32> {
        if self.eat(b'{') {
            let start = self.pos;
            while self.peek().is_some_and(|unit| unit != ascii(b'}')) {
                self.pos += 1;
            }
            let count = self.pos - start;
            let point = self.hex(start, count).filter(|_| count > 0)?;
            self.eat(b'}')
                .then_some(point)
                .filter(|&point| point <= 0x0010_FFFF)
        } else {
            let lead = self.hex(self.pos, 4)?;
            self.pos += 4;
            if (0xD800..0xDC00).contains(&lead)
                && self.peek_is(0, b'\\')
                && self.peek_is(1, b'u')
                && let Some(trail) = self.hex(self.pos + 2, 4)
                && (0xDC00..0xE000).contains(&trail)
            {
                self.pos += 6;
                return Some(0x10000 + ((lead - 0xD800) << 10) + (trail - 0xDC00));
            }
            Some(lead)
        }
    }

    /// A group name and the `>` that closes it, the cursor being after the `<`.
    fn group_name(&mut self) -> Result<Vec<u32>> {
        let mut name = Vec::new();
        loop {
            let at = self.pos;
            let Some(unit) = self.peek() else {
                return self.invalid(at, "unterminated group name");
            };
            self.pos += 1;
            if unit == ascii(b'>') {
                if name.is_empty() {
                    return self.invalid(at, "empty group name");
                }
                return Ok(name);
            }
            let point = if unit == ascii(b'\\') {
                let Some(point) = self.eat(b'u').then(|| self.name_escape()).flatten() else {
                    return self.invalid(at, "invalid escape in a group name");
                };
                point
            } else if (0xD800..0xDC00).contains(&unit)
                && let Some(trail) = self.peek().filter(|t| (0xDC00..0xE000).contains(t))
            {
                self.pos += 1;
                0x10000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(trail) - 0xDC00)
            } else {
                u32::from(unit)
            };
            match is_name_character(point, name.is_empty()) {
                Some(true) => name.push(point),
                Some(false) => return self.invalid(at, "invalid group name"),
                None => {
                    return Err(EcmaScriptError::Limit {
                        index: at,
                        reason: "a group name holds a character outside ASCII that is not a letter",
                    });
                }
            }
        }
    }

    fn disjunction(&mut self) -> Result<(Node, Names)> {
        let (first, mut names) = self.alternative()?;
        let mut branches = vec![first];
        while self.eat(b'|') {
            let (branch, more) = self.alternative()?;
            branches.push(branch);
            for name in more {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        let node = if branches.len() == 1 {
            branches.remove(0)
        } else {
            Node::Alternation(branches)
        };
        Ok((node, names))
    }

    fn alternative(&mut self) -> Result<(Node, Names)> {
        let mut terms = Vec::new();
        let mut names = Names::new();
        while self
            .peek()
            .is_some_and(|unit| unit != ascii(b'|') && unit != ascii(b')'))
        {
            let start = self.pos;
            let (term, more) = self.term()?;
            for name in more {
                if names.contains(&name) {
                    return self.invalid(start, "duplicate group name");
                }
                names.push(name);
            }
            terms.push(term);
        }
        let node = match terms.len() {
            0 => Node::Empty,
            1 => terms.remove(0),
            _ => Node::Concat(terms),
        };
        Ok((node, names))
    }

    /// The shape `{min}`, `{min,}` or `{min,max}` at the cursor: the bounds and where it ends. Anything else that starts with `{` is a literal brace.
    fn braced(&self) -> Option<(u64, Option<u64>, usize)> {
        let number = |from: usize| {
            let mut at = from;
            let mut value = 0u64;
            while let Some(digit) = self
                .pattern
                .get(at)
                .and_then(|&unit| as_ascii(unit))
                .filter(u8::is_ascii_digit)
            {
                value = value
                    .saturating_mul(10)
                    .saturating_add(u64::from(digit - b'0'));
                at += 1;
            }
            (at > from).then_some((value, at))
        };
        if !self.peek_is(0, b'{') {
            return None;
        }
        let (min, mut at) = number(self.pos + 1)?;
        let mut max = Some(min);
        if self.pattern.get(at) == Some(&ascii(b',')) {
            at += 1;
            max = match number(at) {
                Some((value, end)) => {
                    at = end;
                    Some(value)
                }
                None => None,
            };
        }
        (self.pattern.get(at) == Some(&ascii(b'}'))).then_some((min, max, at + 1))
    }

    /// `body` with the quantifier at the cursor, if there is one. `first_group` is the number of the next group when `body` started.
    fn quantified(&mut self, body: Node, first_group: usize) -> Result<Node> {
        let start = self.pos;
        let (min, max) = if self.eat(b'*') {
            (0, None)
        } else if self.eat(b'+') {
            (1, None)
        } else if self.eat(b'?') {
            (0, Some(1))
        } else if let Some((min, max, end)) = self.braced() {
            if max.is_some_and(|max| max < min) {
                return self.invalid(start, "numbers out of order in {} quantifier");
            }
            self.pos = end;
            (min, max)
        } else {
            return Ok(body);
        };
        let greedy = !self.eat(b'?');
        let count = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
        Ok(Node::Repeat {
            body: Box::new(body),
            min: count(min),
            max: max.and_then(|max| u32::try_from(max).ok()),
            greedy,
            captures: first_group..self.next_group,
        })
    }

    /// One term: an assertion, or an atom with its quantifier. A quantifier where a term must start has nothing to repeat.
    fn term(&mut self) -> Result<(Node, Names)> {
        let start = self.pos;
        let first_group = self.next_group;
        let Some(unit) = self.peek() else {
            return self.invalid(start, "unexpected end of pattern");
        };
        self.pos += 1;
        let atom = match as_ascii(unit) {
            Some(b'^') => {
                let multiline = self.flags.multiline;
                return Ok((Node::LineStart { multiline }, Names::new()));
            }
            Some(b'$') => {
                let multiline = self.flags.multiline;
                return Ok((Node::LineEnd { multiline }, Names::new()));
            }
            Some(b'.') => Node::Class {
                ranges: if self.flags.dot_all {
                    Vec::new()
                } else {
                    LINE_TERMINATORS.to_vec()
                },
                negated: true,
                ignore_case: false,
            },
            Some(b'(') => return self.group(start),
            Some(b'[') => self.class(start)?,
            Some(b'\\') => {
                if self.eat(b'b') {
                    return Ok((Node::WordBoundary { negated: false }, Names::new()));
                }
                if self.eat(b'B') {
                    return Ok((Node::WordBoundary { negated: true }, Names::new()));
                }
                self.atom_escape(start)?
            }
            Some(b'*' | b'+' | b'?') => return self.invalid(start, "nothing to repeat"),
            Some(b'{') => {
                self.pos = start;
                if self.braced().is_some() {
                    return self.invalid(start, "nothing to repeat");
                }
                self.pos = start + 1;
                self.literal(unit)
            }
            _ => self.literal(unit),
        };
        Ok((self.quantified(atom, first_group)?, Names::new()))
    }

    fn literal(&self, unit: u16) -> Node {
        Node::Char {
            unit,
            ignore_case: self.flags.ignore_case,
        }
    }

    fn set(&self, letter: ShorthandClassLetter) -> Node {
        Node::Class {
            ranges: normalise(&ecmascript_member_ranges(letter)),
            negated: false,
            ignore_case: self.flags.ignore_case,
        }
    }

    /// The group whose `(` is behind the cursor, with its quantifier.
    fn group(&mut self, start: usize) -> Result<(Node, Names)> {
        let first_group = self.next_group;
        if self.depth >= MAX_NESTING_DEPTH {
            return Err(EcmaScriptError::Limit {
                index: start,
                reason: "groups are nested too deeply",
            });
        }
        self.depth += 1;
        let outer = self.flags;
        let mut name = None;
        let mut look = None;
        let mut capture = None;
        if !self.eat(b'?') {
            capture = Some(self.next_group);
            self.next_group += 1;
        } else if self.eat(b'=') {
            look = Some((false, false));
        } else if self.eat(b'!') {
            look = Some((false, true));
        } else if self.eat(b'<') {
            if self.eat(b'=') {
                look = Some((true, false));
            } else if self.eat(b'!') {
                look = Some((true, true));
            } else {
                name = Some(self.group_name()?);
                capture = Some(self.next_group);
                self.next_group += 1;
            }
        } else if !self.eat(b':') {
            self.modifiers(start)?;
        }
        let (body, mut names) = self.disjunction()?;
        if !self.eat(b')') {
            return self.invalid(start, "unterminated group");
        }
        self.flags = outer;
        self.depth -= 1;
        if let Some(name) = name {
            if names.contains(&name) {
                return self.invalid(start, "duplicate group name");
            }
            names.push(name);
        }
        let node = match (look, capture) {
            (Some((behind, negated)), _) => {
                let node = Node::Look {
                    behind,
                    negated,
                    body: Box::new(body),
                };
                // Annex B lets a lookahead be repeated, and never a lookbehind.
                if behind {
                    return Ok((node, names));
                }
                node
            }
            (None, Some(index)) => Node::Capture {
                index,
                body: Box::new(body),
            },
            (None, None) => body,
        };
        Ok((self.quantified(node, first_group)?, names))
    }

    /// The `ims-ims:` of a modifier group, applied to the flags in force.
    fn modifiers(&mut self, start: usize) -> Result<()> {
        let mut seen = [false; 3];
        let mut removing = false;
        loop {
            let Some(letter) = self.peek().and_then(as_ascii) else {
                return self.invalid(start, "invalid group");
            };
            self.pos += 1;
            let flag = match letter {
                b'i' => 0,
                b'm' => 1,
                b's' => 2,
                b'-' if !removing => {
                    removing = true;
                    continue;
                }
                b':' if seen.contains(&true) => return Ok(()),
                _ => return self.invalid(start, "invalid group"),
            };
            if seen[flag] {
                return self.invalid(start, "repeated modifier flag");
            }
            seen[flag] = true;
            let value = !removing;
            match flag {
                0 => self.flags.ignore_case = value,
                1 => self.flags.multiline = value,
                _ => self.flags.dot_all = value,
            }
        }
    }

    /// The escape after a backslash outside a class, `\b` and `\B` aside.
    fn atom_escape(&mut self, backslash: usize) -> Result<Node> {
        let Some(unit) = self.peek() else {
            return self.invalid(backslash, "\\ at end of pattern");
        };
        if let Some(letter) = ShorthandClassLetter::from_unit(unit) {
            self.pos += 1;
            return Ok(self.set(letter));
        }
        match as_ascii(unit) {
            Some(b'1'..=b'9') => {
                let mut end = self.pos;
                let mut number = 0usize;
                while let Some(digit) = self
                    .pattern
                    .get(end)
                    .and_then(|&unit| as_ascii(unit))
                    .filter(u8::is_ascii_digit)
                {
                    number = number
                        .saturating_mul(10)
                        .saturating_add(usize::from(digit - b'0'));
                    end += 1;
                }
                // A number no greater than the pattern's groups refers to one; any other is read again as an octal or identity escape.
                if number <= self.groups {
                    self.pos = end;
                    return Ok(Node::BackReference {
                        groups: vec![number - 1],
                        ignore_case: self.flags.ignore_case,
                    });
                }
                let unit = self.character_escape(backslash)?;
                Ok(self.literal(unit))
            }
            // `\c` without a letter after it is a backslash followed by a `c`.
            Some(b'c') => match self.peek_at(1).and_then(as_ascii) {
                Some(letter) if letter.is_ascii_alphabetic() => {
                    self.pos += 2;
                    Ok(self.literal(u16::from(letter % 32)))
                }
                _ => Ok(self.literal(ascii(b'\\'))),
            },
            Some(b'k') if self.named => {
                self.pos += 1;
                if !self.eat(b'<') {
                    return self.invalid(backslash, "invalid named reference");
                }
                let name = self.group_name()?;
                let groups: Vec<usize> = self
                    .names
                    .iter()
                    .filter(|(known, _)| *known == name)
                    .map(|&(_, group)| group)
                    .collect();
                if groups.is_empty() {
                    return self.invalid(backslash, "invalid named capture referenced");
                }
                Ok(Node::BackReference {
                    groups,
                    ignore_case: self.flags.ignore_case,
                })
            }
            _ => {
                let unit = self.character_escape(backslash)?;
                Ok(self.literal(unit))
            }
        }
    }

    /// The code unit an escape stands for, the cursor being after the backslash: a control escape, `\0` and the legacy octals, `\xHH`, `\uHHHH`, and otherwise the character itself.
    fn character_escape(&mut self, backslash: usize) -> Result<u16> {
        let Some(unit) = self.peek() else {
            return self.invalid(backslash, "\\ at end of pattern");
        };
        self.pos += 1;
        Ok(match as_ascii(unit) {
            Some(b'f') => 0x0C,
            Some(b'n') => 0x0A,
            Some(b'r') => 0x0D,
            Some(b't') => 0x09,
            Some(b'v') => 0x0B,
            Some(digit @ b'0'..=b'7') => {
                let mut value = u16::from(digit - b'0');
                for _ in 0..2 {
                    let Some(next) = self
                        .peek()
                        .and_then(as_ascii)
                        .filter(|next| (b'0'..=b'7').contains(next))
                    else {
                        break;
                    };
                    let longer = value * 8 + u16::from(next - b'0');
                    if longer > 0o377 {
                        break;
                    }
                    value = longer;
                    self.pos += 1;
                }
                value
            }
            Some(letter @ (b'x' | b'u')) => {
                let count = if letter == b'x' { 2 } else { 4 };
                match self
                    .hex(self.pos, count)
                    .and_then(|value| u16::try_from(value).ok())
                {
                    Some(value) => {
                        self.pos += count;
                        value
                    }
                    None => unit,
                }
            }
            _ => unit,
        })
    }

    fn class_atom(&mut self) -> Result<ClassAtom> {
        let start = self.pos;
        let Some(unit) = self.peek() else {
            return self.invalid(start, "unterminated character class");
        };
        self.pos += 1;
        if unit != ascii(b'\\') {
            return Ok(ClassAtom::Single(unit));
        }
        let Some(escaped) = self.peek() else {
            return self.invalid(start, "\\ at end of pattern");
        };
        if let Some(letter) = ShorthandClassLetter::from_unit(escaped) {
            self.pos += 1;
            return Ok(ClassAtom::Set(ecmascript_member_ranges(letter)));
        }
        Ok(ClassAtom::Single(match as_ascii(escaped) {
            Some(b'b') => {
                self.pos += 1;
                0x08
            }
            // In a class a digit or an underscore is a control letter too, and `\c` before anything else is a backslash followed by a `c`.
            Some(b'c') => match self.peek_at(1).and_then(as_ascii) {
                Some(letter) if letter.is_ascii_alphanumeric() || letter == b'_' => {
                    self.pos += 2;
                    u16::from(letter % 32)
                }
                _ => ascii(b'\\'),
            },
            Some(b'k') if self.named => return self.invalid(start, "invalid escape"),
            _ => self.character_escape(start)?,
        }))
    }

    /// The class whose `[` is behind the cursor.
    fn class(&mut self, start: usize) -> Result<Node> {
        let negated = self.eat(b'^');
        let mut ranges = Vec::new();
        loop {
            if self.peek().is_none() {
                return self.invalid(start, "unterminated character class");
            }
            if self.eat(b']') {
                break;
            }
            let first = self.class_atom()?;
            if !(self.peek_is(0, b'-') && self.peek_at(1).is_some_and(|unit| unit != ascii(b']'))) {
                ranges.extend(first.ranges());
                continue;
            }
            let hyphen = self.pos;
            self.pos += 1;
            match (first, self.class_atom()?) {
                (ClassAtom::Single(from), ClassAtom::Single(to)) => {
                    if from > to {
                        return self.invalid(hyphen, "range out of order in character class");
                    }
                    ranges.push(CharRange { from, to });
                }
                // A range with a set at either end is no range: it is the two ends and the hyphen.
                (first, last) => {
                    ranges.extend(first.ranges());
                    ranges.push(single(ascii(b'-')));
                    ranges.extend(last.ranges());
                }
            }
        }
        Ok(Node::Class {
            ranges: normalise(&ranges),
            negated,
            ignore_case: self.flags.ignore_case,
        })
    }
}

pub(super) fn parse(pattern: &[u16]) -> Result<Parsed> {
    if pattern.len() > MAX_PATTERN_UNITS {
        return Err(EcmaScriptError::Limit {
            index: 0,
            reason: "the pattern is longer than the limit",
        });
    }
    let mut parser = Parser::new(pattern);
    parser.scan_groups();
    let (node, _) = parser.disjunction()?;
    if parser.peek().is_some() {
        return parser.invalid(parser.pos, "unmatched )");
    }
    Ok(Parsed {
        node,
        groups: parser.next_group,
    })
}
