/* Writes tests/ecmascript-agreement.txt: what Node's own unflagged `RegExp` does with patterns and subjects, for the engine of
   `compile_ecmascript` to be held to.

   Run from the repository root with Node 24 or newer, which reads the modifier groups and the duplicate group names the engine
   does. The table was written with Node v26.14.0:

     node rust/crates/trilean-regex/tests/ecmascript-agreement.mjs > rust/crates/trilean-regex/tests/ecmascript-agreement.txt

   Every text is written as the hexadecimal of its UTF-16 code units, four digits each, an empty text as `-`. A line `s <text>`
   is a subject. A line `p <pattern> <answers>` is a pattern with `!` when `new RegExp` refuses it, and otherwise what `.test`
   gives for each subject in order, `1` or `0`. The patterns are fixed by this file (the listed ones, then ones from a seeded
   generator), so a rerun writes the same file.

   With `--seed <number>` and `--count <number>` the generator writes another table of any size, which
   `ECMASCRIPT_AGREEMENT=<file>` makes the test read instead, to search further than the committed one does.

   A difference such a search finds is not always the engine's: V8 (seen in Node 26) drops `i` from a character class in a
   later alternative of a modifier group, so that `(?i:x|[A-Z])` does not match `a`, where JavaScriptCore and the
   specification match it. Before changing the engine for a difference in a pattern with a modifier group, ask a second
   engine. */
const argument = (name, fallback) => {
  const at = process.argv.indexOf(name);

  return at < 0 ? fallback : Number(process.argv[at + 1]);
};
const SEED = argument("--seed", 20261227);
const COUNT = argument("--count", 1500);

let state = SEED | 0;
/* mulberry32 */
function random() {
  state = (state + 0x6d2b79f5) | 0;
  let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
  mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;

  return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
}
const below = (limit) => Math.floor(random() * limit);
const pick = (items) => items[below(items.length)];
const chance = (probability) => random() < probability;

const SUBJECT_UNITS = [
  "a",
  "a",
  "a",
  "b",
  "b",
  "b",
  "c",
  "A",
  "B",
  "1",
  "0",
  "_",
  "-",
  " ",
  "\n",
  "\r",
  "\u2028",
  "\u2029",
  "\u00a0",
  "\ufeff",
  "\t",
  "é",
  "É",
  "ß",
  "ſ",
  "s",
  "S",
  "σ",
  "Σ",
  "ς",
  "K",
  "k",
  "\u212a",
  "\ud83d",
  "\ude00",
  "\\",
  "{",
  "}",
  "]",
  "\u0000",
  "\u0001",
  "\u0008",
  "<",
  ">",
  "x",
  "u",
];
const FIXED_SUBJECTS = [
  "",
  "a",
  "b",
  "aa",
  "ab",
  "ba",
  "aaa",
  "aab",
  "abab",
  "abc",
  "aabb",
  "abba",
  "a b",
  "a-b",
  "a\nb",
  "a\rb",
  "a\u2028b",
  "a\u00a0b",
  "😀",
  "a😀b",
  "claude-opus-4",
  "foo bar",
  "x\ny\nz",
  "AbAb",
  "aA",
  "1a1a",
  "  ",
  "{2}",
  "\\c",
  "k<n>",
];
const subjects = [...FIXED_SUBJECTS];
const subjectState = state;
for (let index = 0; index < 40; index += 1) {
  subjects.push(
    Array.from({ length: 1 + below(8) }, () => pick(SUBJECT_UNITS)).join(""),
  );
}
state = subjectState ^ 0x5bd1e995;

