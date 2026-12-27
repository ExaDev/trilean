//! A portable regular-expression grammar over UTF-16 code units.
//!
//! The grammar is a true regular language, so a pattern means the same wherever it is compiled to: here, in a database's own engine, or in an ECMAScript `RegExp` when `compile_ecmascript_subset` accepts it. The matcher is a Thompson-construction simulation that never backtracks, and reports its work in NFA state visits.
//!
//! Everything is defined over UTF-16 code units, as `String.prototype.charCodeAt` reads a string: an offset in an error counts code units, a character outside the Basic Multilingual Plane is two characters, and an unpaired surrogate is a character like any other. The `_utf16` entry points take code units directly.

#![deny(missing_docs)]

mod ast;
mod ecma;
mod ecmascript;
mod error;
mod matcher;
mod parser;
mod shorthand;

pub use ast::{CharClassNode, CharRange, RegexNode, char_class_matches, range_contains};
pub use ecma::{EcmaSubsetError, compile_ecmascript_subset, compile_ecmascript_subset_utf16};
pub use ecmascript::{
    EcmaScriptError, EcmaScriptPattern, EcmaScriptTestError, MAX_BACKTRACK_FRAMES,
    compile_ecmascript, compile_ecmascript_utf16,
};
pub use error::{InputLimit, RegexInputError, RegexParseError, TestPatternError};
pub use matcher::{
    CompiledPattern, MAX_INPUT_UNITS, MAX_STATES, MAX_WORK, compile_pattern, compile_pattern_utf16,
    test_pattern,
};
pub use parser::{
    MAX_NESTING_DEPTH, MAX_PATTERN_UNITS, check_pattern_length, parse_regex, parse_regex_utf16,
};
pub use shorthand::{ShorthandClassLetter, expand_shorthand_class};
