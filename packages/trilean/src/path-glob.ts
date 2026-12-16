import { type Evaluation, definite, indeterminate } from "./evaluation";

const MAX_GLOB_WORK = 1_000_000;
const ANY_CHARS_TOKEN_LENGTH = 2;
const GLOBSTAR_SLASH_TOKEN_LENGTH = 3;

class PathGlobSyntaxError extends Error {}
class PathGlobWorkError extends Error {}

type ClassItem =
  | { readonly kind: "single"; readonly ch: string }
  | { readonly kind: "range"; readonly start: number; readonly end: number };

type GlobToken =
  | { readonly kind: "anySegmentsSlash" }
  | { readonly kind: "anyChars" }
  | { readonly kind: "segmentStar" }
  | { readonly kind: "segmentAny" }
  | {
      readonly kind: "class";
      readonly negated: boolean;
      readonly items: readonly ClassItem[];
    }
  | { readonly kind: "literal"; readonly ch: string };

function parsePathGlobClass(
  chars: readonly string[],
  start: number,
): readonly [GlobToken, number] {
  let index = start + 1;
  let negated = false;
  if (index < chars.length && (chars[index] === "!" || chars[index] === "^")) {
    negated = true;
    index += 1;
  }
  if (index >= chars.length) {
    throw new PathGlobSyntaxError(
      "unclosed character class '[' in path glob pattern",
    );
  }
  if (chars[index] === "]") {
    throw new PathGlobSyntaxError("empty character class in path glob pattern");
  }
  const items: ClassItem[] = [];
  while (index < chars.length) {
    const ch = chars[index];
    if (ch === "]") {
      if (items.length === 0) {
        throw new PathGlobSyntaxError(
          "empty character class in path glob pattern",
        );
      }

      return [{ kind: "class", negated, items }, index + 1];
    }
    let first: string;
    if (ch === "\\") {
      index += 1;
      if (index >= chars.length) {
        throw new PathGlobSyntaxError(
          "trailing escape '\\' inside character class in path glob pattern",
        );
      }
      first = chars[index] ?? "";
      index += 1;
    } else {
      first = ch ?? "";
      index += 1;
    }
    if (
      index + 1 < chars.length &&
      chars[index] === "-" &&
      chars[index + 1] !== "]"
    ) {
      index += 1;
      let second: string;
      if (chars[index] === "\\") {
        index += 1;
        if (index >= chars.length) {
          throw new PathGlobSyntaxError(
            "trailing escape '\\' inside character class range",
          );
        }
        second = chars[index] ?? "";
        index += 1;
      } else {
        second = chars[index] ?? "";
        index += 1;
      }
      const startCode = first.codePointAt(0) ?? 0;
      const endCode = second.codePointAt(0) ?? 0;
      if (startCode > endCode) {
        throw new PathGlobSyntaxError(
          `reversed character class range '${first}-${second}' in path glob pattern`,
        );
      }
      items.push({ kind: "range", start: startCode, end: endCode });
    } else {
      items.push({ kind: "single", ch: first });
    }
  }
  throw new PathGlobSyntaxError(
    "unclosed character class '[' in path glob pattern",
  );
}

function parsePathGlob(pattern: string): readonly GlobToken[] {
  const chars = Array.from(pattern);
  const tokens: GlobToken[] = [];
  let index = 0;
  while (index < chars.length) {
    const ch = chars[index];
    if (ch === "\\") {
      index += 1;
      if (index >= chars.length) {
        throw new PathGlobSyntaxError(
          "trailing escape '\\' in path glob pattern",
        );
      }
      tokens.push({ kind: "literal", ch: chars[index] ?? "" });
      index += 1;
      continue;
    }
    if (ch === "*") {
      if (index + 1 < chars.length && chars[index + 1] === "*") {
        if (index + 2 < chars.length && chars[index + 2] === "/") {
          tokens.push({ kind: "anySegmentsSlash" });
          index += GLOBSTAR_SLASH_TOKEN_LENGTH;
        } else {
          tokens.push({ kind: "anyChars" });
          index += ANY_CHARS_TOKEN_LENGTH;
        }
      } else {
        tokens.push({ kind: "segmentStar" });
        index += 1;
      }
      continue;
    }
    if (ch === "?") {
      tokens.push({ kind: "segmentAny" });
      index += 1;
      continue;
    }
    if (ch === "[") {
      const [token, nextIndex] = parsePathGlobClass(chars, index);
      tokens.push(token);
      index = nextIndex;
      continue;
    }
    tokens.push({ kind: "literal", ch: ch ?? "" });
    index += 1;
  }

  return tokens;
}