const LITERALS = [
  "a",
  "a",
  "a",
  "b",
  "b",
  "b",
  "c",
  "A",
  "B",
  "1",
  "0",
  "_",
  "-",
  " ",
  "é",
  "ß",
  "ſ",
  "s",
  "S",
  "σ",
  "Σ",
  "ς",
  "k",
  "K",
  "\u212a",
  "\u00a0",
  "\u2028",
  "]",
  "}",
  ",",
  "<",
  ">",
  "😀",
];
const ESCAPES = [
  "\\n",
  "\\t",
  "\\r",
  "\\f",
  "\\v",
  "\\.",
  "\\*",
  "\\/",
  "\\\\",
  "\\{",
  "\\}",
  "\\]",
  "\\x61",
  "\\x4",
  "\\xg",
  "\\u0061",
  "\\u00",
  "\\u{61}",
  "\\cA",
  "\\cj",
  "\\c",
  "\\c1",
  "\\0",
  "\\01",
  "\\7",
  "\\18",
  "\\377",
  "\\400",
  "\\08",
  "\\8",
  "\\9",
  "\\a",
  "\\e",
  "\\q",
  "\\-",
  "\\k",
  "\\p",
  "\\P{L}",
  "\\ ",
];
const SETS = ["\\d", "\\D", "\\w", "\\W", "\\s", "\\S"];
const RANGES = [
  "a-c",
  "a-z",
  "A-Z",
  "0-9",
  "\\x00-\\x20",
  "a-\\d",
  "\\w-z",
  "\\s-a",
  "\\u2000-\\u2030",
  "ſ-σ",
  "--a",
  "\\cA-\\cZ",
];
const QUANTIFIERS = [
  "*",
  "+",
  "?",
  "{0}",
  "{1}",
  "{2}",
  "{0,}",
  "{1,}",
  "{0,1}",
  "{1,3}",
  "{2,2}",
  "{3,}",
];
const NAMES = ["n", "m", "$x", "_1", "é", "\\u0061b"];

function characterClass() {
  const items = [];
  const count = below(5);
  for (let index = 0; index < count; index += 1) {
    const kind = random();
    if (kind < 0.2) items.push(pick(SETS));
    else if (kind < 0.4) items.push(pick(RANGES));
    else if (kind < 0.5) items.push("-");
    else if (kind < 0.62)
      items.push(
        pick([...ESCAPES, "\\b", "\\B", "\\c_", "\\c5", "\\1", "[", "^", "("]),
      );
    else items.push(pick(LITERALS.filter((text) => text !== "]")));
  }

  return `[${chance(0.3) ? "^" : ""}${items.join("")}]`;
}

/* The capturing groups and names opened so far in the pattern being generated, which its references are drawn from. */
let groups = 0;
let names = [];

function atom(depth) {
  const kind = random();
  if (kind < 0.3) return pick(LITERALS);
  if (kind < 0.36) return pick(ESCAPES);
  if (kind < 0.43) return pick(SETS);
  if (kind < 0.51) return characterClass();
  if (kind < 0.57) return ".";
  if (kind < 0.62) return pick(["^", "$", "\\b", "\\B"]);
  if (kind < 0.69 && groups > 0) {
    if (names.length > 0 && chance(0.3)) return `\\k<${pick(names)}>`;

    return `\\${1 + below(groups + 1)}`;
  }
  if (depth === 0) return pick(LITERALS);
  const open = pick([
    "(",
    "(",
    "(",
    "(?:",
    "(?=",
    "(?!",
    "(?<=",
    "(?<!",
    "(?<",
    "(?i:",
    "(?s:",
    "(?m:",
    "(?im-s:",
    "(?-i:",
  ]);
  let name = "";
  if (open === "(") groups += 1;
  if (open === "(?<") {
    const chosen = pick(NAMES);
    groups += 1;
    names.push(chosen);
    name = `${chosen}>`;
  }

  return `${open}${name}${alternation(depth - 1)})`;
}

function sequence(depth) {
  const length = below(4) + (chance(0.3) ? 2 : 0);
  let text = "";
  for (let index = 0; index < length; index += 1) {
    text += atom(depth);
    if (chance(0.3)) text += pick(QUANTIFIERS) + (chance(0.25) ? "?" : "");
  }

  return text;
}

