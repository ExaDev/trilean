//! The engine `matches` and `notMatches` read a pattern with.

use crate::evaluation::{IndeterminateCode, IndeterminateReason};

/// An engine for ECMAScript regular expressions, which `matches` and `notMatches` test a text against.
///
/// The pattern is read as `new RegExp(pattern)` reads it, with no flags, and the answer is what `.test(text)` gives.
/// An engine that cannot give that answer (the pattern is not a valid ECMAScript pattern, it uses a construct the
/// engine does not run, or the text is beyond a limit of the engine) returns the reason the comparison is
/// indeterminate, which the evaluator reports unchanged; an engine never throws for a data problem.
pub trait EcmaScriptRegex {
    /// Whether `pattern` matches somewhere in `text`, or why that cannot be answered.
    ///
    /// # Errors
    ///
    /// The indeterminate reason for a pattern or text the engine cannot answer for: `wrong-type` for a pattern it
    /// refuses, `domain-error` for a text past one of its limits, by the convention of the other node rules.
    fn test(&self, pattern: &str, text: &str) -> Result<bool, IndeterminateReason>;
}

/// The engine the evaluator uses unless it is given another: trilean-regex's ECMAScript subset, which accepts only
/// constructs that mean the same as in an unflagged ECMAScript `RegExp`, so every answer it gives is ECMAScript's.
/// It runs every pattern the derived-pattern builders emit. A pattern outside the subset (a lookahead, a
/// backreference, `.`, `\s`) is `wrong-type` with a message that names the problem, where a full ECMAScript engine
/// would answer; a host that needs those supplies [`EcmaScript`], or its own (the host's `RegExp` in a wasm build).
#[derive(Clone, Copy, Debug, Default)]
pub struct EcmaScriptSubset;

impl EcmaScriptRegex for EcmaScriptSubset {
    fn test(&self, pattern: &str, text: &str) -> Result<bool, IndeterminateReason> {
        let compiled = trilean_regex::compile_ecmascript_subset(pattern).map_err(|error| {
            IndeterminateReason {
                code: IndeterminateCode::WrongType,
                message: match error {
                    // The subset's grammar is narrower than ECMAScript's, so a pattern it refuses may still be one ECMAScript reads: the message says which grammar refused it.
                    trilean_regex::EcmaSubsetError::Parse(parse) => {
                        format!("'{pattern}' is not a regular expression pattern this engine reads: {parse}")
                    }
                    unsupported @ trilean_regex::EcmaSubsetError::Unsupported { .. } => {
                        format!("'{pattern}' cannot be tested by this regular expression engine: {unsupported}")
                    }
                },
            }
        })?;
        compiled.test(text).map_err(|error| IndeterminateReason {
            code: IndeterminateCode::DomainError,
            message: format!("the text cannot be tested against '{pattern}': {error}"),
        })
    }
}

/// The whole of an unflagged ECMAScript `RegExp`, run by trilean-regex's `compile_ecmascript`, for a host with no
/// engine of its own that has to answer what JavaScript would. A pattern `new RegExp` refuses is `wrong-type`, in the
/// words the TypeScript evaluator uses. It differs from a JavaScript engine only where it stops: a pattern or a test
/// past one of its limits is `domain-error`. A pattern with a backreference, a lookaround or a word boundary is run
/// by backtracking, whose work is bounded but not linear in the text, so a host that evaluates patterns from a source
/// it does not trust weighs that against [`EcmaScriptSubset`].
#[derive(Clone, Copy, Debug, Default)]
pub struct EcmaScript;

impl EcmaScriptRegex for EcmaScript {
    fn test(&self, pattern: &str, text: &str) -> Result<bool, IndeterminateReason> {
        let compiled = trilean_regex::compile_ecmascript(pattern).map_err(|error| match error {
            trilean_regex::EcmaScriptError::Invalid { .. } => IndeterminateReason {
                code: IndeterminateCode::WrongType,
                message: format!("'{pattern}' is not a valid regular expression pattern"),
            },
            limit @ trilean_regex::EcmaScriptError::Limit { .. } => IndeterminateReason {
                code: IndeterminateCode::DomainError,
                message: format!("'{pattern}' cannot be tested: {limit}"),
            },
        })?;
        compiled.test(text).map_err(|error| IndeterminateReason {
            code: IndeterminateCode::DomainError,
            message: format!("the text cannot be tested against '{pattern}': {error}"),
        })
    }
}
