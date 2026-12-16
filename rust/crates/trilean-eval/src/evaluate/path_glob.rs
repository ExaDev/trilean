//! Deterministic non-backtracking POSIX hierarchical path glob matcher.

/// Maximum `(token_count * text_char_count)` work permitted before failing with a domain error.
pub(crate) const MAX_GLOB_WORK: usize = 1_000_000;

/// Errors returned while compiling or matching a path glob pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GlobError {
    /// The pattern is syntactically invalid (`wrong-type` for `textCompare`).
    Syntax(String),
    /// Matching the pattern against the text exceeded [`MAX_GLOB_WORK`] (`domain-error` for `textCompare`).
    WorkBoundExceeded(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ClassItem {
    Single(char),
    Range(char, char),
}

impl ClassItem {
    fn contains(&self, ch: char) -> bool {
        match *self {
            Self::Single(c) => ch == c,
            Self::Range(start, end) => ch >= start && ch <= end,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    /// `**/`: zero or more path segments (`""` or `"<anything>/"`).
    AnySegmentsSlash,
    /// `**`: zero or more characters including `/`.
    AnyChars,
    /// `*`: zero or more characters except `/`.
    SegmentStar,
    /// `?`: one character except `/`.
    SegmentAny,
    /// `[...]`: one character in (or out of) class, never `/`.
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    /// Literal character match.
    Literal(char),
}

fn parse_class(chars: &[char], start: usize) -> Result<(Token, usize), GlobError> {
    let mut index = start + 1;
    let mut negated = false;
    if index < chars.len() && (chars[index] == '!' || chars[index] == '^') {
        negated = true;
        index += 1;
    }
    if index >= chars.len() {
        return Err(GlobError::Syntax(
            "unclosed character class '[' in path glob pattern".to_owned(),
        ));
    }
    if chars[index] == ']' {
        return Err(GlobError::Syntax(
            "empty character class in path glob pattern".to_owned(),
        ));
    }
    let mut items = Vec::new();
    while index < chars.len() {
        let ch = chars[index];
        if ch == ']' {
            if items.is_empty() {
                return Err(GlobError::Syntax(
                    "empty character class in path glob pattern".to_owned(),
                ));
            }
            return Ok((Token::Class { negated, items }, index + 1));
        }
        let first = if ch == '\\' {
            index += 1;
            if index >= chars.len() {
                return Err(GlobError::Syntax(
                    "trailing escape '\\' inside character class in path glob pattern".to_owned(),
                ));
            }
            let escaped = chars[index];
            index += 1;
            escaped
        } else {
            index += 1;
            ch
        };
        if index + 1 < chars.len() && chars[index] == '-' && chars[index + 1] != ']' {
            index += 1;
            let second = if chars[index] == '\\' {
                index += 1;
                if index >= chars.len() {
                    return Err(GlobError::Syntax(
                        "trailing escape '\\' inside character class range".to_owned(),
                    ));
                }
                let escaped = chars[index];
                index += 1;
                escaped
            } else {
                let c = chars[index];
                index += 1;
                c
            };
            if first > second {
                return Err(GlobError::Syntax(format!(
                    "reversed character class range '{first}-{second}' in path glob pattern"
                )));
            }
            items.push(ClassItem::Range(first, second));
        } else {
            items.push(ClassItem::Single(first));
        }
    }
    Err(GlobError::Syntax(
        "unclosed character class '[' in path glob pattern".to_owned(),
    ))
}

fn parse(pattern: &str) -> Result<Vec<Token>, GlobError> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '\\' => {
                index += 1;
                if index >= chars.len() {
                    return Err(GlobError::Syntax(
                        "trailing escape '\\' in path glob pattern".to_owned(),
                    ));
                }
                tokens.push(Token::Literal(chars[index]));
                index += 1;
            }
            '*' => {
                if index + 1 < chars.len() && chars[index + 1] == '*' {
                    if index + 2 < chars.len() && chars[index + 2] == '/' {
                        tokens.push(Token::AnySegmentsSlash);
                        index += 3;
                    } else {
                        tokens.push(Token::AnyChars);
                        index += 2;
                    }
                } else {
                    tokens.push(Token::SegmentStar);
                    index += 1;
                }
            }
            '?' => {
                tokens.push(Token::SegmentAny);
                index += 1;
            }
            '[' => {
                let (token, next_index) = parse_class(&chars, index)?;
                tokens.push(token);
                index = next_index;
            }
            other => {
                tokens.push(Token::Literal(other));
                index += 1;
            }
        }
    }
    Ok(tokens)
}

