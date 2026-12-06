//! The npm packages built from Rust, and what is particular to each.

use wasm_npm::{Kind, Package};

const PACKAGES: [Package<'static>; 2] = [
    Package {
        name: "trilean-regex",
        binding: "trilean-regex-wasm",
        glue: "trilean_regex",
        out_dir: "dist",
        kind: Kind::Api,
        measure_cfg: None,
        errors_js: r#"/** A pattern the parser refuses. `message` names the index, the reason, the pattern and a caret under the position. */
export class RegexParseError extends Error {
  constructor(message, pattern, index) {
    super(message);
    this.name = "RegexParseError";
    this.pattern = pattern;
    this.index = index;
  }
}

/** A pattern in the grammar with a construct that means something else in an ECMAScript regular expression. */
export class UnsupportedConstructError extends Error {
  constructor(message, index, construct) {
    super(message);
    this.name = "UnsupportedConstructError";
    this.index = index;
    this.construct = construct;
  }
}

/** A bug in the package: Rust panicked. `message` carries the panic's message and location. The instance that panicked is spent and the panic is to be reported. */
export class InternalError extends Error {
  constructor(message) {
    super(message);
    this.name = "InternalError";
  }
}

/** An input a compiled pattern may not be tested against: it is longer than the limit, or its length allows the pattern's states more work than the limit. `message` names the numbers and echoes no input. */
export class RegexInputError extends Error {
  constructor(message) {
    super(message);
    this.name = "RegexInputError";
  }
}
"#,
        errors_declarations: r#"/** A pattern the parser refuses. `message` names the index, the reason, the pattern and a caret under the position; `index` is the offset in UTF-16 code units into `pattern`. */
export declare class RegexParseError extends Error {
  readonly pattern: string;
  readonly index: number;
  constructor(message: string, pattern: string, index: number);
}

/** A pattern in the grammar with a construct that means something else in an ECMAScript regular expression; `index` is its offset in UTF-16 code units and `construct` its source text. */
export declare class UnsupportedConstructError extends Error {
  readonly index: number;
  readonly construct: string;
  constructor(message: string, index: number, construct: string);
}

/** A bug in the package: Rust panicked. `message` carries the panic's message and location. The instance that panicked is spent and the panic is to be reported. */
export declare class InternalError extends Error {
  constructor(message: string);
}

/** An input a compiled pattern may not be tested against: it is longer than the limit, or its length allows the pattern's states more work than the limit. `message` names the numbers and echoes no input. */
export declare class RegexInputError extends Error {
  constructor(message: string);
}
"#,
    },
    Package {
        name: "trilean",
        binding: "trilean-wasm",
        glue: "trilean_wasm",
        out_dir: "generated",
        kind: Kind::Companion,
        measure_cfg: Some("trilean_measure"),
        errors_js: "",
        errors_declarations: "",
    },
];

/// The package of that name.
pub fn named(name: &str) -> Option<&'static Package<'static>> {
    PACKAGES.iter().find(|package| package.name == name)
}

/// The names of the packages.
pub fn names() -> Vec<&'static str> {
    PACKAGES.iter().map(|package| package.name).collect()
}
