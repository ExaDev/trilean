//! The backtracking machine for the patterns a finite automaton cannot express. Its alternatives are kept on a stack on the heap, so no text is long enough to overflow the call stack, and it recurses only for a lookaround inside a lookaround, which the nesting limit bounds.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use super::EcmaScriptTestError;
use super::parser::{LINE_TERMINATORS, Node};
use crate::ast::CharRange;
use crate::matcher::MAX_WORK;

/// The most alternatives a test may hold still to be tried, which bounds the memory one test takes.
pub const MAX_BACKTRACK_FRAMES: usize = 2_000_000;

const UNSET: usize = usize::MAX;

#[derive(Debug)]
enum Instruction {
    Char {
        unit: u16,
        ignore_case: bool,
        backward: bool,
    },
    Class {
        ranges: Vec<CharRange>,
        negated: bool,
        ignore_case: bool,
        backward: bool,
    },
    BackReference {
        groups: Vec<usize>,
        ignore_case: bool,
        backward: bool,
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
    /// Tries the next instruction first, and `other` if that fails.
    Split {
        other: usize,
    },
    Jump(usize),
    /// Records the position in a capture slot: two for each group, its start and its end.
    Save(usize),
    /// The body is the instructions from the next one to `after`, the last being a `Match`.
    Look {
        negated: bool,
        after: usize,
    },
    RepeatStart(usize),
    /// Decides whether to go round a repetition again or to leave it at `exit`.
    RepeatHead {
        register: usize,
        min: u32,
        max: Option<u32>,
        greedy: bool,
        exit: usize,
    },
    RepeatEnter {
        register: usize,
        captures: Range<usize>,
    },
    RepeatTail {
        register: usize,
        min: u32,
        head: usize,
    },
    Match,
}

/// A pattern compiled for the machine.
#[derive(Debug)]
pub(super) struct Program {
    instructions: Vec<Instruction>,
    groups: usize,
    registers: usize,
}

/// What a repetition has done: the rounds it has completed and where the present one began.
#[derive(Clone, Copy)]
struct Register {
    count: u32,
    start: usize,
}

/// Something to undo or to try when what follows it fails.
enum Frame {
    Resume { pc: usize, pos: usize },
    Capture { slot: usize, value: usize },
    Register { register: usize, value: Register },
}

struct Machine<'a> {
    program: &'a Program,
    text: &'a [u16],
    captures: Vec<usize>,
    registers: Vec<Register>,
    stack: Vec<Frame>,
    steps: u64,
}

/// The code unit that stands for every code unit `unit` matches without regard to case, as ECMAScript's `Canonicalize` gives it with no `u` flag: the upper case when that is one code unit, and never an ASCII one for a unit outside ASCII.
fn canonicalize(unit: u16) -> u16 {
    let Some(character) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    let mut upper = character.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(upper), None) => match u16::try_from(u32::from(upper)) {
            Ok(upper) if unit < 128 || upper >= 128 => upper,
            _ => unit,
        },
        _ => unit,
    }
}

/// For each canonical code unit, the others that stand with it.
static FOLDS: LazyLock<HashMap<u16, Vec<u16>>> = LazyLock::new(|| {
    let mut folds: HashMap<u16, Vec<u16>> = HashMap::new();
    for unit in 0..=u16::MAX {
        let canonical = canonicalize(unit);
        if canonical != unit {
            folds.entry(canonical).or_default().push(unit);
        }
    }
    folds
});

fn holds(ranges: &[CharRange], unit: u16) -> bool {
    let after = ranges.partition_point(|range| range.from <= unit);
    after > 0 && unit <= ranges[after - 1].to
}

fn holds_in_any_case(ranges: &[CharRange], unit: u16) -> bool {
    let canonical = canonicalize(unit);
    (canonicalize(canonical) == canonical && holds(ranges, canonical))
        || FOLDS
            .get(&canonical)
            .is_some_and(|others| others.iter().any(|&other| holds(ranges, other)))
}