/// Evaluates whether `text` matches POSIX-style hierarchical glob `pattern`.
pub(crate) fn matches(pattern: &str, text: &str) -> Result<bool, GlobError> {
    let tokens = parse(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    if tokens.len().saturating_mul(n) > MAX_GLOB_WORK {
        return Err(GlobError::WorkBoundExceeded(format!(
            "path glob work {} exceeds the maximum of {MAX_GLOB_WORK}",
            tokens.len().saturating_mul(n)
        )));
    }
    let mut prev = vec![false; n + 1];
    let mut next = vec![false; n + 1];
    prev[0] = true;

    for token in &tokens {
        next.fill(false);
        match token {
            Token::AnySegmentsSlash => {
                let mut active = false;
                for i in 0..=n {
                    if prev[i] {
                        next[i] = true;
                        active = true;
                    } else if i > 0 && active && chars[i - 1] == '/' {
                        next[i] = true;
                    }
                }
            }
            Token::AnyChars => {
                let mut seen = false;
                for i in 0..=n {
                    if prev[i] {
                        seen = true;
                    }
                    next[i] = seen;
                }
            }
            Token::SegmentStar => {
                let mut run = false;
                for i in 0..=n {
                    if i > 0 && chars[i - 1] == '/' {
                        run = false;
                    }
                    if prev[i] {
                        run = true;
                    }
                    next[i] = run;
                }
            }
            Token::SegmentAny => {
                for i in 1..=n {
                    if prev[i - 1] && chars[i - 1] != '/' {
                        next[i] = true;
                    }
                }
            }
            Token::Class { negated, items } => {
                for i in 1..=n {
                    if prev[i - 1] {
                        let ch = chars[i - 1];
                        if ch != '/' {
                            let matched = items.iter().any(|item| item.contains(ch));
                            if matched != *negated {
                                next[i] = true;
                            }
                        }
                    }
                }
            }
            Token::Literal(expected) => {
                for i in 1..=n {
                    if prev[i - 1] && chars[i - 1] == *expected {
                        next[i] = true;
                    }
                }
            }
        }
        std::mem::swap(&mut prev, &mut next);
    }

    Ok(prev[n])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_hierarchical_globs_and_character_classes() {
        assert_eq!(matches("**/*.rs", "lib.rs"), Ok(true));
        assert_eq!(matches("**/*.rs", "src/lib.rs"), Ok(true));
        assert_eq!(matches("**/*.rs", "a/b/lib.rs"), Ok(true));
        assert_eq!(matches("a/**/b", "a/b"), Ok(true));
        assert_eq!(matches("a/**/b", "a/x/y/b"), Ok(true));
        assert_eq!(matches("a/**/b", "a/xb"), Ok(false));
        assert_eq!(matches("src/*.rs", "src/lib.rs"), Ok(true));
        assert_eq!(matches("src/*.rs", "src/nested/lib.rs"), Ok(false));
        assert_eq!(matches("src/[a-c]?.txt", "src/ax.txt"), Ok(true));
        assert_eq!(matches("src/[!a]?.txt", "src/a/.txt"), Ok(false));
        assert_eq!(matches("src/[!a]?.txt", "src/bx.txt"), Ok(true));
        assert_eq!(matches("literal\\*file", "literal*file"), Ok(true));
        assert_eq!(matches("literal\\*file", "literalxfile"), Ok(false));
        assert_eq!(matches("a/**", "a/b/c"), Ok(true));
    }

    #[test]
    fn rejects_invalid_syntax_and_enforces_work_bound() {
        assert!(matches!(matches("[abc", "a"), Err(GlobError::Syntax(_))));
        assert!(matches!(matches("[]", "a"), Err(GlobError::Syntax(_))));
        assert!(matches!(matches("[!]", "a"), Err(GlobError::Syntax(_))));
        assert!(matches!(matches("[z-a]", "m"), Err(GlobError::Syntax(_))));
        assert!(matches!(matches("foo\\", "foo"), Err(GlobError::Syntax(_))));
        let long_pattern = "a".repeat(2_000);
        let long_text = "a".repeat(600);
        assert!(matches!(
            matches(&long_pattern, &long_text),
            Err(GlobError::WorkBoundExceeded(_))
        ));
    }
}
