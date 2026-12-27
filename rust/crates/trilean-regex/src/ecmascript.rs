//! The whole pattern language of an unflagged ECMAScript `RegExp`, answering only whether a text matches, as `new RegExp(pattern).test(text)` does.
//!
//! The grammar is the specification's with the additions of its Annex B, which every engine that runs web code reads: capturing, named and non-capturing groups, lookahead and lookbehind, backreferences, `\b` and `\B`, lazy quantifiers, the legacy octal and identity escapes, and the `(?ims-ims:...)` modifiers. It is a different language from the portable grammar of the rest of this crate, which is a regular one that means the same in a database's engine: here a pattern means what JavaScript says it means.
//!
//! A pattern with no backreference, lookaround, word boundary or case-insensitive or multiline part is a regular one, and is run by the linear matcher. Any other is run by a backtracking machine whose stack is on the heap and whose work is bounded: a test that would take more than `MAX_WORK` steps or `MAX_BACKTRACK_FRAMES` pending alternatives returns an error, where a JavaScript engine would keep running.

mod parser;
mod vm;

use std::fmt;

use crate::ast::{CharClassNode, RegexNode};
use crate::error::RegexInputError;
use crate::matcher::{CompiledPattern, MAX_INPUT_UNITS, MAX_STATES, MAX_WORK, states_of};
use parser::Node;
use vm::Program;

pub use vm::MAX_BACKTRACK_FRAMES;

/// Why a pattern does not compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EcmaScriptError {
    /// `new RegExp(pattern)` refuses the pattern with a `SyntaxError`.
    Invalid {
        /// The offset in the pattern, in UTF-16 code units, where reading stopped.
        index: usize,
        /// What is wrong there.
        reason: &'static str,
    },
    /// The pattern is past a limit of this engine, whether or not a JavaScript engine would read it: its length, how deeply its groups nest, or a group name holding a character outside ASCII that is not a letter.
    Limit {
        /// The offset in the pattern, in UTF-16 code units.
        index: usize,
        /// The limit.
        reason: &'static str,
    },
}

impl fmt::Display for EcmaScriptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid { index, reason } => {
                write!(
                    formatter,
                    "invalid regular expression at index {index}: {reason}"
                )
            }
            Self::Limit { index, reason } => write!(
                formatter,
                "regular expression past a limit of this engine at index {index}: {reason}"
            ),
        }
    }
}

impl std::error::Error for EcmaScriptError {}

/// Why a compiled pattern gave no answer for a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EcmaScriptTestError {
    /// The text is longer than `MAX_INPUT_UNITS`, or too long for the linear matcher's bound on the pattern's work.
    Input(RegexInputError),
    /// The test took `MAX_WORK` steps without deciding.
    Steps,
    /// The test held `MAX_BACKTRACK_FRAMES` alternatives still to be tried.
    Backtracking,
}

impl fmt::Display for EcmaScriptTestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(error) => error.fmt(formatter),
            Self::Steps => write!(formatter, "the test took more than {MAX_WORK} steps"),
            Self::Backtracking => write!(
                formatter,
                "the test held more than {MAX_BACKTRACK_FRAMES} alternatives still to be tried"
            ),
        }
    }
}

impl std::error::Error for EcmaScriptTestError {}

#[derive(Debug)]
enum Engine {
    Linear(CompiledPattern),
    Backtracking(Program),
}

/// A compiled ECMAScript pattern, ready to test any number of texts.
#[derive(Debug)]
pub struct EcmaScriptPattern {
    engine: Engine,
}

impl EcmaScriptPattern {
    /// Whether the pattern matches somewhere in `text`, read as UTF-16 code units.
    ///
    /// # Errors
    ///
    /// `EcmaScriptTestError` when the text or the work it takes is past a limit.
    pub fn test(&self, text: &str) -> Result<bool, EcmaScriptTestError> {
        self.test_utf16(&text.encode_utf16().collect::<Vec<u16>>())
    }

