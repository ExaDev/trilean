//! The derive, the validator and the emitters, on types written for these tests.

use trilean_json_shape::{
    Definitions, Draft, IssueKind, Map, OpenObject, SchemaOptions, Shape, Value,
    schema_definitions, schema_of, typescript_declarations,
};

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

/// A pair of a point and a label.
#[derive(Shape, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Point {
    x: u8,
    /// Where the label goes.
    label: Option<String>,
    #[serde(default)]
    visible: bool,
}

#[derive(Shape, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Colour {
    Red,
    DarkGreen,
}

#[derive(Shape, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Node {
    Leaf,
    AnyOf { children: Vec<Node> },
    Wrapped(Point),
    Either { left: Box<Node>, right: Box<Node> },
}

#[derive(Shape, Debug, PartialEq)]
#[serde(untagged)]
enum Text {
    Plain(String),
    Units {
        #[serde(rename = "codeUnits")]
        code_units: Vec<u16>,
    },
    Nothing,
}

#[derive(Shape, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
#[shape(together(only, reason))]
struct Marked {
    only: Option<String>,
    reason: Option<String>,
    #[shape(min_items = 1, max_items = 2, unique_items)]
    ids: Vec<String>,
    #[shape(pattern = "^[a-z]+$", min_length = 2)]
    word: String,
    #[shape(min = 1, max = 5)]
    rank: u32,
    #[shape(constant = true)]
    ok: bool,
}

#[derive(Shape, Debug, PartialEq)]
struct Common {
    id: String,
}

#[derive(Shape, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Flattened {
    #[serde(flatten)]
    common: Common,
    extra: u8,
}

#[derive(Shape, Debug, PartialEq)]
struct Payloads {
    any: Value,
    object: OpenObject,
    map: Map<u8>,
}