function classMatches(
  items: readonly ClassItem[],
  negated: boolean,
  ch: string,
): boolean {
  if (ch === "/") return false;
  const code = ch.codePointAt(0) ?? 0;
  let matched = false;
  for (const item of items) {
    if (
      item.kind === "single"
        ? item.ch === ch
        : code >= item.start && code <= item.end
    ) {
      matched = true;
      break;
    }
  }

  return matched !== negated;
}

function matchPathGlob(tokens: readonly GlobToken[], text: string): boolean {
  const chars = Array.from(text);
  const n = chars.length;
  const work = tokens.length * n;
  if (work > MAX_GLOB_WORK) {
    throw new PathGlobWorkError(
      `path glob work ${String(work)} exceeds the maximum of ${String(MAX_GLOB_WORK)}`,
    );
  }
  let prev = new Array<boolean>(n + 1).fill(false);
  let next = new Array<boolean>(n + 1).fill(false);
  prev[0] = true;

  for (const token of tokens) {
    next.fill(false);
    switch (token.kind) {
      case "anySegmentsSlash": {
        let active = false;
        for (let i = 0; i <= n; i += 1) {
          if (prev[i] === true) {
            next[i] = true;
            active = true;
          } else if (i > 0 && active && chars[i - 1] === "/") {
            next[i] = true;
          }
        }
        break;
      }
      case "anyChars": {
        let seen = false;
        for (let i = 0; i <= n; i += 1) {
          if (prev[i] === true) seen = true;
          next[i] = seen;
        }
        break;
      }
      case "segmentStar": {
        let run = false;
        for (let i = 0; i <= n; i += 1) {
          if (i > 0 && chars[i - 1] === "/") run = false;
          if (prev[i] === true) run = true;
          next[i] = run;
        }
        break;
      }
      case "segmentAny": {
        for (let i = 1; i <= n; i += 1) {
          if (prev[i - 1] === true && chars[i - 1] !== "/") next[i] = true;
        }
        break;
      }
      case "class": {
        for (let i = 1; i <= n; i += 1) {
          if (
            prev[i - 1] === true &&
            classMatches(token.items, token.negated, chars[i - 1] ?? "")
          ) {
            next[i] = true;
          }
        }
        break;
      }
      case "literal": {
        for (let i = 1; i <= n; i += 1) {
          if (prev[i - 1] === true && chars[i - 1] === token.ch) next[i] = true;
        }
        break;
      }
    }
    const tmp = prev;
    prev = next;
    next = tmp;
  }

  return prev[n] === true;
}

/** Tests `text` against a POSIX path-glob `pattern` used by `textCompare`'s `pathMatches` operator, turning invalid glob syntax into `wrong-type` and excessive matching work into `domain-error`. */
export function evaluatePathMatches(
  text: string,
  pattern: string,
): Evaluation<boolean> {
  let parsed: readonly GlobToken[];
  try {
    parsed = parsePathGlob(pattern);
  } catch (error) {
    if (!(error instanceof PathGlobSyntaxError)) {
      throw error;
    }

    return indeterminate(
      "wrong-type",
      `'${pattern}' is not a valid path glob pattern: ${error.message}`,
    );
  }
  let isMatch: boolean;
  try {
    isMatch = matchPathGlob(parsed, text);
  } catch (error) {
    if (!(error instanceof PathGlobWorkError)) {
      throw error;
    }

    return indeterminate(
      "domain-error",
      `the text cannot be tested against '${pattern}': ${error.message}`,
    );
  }

  return definite(isMatch);
}