    /// `test` for a text that is already code units, which may hold an unpaired surrogate.
    ///
    /// # Errors
    ///
    /// `EcmaScriptTestError` when the text or the work it takes is past a limit.
    pub fn test_utf16(&self, text: &[u16]) -> Result<bool, EcmaScriptTestError> {
        if text.len() > MAX_INPUT_UNITS {
            return Err(EcmaScriptTestError::Input(RegexInputError::too_long(
                text.len(),
            )));
        }
        match &self.engine {
            Engine::Linear(compiled) => compiled
                .test_utf16(text)
                .map_err(EcmaScriptTestError::Input),
            Engine::Backtracking(program) => program.test(text),
        }
    }
}

/// The node of the linear matcher that accepts the same texts as `node`, or None when `node` holds something a finite automaton of this crate cannot express. Captures and laziness change only what is captured and which match is found first, never whether there is one, so they are dropped.
fn lower(node: &Node) -> Option<RegexNode> {
    Some(match node {
        Node::Empty => RegexNode::Concat(Vec::new()),
        Node::Char {
            unit,
            ignore_case: false,
        } => RegexNode::Literal { code_unit: *unit },
        Node::Class {
            ranges,
            negated,
            ignore_case: false,
        } => RegexNode::CharClass(CharClassNode {
            negated: *negated,
            ranges: ranges.clone(),
        }),
        Node::LineStart { multiline: false } => RegexNode::AnchorStart,
        Node::LineEnd { multiline: false } => RegexNode::AnchorEnd,
        Node::Capture { body, .. } => lower(body)?,
        Node::Concat(operands) => {
            RegexNode::Concat(operands.iter().map(lower).collect::<Option<_>>()?)
        }
        Node::Alternation(branches) => {
            RegexNode::Alternation(branches.iter().map(lower).collect::<Option<_>>()?)
        }
        Node::Repeat { body, min, max, .. } => {
            let operand = lower(body)?;
            // An operand of no states matches only the empty text, however often it is repeated, and the compiler would still go once round for each repetition.
            if states_of(&operand) == 0 {
                return Some(RegexNode::Concat(Vec::new()));
            }
            let operand = Box::new(operand);
            match (*min, *max) {
                (0, None) => RegexNode::Star(operand),
                (1, None) => RegexNode::Plus(operand),
                (0, Some(1)) => RegexNode::Optional(operand),
                (min, max) => RegexNode::Repeat { operand, min, max },
            }
        }
        Node::Char { .. }
        | Node::Class { .. }
        | Node::LineStart { .. }
        | Node::LineEnd { .. }
        | Node::WordBoundary { .. }
        | Node::Look { .. }
        | Node::BackReference { .. } => return None,
    })
}

/// Compiles a pattern given as code units, read as `new RegExp(pattern)` reads it with no flags.
///
/// # Errors
///
/// `EcmaScriptError` when the pattern is not an ECMAScript one, or is past a limit of this engine.
pub fn compile_ecmascript_utf16(pattern: &[u16]) -> Result<EcmaScriptPattern, EcmaScriptError> {
    let parsed = parser::parse(pattern)?;
    let linear = lower(&parsed.node).filter(|node| states_of(node) < MAX_STATES as u64);
    let engine = match linear {
        Some(node) => Engine::Linear(CompiledPattern::from_node(&node)),
        None => Engine::Backtracking(Program::compile(&parsed.node, parsed.groups)),
    };
    Ok(EcmaScriptPattern { engine })
}

/// `compile_ecmascript_utf16` for a pattern given as text.
///
/// # Errors
///
/// `EcmaScriptError` when the pattern is not an ECMAScript one, or is past a limit of this engine.
pub fn compile_ecmascript(pattern: &str) -> Result<EcmaScriptPattern, EcmaScriptError> {
    compile_ecmascript_utf16(&pattern.encode_utf16().collect::<Vec<u16>>())
}