#[test]
fn a_struct_deserialises_and_refuses_what_its_shape_refuses() {
    let point: Point = serde_json::from_str(r#"{"x":3,"label":"a"}"#).expect("valid");
    assert_eq!(
        point,
        Point {
            x: 3,
            label: Some("a".to_owned()),
            visible: false
        }
    );
    let error = serde_json::from_str::<Point>(r#"{"x":256,"extra":1}"#).expect_err("invalid");
    let message = error.to_string();
    assert!(message.contains("/x: expected at most 255"), "{message}");
    assert!(message.contains("/extra: unexpected property"), "{message}");
}

#[test]
fn every_issue_is_collected_with_its_path() {
    let issues = Node::from_json(&parse(
        r#"{"kind":"anyOf","children":[{"kind":"leaf"},{"kind":"wrapped","x":-1},{"kind":"nope"}]}"#,
    ))
    .expect_err("invalid");
    let pointers: Vec<String> = issues
        .0
        .iter()
        .map(trilean_json_shape::Issue::pointer)
        .collect();
    assert_eq!(pointers, ["/children/1/x", "/children/2/kind"]);
}

#[test]
fn whole_numbers_written_with_a_fraction_are_integers() {
    assert!(Point::accepts(&parse(r#"{"x":97.0}"#)));
    assert!(!Point::accepts(&parse(r#"{"x":97.5}"#)));
    assert!(!Point::accepts(&parse(r#"{"x":-1}"#)));
}

#[test]
fn the_largest_safe_integer_is_the_bound() {
    #[derive(Shape)]
    struct Big {
        value: u64,
    }
    assert_eq!(
        Big::from_json(&parse(r#"{"value":9007199254740991}"#)).map(|big| big.value),
        Ok(9_007_199_254_740_991)
    );
    assert!(!Big::accepts(&parse(r#"{"value":9007199254740992}"#)));
    assert!(!Big::accepts(&parse(r#"{"value":9007199254740993}"#)));
    assert!(!Big::accepts(&parse(r#"{"value":1e20}"#)));
}

#[test]
fn enums_and_unions_convert() {
    assert_eq!(
        Colour::from_json(&parse(r#""dark-green""#)),
        Ok(Colour::DarkGreen)
    );
    assert!(Colour::from_json(&parse(r#""blue""#)).is_err());
    assert_eq!(
        Node::from_json(&parse(
            r#"{"kind":"either","left":{"kind":"leaf"},"right":{"kind":"leaf"}}"#
        )),
        Ok(Node::Either {
            left: Box::new(Node::Leaf),
            right: Box::new(Node::Leaf)
        })
    );
    assert_eq!(
        Node::from_json(&parse(r#"{"kind":"wrapped","x":1}"#)),
        Ok(Node::Wrapped(Point {
            x: 1,
            label: None,
            visible: false
        }))
    );
    assert_eq!(
        Text::from_json(&parse(r#""a""#)),
        Ok(Text::Plain("a".to_owned()))
    );
    assert_eq!(
        Text::from_json(&parse(r#"{"codeUnits":[1,2]}"#)),
        Ok(Text::Units {
            code_units: vec![1, 2]
        })
    );
    assert_eq!(Text::from_json(&parse("null")), Ok(Text::Nothing));
    assert!(Text::from_json(&parse("3")).is_err());
}

#[test]
fn constraints_apply() {
    let valid = r#"{"ids":["a"],"word":"ab","rank":5,"ok":true}"#;
    assert_eq!(
        Marked::from_json(&parse(valid)),
        Ok(Marked {
            only: None,
            reason: None,
            ids: vec!["a".to_owned()],
            word: "ab".to_owned(),
            rank: 5,
            ok: true
        })
    );
    for invalid in [
        r#"{"ids":[],"word":"ab","rank":5,"ok":true}"#,
        r#"{"ids":["a","b","c"],"word":"ab","rank":5,"ok":true}"#,
        r#"{"ids":["a","a"],"word":"ab","rank":5,"ok":true}"#,
        r#"{"ids":["a"],"word":"a","rank":5,"ok":true}"#,
        r#"{"ids":["a"],"word":"aB","rank":5,"ok":true}"#,
        r#"{"ids":["a"],"word":"ab","rank":6,"ok":true}"#,
        r#"{"ids":["a"],"word":"ab","rank":0,"ok":true}"#,
        r#"{"ids":["a"],"word":"ab","rank":5,"ok":false}"#,
        r#"{"only":"x","ids":["a"],"word":"ab","rank":5,"ok":true}"#,
        r#"{"reason":"x","ids":["a"],"word":"ab","rank":5,"ok":true}"#,
    ] {
        assert!(!Marked::accepts(&parse(invalid)), "{invalid}");
    }
    assert!(Marked::accepts(&parse(
        r#"{"only":"x","reason":"y","ids":["a"],"word":"ab","rank":5,"ok":true}"#
    )));
}

#[test]
fn a_flattened_field_merges_its_fields() {
    assert_eq!(
        Flattened::from_json(&parse(r#"{"id":"a","extra":1}"#)),
        Ok(Flattened {
            common: Common { id: "a".to_owned() },
            extra: 1
        })
    );
    assert!(!Flattened::accepts(&parse(
        r#"{"id":"a","extra":1,"more":2}"#
    )));
}

#[test]
fn key_order_and_duplicates_follow_json_parse() {
    let payloads = Payloads::from_json(&parse(
        r#"{"any":{"b":1,"a":2,"b":3},"object":{"z":1,"y":2},"map":{"q":1,"p":2}}"#,
    ))
    .expect("valid");
    assert_eq!(payloads.any.to_string(), r#"{"b":3,"a":2}"#);
    assert_eq!(
        payloads
            .object
            .0
            .iter()
            .map(|(key, _)| key.as_str())
            .collect::<Vec<_>>(),
        ["z", "y"]
    );
    assert_eq!(
        payloads
            .map
            .0
            .iter()
            .map(|(key, _)| key.as_str())
            .collect::<Vec<_>>(),
        ["q", "p"]
    );
}

#[test]
fn the_schema_is_written_in_both_drafts() {
    let defaults = SchemaOptions::default();
    let schema = schema_of::<Marked>("Marked", &defaults).to_string();
    assert!(
        schema.contains(r#""dependentRequired":{"only":["reason"],"reason":["only"]}"#),
        "{schema}"
    );
    assert!(schema.contains(r#""additionalProperties":false"#));
    assert!(schema.contains(r#""ok":{"const":true}"#));
    let draft07 = SchemaOptions {
        draft: Draft::Draft07,
        ..SchemaOptions::default()
    };
    let schema = schema_of::<Node>("Node", &draft07).to_string();
    assert!(
        schema.contains(r#""$ref":"#) && schema.contains("#/definitions/Node"),
        "{schema}"
    );
    assert!(!schema.contains("$defs"));
}

#[test]
fn definitions_alone_are_written_against_the_callers_pointer() {
    let written = schema_definitions(
        &Definitions::of::<Node>(),
        Draft::Draft07,
        "#/definitions/trilean",
    );
    let names: Vec<&str> = written.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Node"]);
    let node = Value::Object(written).to_string();
    assert!(node.contains("#/definitions/trilean/Node"), "{node}");
    assert!(!node.contains("#/definitions/Node"));
}

#[test]
fn typescript_declarations_follow_the_shape() {
    let written = typescript_declarations(&Definitions::of::<Point>());
    assert!(written.contains("export type Point = {"), "{written}");
    assert!(written.contains("x: number;"));
    assert!(written.contains("label?: string;"));
    assert!(written.contains("/** Where the label goes. */"));
    let tagged = typescript_declarations(&Definitions::of::<Node>());
    assert!(tagged.contains(r#"kind: "leaf""#), "{tagged}");
    assert!(tagged.contains("children: Node[];"), "{tagged}");
}

/// A text of at least one character.
#[derive(Shape, Debug, PartialEq)]
#[serde(untagged)]
enum Present {
    Text(#[shape(min_length = 1)] String),
}

/// A program and its arguments.
#[derive(Shape, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Argv {
    #[shape(prefix_items(Present), min_items = 1)]
    command: Vec<String>,
}

#[test]
fn the_first_items_of_an_array_follow_their_own_shapes() {
    for valid in [
        r#"{"command":["ls"]}"#,
        r#"{"command":["ls",""]}"#,
        r#"{"command":["ls","-l","dir"]}"#,
    ] {
        assert!(Argv::accepts(&parse(valid)), "{valid}");
    }
    for invalid in [
        r#"{"command":[""]}"#,
        r#"{"command":["","x"]}"#,
        r#"{"command":[]}"#,
        r#"{"command":["ls",1]}"#,
    ] {
        assert!(!Argv::accepts(&parse(invalid)), "{invalid}");
    }
    let refused =
        Argv::from_json(&parse(r#"{"command":["","x"]}"#)).expect_err("the program is empty");
    assert_eq!(
        refused
            .0
            .iter()
            .map(trilean_json_shape::Issue::pointer)
            .collect::<Vec<_>>(),
        ["/command/0"],
        "{refused:?}"
    );
}

#[test]
fn a_prefix_is_written_in_both_drafts_and_as_a_tuple() {
    let defaults = SchemaOptions::default();
    let schema = schema_of::<Argv>("Argv", &defaults).to_string();
    assert!(schema.contains(r#""prefixItems":[{"$ref":"#), "{schema}");
    assert!(schema.contains(r#""items":{"type":"string"}"#), "{schema}");
    let draft07 = SchemaOptions {
        draft: Draft::Draft07,
        ..SchemaOptions::default()
    };
    let schema = schema_of::<Argv>("Argv", &draft07).to_string();
    assert!(schema.contains(r#""items":[{"$ref":"#), "{schema}");
    assert!(
        schema.contains(r#""additionalItems":{"type":"string"}"#),
        "{schema}"
    );
    let written = typescript_declarations(&Definitions::of::<Argv>());
    assert!(
        written.contains("command: [Present, ...string[]];"),
        "{written}"
    );
}

/// Names bounded by what a file system counts.
#[derive(Shape, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Bounded {
    #[shape(max_length = 3)]
    chars: Option<String>,
    #[shape(max_length_utf16 = 3)]
    units: Option<String>,
    #[shape(max_length_utf8 = 3)]
    bytes: Option<String>,
}

#[test]
fn a_string_is_limited_in_the_unit_it_names() {
    // "é" is one character, one UTF-16 unit and two bytes; "😀" is one character, two UTF-16 units and four bytes.
    for (field, text, accepted) in [
        ("chars", "abc", true),
        ("chars", "abcd", false),
        ("chars", "😀😀😀", true),
        ("units", "abc", true),
        ("units", "😀😀", false),
        ("units", "é😀", true),
        ("bytes", "abc", true),
        ("bytes", "éé", false),
        ("bytes", "éa", true),
        ("bytes", "😀", false),
    ] {
        let document = format!(
            r#"{{"{field}":{}}}"#,
            serde_json::to_string(text).expect("text")
        );
        assert_eq!(Bounded::accepts(&parse(&document)), accepted, "{document}");
    }
}

#[test]
fn a_length_limit_is_written_as_max_length_whatever_its_unit() {
    let schema = schema_of::<Bounded>("Bounded", &SchemaOptions::default()).to_string();
    assert_eq!(schema.matches(r#""maxLength":3"#).count(), 3, "{schema}");
}

/// Settings whose absent members the schema says stand for a value.
#[derive(Shape, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Defaulted {
    #[shape(default_value = false)]
    flag: Option<bool>,
    #[shape(default_value = "plain")]
    style: Option<String>,
    #[shape(default_value = 3)]
    count: Option<u32>,
    plain: Option<bool>,
}

#[test]
fn a_default_is_published_and_never_applied() {
    let schema = schema_of::<Defaulted>("Defaulted", &SchemaOptions::default()).to_string();
    assert!(
        schema.contains(r#""flag":{"type":"boolean","default":false}"#),
        "{schema}"
    );
    assert!(
        schema.contains(r#""style":{"type":"string","default":"plain"}"#),
        "{schema}"
    );
    assert!(schema.contains(r#""default":3"#), "{schema}");
    assert_eq!(schema.matches(r#""default""#).count(), 3, "{schema}");
    // Validation does not fill an absent member in: the default is for the reader of the schema.
    let read = Defaulted::from_json(&parse("{}")).expect("every member is optional");
    assert_eq!(
        read,
        Defaulted {
            flag: None,
            style: None,
            count: None,
            plain: None
        }
    );
}

#[test]
fn an_issue_says_whether_it_is_an_unexpected_property_apart_from_its_message() {
    let definitions = Definitions::of::<Point>();
    let shape = Point::definition();

    let unexpected =
        trilean_json_shape::check(&definitions, &shape, &parse(r#"{"x": 1, "extra": 2}"#));
    assert_eq!(unexpected.len(), 1);
    assert_eq!(unexpected[0].kind, IssueKind::UnexpectedProperty);
    assert_eq!(unexpected[0].pointer(), "/extra");

    let wrong = trilean_json_shape::check(&definitions, &shape, &parse(r#"{"x": "one"}"#));
    assert_eq!(wrong.len(), 1);
    assert_eq!(wrong[0].kind, IssueKind::Other);

    let both =
        trilean_json_shape::check(&definitions, &shape, &parse(r#"{"x": "one", "extra": 2}"#));
    let kinds: Vec<IssueKind> = both.iter().map(|issue| issue.kind).collect();
    assert!(kinds.contains(&IssueKind::UnexpectedProperty) && kinds.contains(&IssueKind::Other));
}