fn is_word(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

#[derive(Default)]
struct Compiler {
    instructions: Vec<Instruction>,
    registers: usize,
}

impl Compiler {
    fn emit(&mut self, instruction: Instruction) -> usize {
        self.instructions.push(instruction);
        self.instructions.len() - 1
    }

    fn here(&self) -> usize {
        self.instructions.len()
    }

    /// Emits `node`, which reads the text leftwards when `backward`, as the body of a lookbehind does.
    fn node(&mut self, node: &Node, backward: bool) {
        match node {
            Node::Empty => {}
            Node::Char { unit, ignore_case } => {
                self.emit(Instruction::Char {
                    unit: *unit,
                    ignore_case: *ignore_case,
                    backward,
                });
            }
            Node::Class {
                ranges,
                negated,
                ignore_case,
            } => {
                self.emit(Instruction::Class {
                    ranges: ranges.clone(),
                    negated: *negated,
                    ignore_case: *ignore_case,
                    backward,
                });
            }
            Node::BackReference {
                groups,
                ignore_case,
            } => {
                self.emit(Instruction::BackReference {
                    groups: groups.clone(),
                    ignore_case: *ignore_case,
                    backward,
                });
            }
            Node::LineStart { multiline } => {
                self.emit(Instruction::LineStart {
                    multiline: *multiline,
                });
            }
            Node::LineEnd { multiline } => {
                self.emit(Instruction::LineEnd {
                    multiline: *multiline,
                });
            }
            Node::WordBoundary { negated } => {
                self.emit(Instruction::WordBoundary { negated: *negated });
            }
            Node::Capture { index, body } => {
                let (first, last) = (2 * index, 2 * index + 1);
                self.emit(Instruction::Save(if backward { last } else { first }));
                self.node(body, backward);
                self.emit(Instruction::Save(if backward { first } else { last }));
            }
            Node::Look {
                behind,
                negated,
                body,
            } => {
                let look = self.emit(Instruction::Match);
                self.node(body, *behind);
                self.emit(Instruction::Match);
                self.instructions[look] = Instruction::Look {
                    negated: *negated,
                    after: self.here(),
                };
            }
            Node::Concat(operands) => {
                if backward {
                    for operand in operands.iter().rev() {
                        self.node(operand, backward);
                    }
                } else {
                    for operand in operands {
                        self.node(operand, backward);
                    }
                }
            }
            Node::Alternation(branches) => {
                let mut ends = Vec::new();
                for (at, branch) in branches.iter().enumerate() {
                    if at + 1 == branches.len() {
                        self.node(branch, backward);
                        break;
                    }
                    let split = self.emit(Instruction::Match);
                    self.node(branch, backward);
                    ends.push(self.emit(Instruction::Match));
                    self.instructions[split] = Instruction::Split { other: self.here() };
                }
                for end in ends {
                    self.instructions[end] = Instruction::Jump(self.here());
                }
            }
            Node::Repeat {
                body,
                min,
                max,
                greedy,
                captures,
            } => {
                if *max == Some(0) {
                    return;
                }
                let register = self.registers;
                self.registers += 1;
                self.emit(Instruction::RepeatStart(register));
                let head = self.emit(Instruction::Match);
                self.emit(Instruction::RepeatEnter {
                    register,
                    captures: 2 * captures.start..2 * captures.end,
                });
                self.node(body, backward);
                self.emit(Instruction::RepeatTail {
                    register,
                    min: *min,
                    head,
                });
                self.instructions[head] = Instruction::RepeatHead {
                    register,
                    min: *min,
                    max: *max,
                    greedy: *greedy,
                    exit: self.here(),
                };
            }
        }
    }
}

impl Program {
    pub(super) fn compile(node: &Node, groups: usize) -> Self {
        let mut compiler = Compiler::default();
        compiler.node(node, false);
        compiler.emit(Instruction::Match);
        Self {
            instructions: compiler.instructions,
            groups,
            registers: compiler.registers,
        }
    }

    pub(super) fn test(&self, text: &[u16]) -> Result<bool, EcmaScriptTestError> {
        let mut machine = Machine {
            program: self,
            text,
            captures: Vec::new(),
            registers: vec![Register { count: 0, start: 0 }; self.registers],
            stack: Vec::new(),
            steps: 0,
        };
        for start in 0..=text.len() {
            machine.spend(2 * self.groups + 1)?;
            machine.captures.clear();
            machine.captures.resize(2 * self.groups, UNSET);
            machine.stack.clear();
            if machine.run(0, start)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl Machine<'_> {
    fn spend(&mut self, steps: usize) -> Result<(), EcmaScriptTestError> {
        self.steps = self.steps.saturating_add(steps as u64);
        if self.steps > MAX_WORK {
            return Err(EcmaScriptTestError::Steps);
        }
        Ok(())
    }

    fn push(&mut self, frame: Frame) -> Result<(), EcmaScriptTestError> {
        if self.stack.len() >= MAX_BACKTRACK_FRAMES {
            return Err(EcmaScriptTestError::Backtracking);
        }
        self.stack.push(frame);
        Ok(())
    }

    fn set_capture(&mut self, slot: usize, value: usize) -> Result<(), EcmaScriptTestError> {
        let old = self.captures[slot];
        if old != value {
            self.push(Frame::Capture { slot, value: old })?;
            self.captures[slot] = value;
        }
        Ok(())
    }

    fn set_register(
        &mut self,
        register: usize,
        value: Register,
    ) -> Result<(), EcmaScriptTestError> {
        self.push(Frame::Register {
            register,
            value: self.registers[register],
        })?;
        self.registers[register] = value;
        Ok(())
    }

    /// Undoes what was done since the stack was `base` deep, as far as the last alternative left to try, which it returns.
    fn backtrack(&mut self, base: usize) -> Option<(usize, usize)> {
        while self.stack.len() > base {
            match self.stack.pop()? {
                Frame::Resume { pc, pos } => return Some((pc, pos)),
                Frame::Capture { slot, value } => self.captures[slot] = value,
                Frame::Register { register, value } => self.registers[register] = value,
            }
        }
        None
    }

    fn boundary(&self, pos: usize) -> bool {
        let word = |at: usize| self.text.get(at).copied().is_some_and(is_word);
        (pos > 0 && word(pos - 1)) != word(pos)
    }

    fn ends_line(&self, at: usize) -> bool {
        holds(&LINE_TERMINATORS, self.text[at])
    }

    /// The next code unit in the direction of reading and the position past it.
    fn next(&self, pos: usize, backward: bool) -> Option<(u16, usize)> {
        if backward {
            let at = pos.checked_sub(1)?;
            Some((self.text[at], at))
        } else {
            Some((*self.text.get(pos)?, pos + 1))
        }
    }

    fn back_reference(
        &mut self,
        pos: usize,
        groups: &[usize],
        ignore_case: bool,
        backward: bool,
    ) -> Result<Option<usize>, EcmaScriptTestError> {
        let captured = groups.iter().find_map(|&group| {
            let (from, to) = (self.captures[2 * group], self.captures[2 * group + 1]);
            (from != UNSET && to != UNSET).then_some(from..to)
        });
        // A group that has captured nothing matches the empty text.
        let Some(captured) = captured else {
            return Ok(Some(pos));
        };
        let length = captured.len();
        let start = if backward {
            pos.checked_sub(length)
        } else {
            Some(pos).filter(|pos| pos + length <= self.text.len())
        };
        let Some(start) = start else {
            return Ok(None);
        };
        self.spend(length)?;
        let same = self.text[captured]
            .iter()
            .zip(&self.text[start..start + length])
            .all(|(&a, &b)| a == b || (ignore_case && canonicalize(a) == canonicalize(b)));
        Ok(same.then_some(if backward { start } else { start + length }))
    }

    /// Runs a lookaround's body at `pos`, keeping what it captured when it is not negated and it matched.
    fn look(
        &mut self,
        body: usize,
        pos: usize,
        negated: bool,
    ) -> Result<bool, EcmaScriptTestError> {
        let base = self.stack.len();
        self.spend(self.captures.len())?;
        let before = self.captures.clone();
        let found = self.run(body, pos)?;
        if found && !negated {
            // A lookaround is not gone back into, so its alternatives are dropped, and what it captured is kept, to be undone only with what came before it.
            self.stack.truncate(base);
            for (slot, &old) in before.iter().enumerate() {
                if self.captures[slot] != old {
                    self.push(Frame::Capture { slot, value: old })?;
                }
            }
        } else {
            while self.backtrack(base).is_some() {}
        }
        Ok(found != negated)
    }

    fn run(&mut self, pc: usize, pos: usize) -> Result<bool, EcmaScriptTestError> {
        let program = self.program;
        let base = self.stack.len();
        let (mut pc, mut pos) = (pc, pos);
        loop {
            self.spend(1)?;
            let matched = match &program.instructions[pc] {
                Instruction::Match => return Ok(true),
                Instruction::Char {
                    unit,
                    ignore_case,
                    backward,
                } => match self.next(pos, *backward) {
                    Some((found, after))
                        if found == *unit
                            || (*ignore_case && canonicalize(found) == canonicalize(*unit)) =>
                    {
                        pos = after;
                        pc += 1;
                        true
                    }
                    _ => false,
                },
                Instruction::Class {
                    ranges,
                    negated,
                    ignore_case,
                    backward,
                } => match self.next(pos, *backward) {
                    Some((found, after))
                        if *negated
                            != if *ignore_case {
                                holds_in_any_case(ranges, found)
                            } else {
                                holds(ranges, found)
                            } =>
                    {
                        pos = after;
                        pc += 1;
                        true
                    }
                    _ => false,
                },
                Instruction::BackReference {
                    groups,
                    ignore_case,
                    backward,
                } => match self.back_reference(pos, groups, *ignore_case, *backward)? {
                    Some(after) => {
                        pos = after;
                        pc += 1;
                        true
                    }
                    None => false,
                },
                Instruction::LineStart { multiline } => {
                    pc += 1;
                    pos == 0 || (*multiline && self.ends_line(pos - 1))
                }
                Instruction::LineEnd { multiline } => {
                    pc += 1;
                    pos == self.text.len() || (*multiline && self.ends_line(pos))
                }
                Instruction::WordBoundary { negated } => {
                    pc += 1;
                    self.boundary(pos) != *negated
                }
                Instruction::Split { other } => {
                    self.push(Frame::Resume { pc: *other, pos })?;
                    pc += 1;
                    true
                }
                Instruction::Jump(to) => {
                    pc = *to;
                    true
                }
                Instruction::Save(slot) => {
                    self.set_capture(*slot, pos)?;
                    pc += 1;
                    true
                }
                Instruction::Look { negated, after } => {
                    let held = self.look(pc + 1, pos, *negated)?;
                    pc = *after;
                    held
                }
                Instruction::RepeatStart(register) => {
                    self.set_register(*register, Register { count: 0, start: 0 })?;
                    pc += 1;
                    true
                }
                Instruction::RepeatHead {
                    register,
                    min,
                    max,
                    greedy,
                    exit,
                } => {
                    let count = self.registers[*register].count;
                    if *max == Some(count) {
                        pc = *exit;
                    } else if count < *min {
                        pc += 1;
                    } else if *greedy {
                        self.push(Frame::Resume { pc: *exit, pos })?;
                        pc += 1;
                    } else {
                        self.push(Frame::Resume { pc: pc + 1, pos })?;
                        pc = *exit;
                    }
                    true
                }
                Instruction::RepeatEnter { register, captures } => {
                    let count = self.registers[*register].count;
                    self.set_register(*register, Register { count, start: pos })?;
                    self.spend(captures.len())?;
                    for slot in captures.clone() {
                        self.set_capture(slot, UNSET)?;
                    }
                    pc += 1;
                    true
                }
                Instruction::RepeatTail {
                    register,
                    min,
                    head,
                } => {
                    let Register { count, start } = self.registers[*register];
                    // A round beyond the fewest required that consumed nothing fails, or the repetition would never end.
                    if count >= *min && pos == start {
                        false
                    } else {
                        self.set_register(
                            *register,
                            Register {
                                count: count.saturating_add(1),
                                start,
                            },
                        )?;
                        pc = *head;
                        true
                    }
                }
            };
            if !matched {
                match self.backtrack(base) {
                    Some((resumed, at)) => {
                        pc = resumed;
                        pos = at;
                    }
                    None => return Ok(false),
                }
            }
        }
    }
}