function alternation(depth) {
  const branches = chance(0.25) ? 2 + below(2) : 1;

  return Array.from({ length: branches }, () => sequence(depth)).join("|");
}

/* Text thrown together from the characters the grammar gives a meaning, which finds where the two disagree about what is a
   pattern at all. */
const JUNK = [..."()()[]{}?*+|^$.\\abk<>=!:-,12cux0im s"];
const junk = () =>
  Array.from({ length: 1 + below(10) }, () => pick(JUNK)).join("");

/* Patterns whose answer is easy to get wrong, kept whatever the generator draws. */
const LISTED = [
  "^(?=claude)claude-.*$",
  "^(a)\\1$",
  "^a\\sb$",
  "^a.c$",
  "^.$",
  ".*",
  "(a)|\\1b",
  "\\1(a)",
  "(a\\1)",
  "(?:(a)|b)\\1",
  "^(?:(a)|b)*\\1$",
  "(a*)*b\\1",
  "(a*?)+\\1$",
  "^(?=(a+))a*b\\1",
  "(?<=(a+))b\\1",
  "(?<!a)b",
  "(?<=\\1(a))b",
  "(?=(a))?\\1",
  "(?=(a))+b",
  "(?!(a))\\1b",
  "^(a?)*\\1$",
  "^(a|ab)(c|bcd)(d*)$",
  "(?<n>a)\\k<n>",
  "\\k<n>(?<n>a)",
  "(?<n>a)|(?<n>b)",
  "(?:(?<n>a)|(?<n>b))\\k<n>",
  "(?<n>a)(?<n>b)",
  "((?<n>a)|b)(?<n>c)",
  "\\k",
  "\\k<n>",
  "(?<n>a)\\k",
  "(?<n>a)[\\k]",
  "(?i:a(?-i:b)c)",
  "(?i:(a)\\1)",
  "(?i:[a-z])",
  "(?i:[^a-z])",
  "(?i:\\W)",
  "(?i:σ)",
  "(?i:ß)",
  "(?s:.)",
  "(?m:^b$)",
  "(?m)",
  "(?i-i:a)",
  "(?ii:a)",
  "(?-:a)",
  "a{2,1}",
  "a{,1}",
  "{",
  "a{",
  "{1}",
  "^*",
  "$+",
  "\\b*",
  "(?=a)*",
  "(?<=a)*",
  "a**",
  "a*??",
  "x{99999999999}",
  "a{1,99999999999}",
  "[z-a]",
  "[\\d-a]",
  "[]",
  "[^]",
  "]",
  "}",
  ")",
  "(",
  "(?",
  "[",
  "\\",
  "(?<>a)",
  "(?<1>a)",
  "(?<a-b>a)",
  "[\\c]",
  "\\c",
  "[\\b]",
  "\\10(a)",
  "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\\10",
  "(?:){1000000}",
  "(a)(?=\\1)",
  "\\2(a)",
  "(?<=(\\d)(\\d))x\\1\\2",
];

const hex = (text) =>
  text === ""
    ? "-"
    : Array.from({ length: text.length }, (_, at) =>
        text.charCodeAt(at).toString(16).padStart(4, "0"),
      ).join("");

const patterns = new Set(LISTED);
while (patterns.size < LISTED.length + COUNT) {
  if (chance(0.2)) patterns.add(junk());
  else {
    groups = 0;
    names = [];
    patterns.add(alternation(3));
  }
}

const lines = subjects.map((subject) => `s ${hex(subject)}`);
for (const pattern of patterns) {
  let expression;
  try {
    expression = new RegExp(pattern);
  } catch (error) {
    if (!(error instanceof SyntaxError)) throw error;
    lines.push(`p ${hex(pattern)} !`);
    continue;
  }
  lines.push(
    `p ${hex(pattern)} ${subjects.map((subject) => (expression.test(subject) ? "1" : "0")).join("")}`,
  );
}
process.stdout.write(lines.join("\n") + "\n");
