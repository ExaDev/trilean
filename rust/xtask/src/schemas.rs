//! The files of the `trilean` package that are particular to it: the module of schemas and its declarations, and the document the package publishes.

use std::fs;
use std::path::Path;

use wasm_npm::{Companion, Package};

/// The schemas the `trilean` package ships, written beside the files the shared generator writes.
pub struct Schemas;

impl Companion for Schemas {
    fn write(&self, package: &Package<'_>, dist: &Path) -> Result<(), String> {
        for (name, contents) in [
            ("schemas.js", schemas_js(package)),
            ("schemas.d.ts", schemas_declarations()),
        ] {
            fs::write(dist.join(name), contents).map_err(|error| format!("{name}: {error}"))?;
        }
        let package_directory = dist
            .parent()
            .ok_or("the generated directory has no parent")?;
        let published = package_directory.join("schemas");
        fs::create_dir_all(&published).map_err(|error| error.to_string())?;
        let _ = manifest_version(package_directory)?;
        fs::write(published.join("trilean.schema.json"), published_schema())
            .map_err(|error| error.to_string())
    }
}

/// The Standard Schema v1 types (https://standardschema.dev), which the spec asks a library to copy into its own
/// declarations so that a consumer needs no dependency to read them.
const STANDARD_SCHEMA_TYPES: &str = r#"/** The Standard Schema interface (https://standardschema.dev), version 1. */
export interface StandardSchemaV1<Input = unknown, Output = Input> {
  readonly "~standard": StandardSchemaV1.Props<Input, Output>;
}

export declare namespace StandardSchemaV1 {
  interface Props<Input = unknown, Output = Input> {
    readonly version: 1;
    readonly vendor: string;
    readonly validate: (value: unknown) => Result<Output> | Promise<Result<Output>>;
    readonly types?: Types<Input, Output> | undefined;
  }
  type Result<Output> = SuccessResult<Output> | FailureResult;
  interface SuccessResult<Output> {
    readonly value: Output;
    readonly issues?: undefined;
  }
  interface FailureResult {
    readonly issues: ReadonlyArray<Issue>;
  }
  interface Issue {
    readonly message: string;
    readonly path?: ReadonlyArray<PropertyKey | PathSegment> | undefined;
  }
  interface PathSegment {
    readonly key: PropertyKey;
  }
  interface Types<Input = unknown, Output = Input> {
    readonly input: Input;
    readonly output: Output;
  }
  type InferInput<Schema extends StandardSchemaV1> = NonNullable<Schema["~standard"]["types"]>["input"];
  type InferOutput<Schema extends StandardSchemaV1> = NonNullable<Schema["~standard"]["types"]>["output"];
}

/** A JSON Schema document, which refers to its definitions as `#/$defs/<name>`. */
export interface JsonSchema {
  readonly [key: string]: unknown;
}

/** A schema of this package: a Standard Schema whose `validate` reads a value as the schema does, and its JSON Schema, with the definitions it refers to under `$defs`, for embedding in another schema. */
export interface TrileanSchema<T> extends StandardSchemaV1<unknown, T> {
  readonly jsonSchema: JsonSchema;
}

"#;

/// A JSON string literal of the text, which a JavaScript module holds as source.
fn js_text(text: &str) -> String {
    trilean_json_shape::Value::String(text.to_owned()).to_string()
}

/// The generated module of the schemas: one frozen Standard Schema object for each schema of `trilean_eval::schemas`, the
/// plain arrays beside them, and nothing that reads a value itself: `validate` hands it to the module.
fn schemas_js(package: &Package<'_>) -> String {
    let mut text = format!(
        "import \"#init\";\nimport {{ readSchema }} from \"./{glue}.js\";\n\n",
        glue = package.glue
    );
    text.push_str(
        "function freeze(value) {\n  if (typeof value === \"object\" && value !== null && !Object.isFrozen(value)) {\n    Object.values(value).forEach(freeze);\n    Object.freeze(value);\n  }\n  return value;\n}\n\n",
    );
    text.push_str(&format!(
        "const definitions = freeze(JSON.parse({}));\n\n",
        js_text(&trilean_eval::schemas::definitions_schema().to_string())
    ));
    text.push_str(
        "function schema(name, source) {\n  return Object.freeze({\n    \"~standard\": Object.freeze({\n      version: 1,\n      vendor: \"trilean\",\n      validate: (value) => readSchema(name, value),\n    }),\n    jsonSchema: freeze({ ...JSON.parse(source), $defs: definitions }),\n  });\n}\n\n",
    );
    for schema in trilean_eval::schemas::SCHEMAS {
        let source = trilean_eval::schemas::json_schema_of(schema.name)
            .map(|document| document.to_string())
            .unwrap_or_default();
        text.push_str(&format!(
            "export const {name} = schema({name_text}, {source});\n",
            name = schema.name,
            name_text = js_text(schema.name),
            source = js_text(&source)
        ));
    }
    text.push('\n');
    for (name, _, members) in trilean_eval::schemas::enumerations() {
        let list: Vec<String> = members.iter().map(|member| js_text(member)).collect();
        text.push_str(&format!(
            "export const {name} = Object.freeze([{}]);\n",
            list.join(", ")
        ));
    }
    text
}

/// The declarations of the schemas module: the Standard Schema types, every type of the package, and the type of every
/// exported schema and array.
fn schemas_declarations() -> String {
    let mut text = String::from(STANDARD_SCHEMA_TYPES);
    text.push_str(&trilean_eval::schemas::typescript());
    text.push('\n');
    for schema in trilean_eval::schemas::SCHEMAS {
        text.push_str(&format!(
            "export declare const {}: TrileanSchema<{}>;\n",
            schema.name, schema.type_name
        ));
    }
    text.push('\n');
    for (name, element, _) in trilean_eval::schemas::enumerations() {
        text.push_str(&format!(
            "export declare const {name}: readonly {element}[];\n"
        ));
    }
    text
}

/// Canonical schema `$id` across the repository root, npm package, docs, and tests.
pub const CANONICAL_SCHEMA_ID: &str =
    "https://raw.githubusercontent.com/ExaDev/trilean/main/schemas/trilean.schema.json";

/// The document the package publishes as `schemas/trilean.schema.json`, in RFC 8785 form: the keys sorted at every
/// level, numbers as ECMAScript writes them, and no trailing newline, so the file's bytes are exactly its canonical
/// form and a consumer can re-derive its digest from the parsed content.
pub fn published_schema() -> String {
    trilean_eval::schemas::published_document(CANONICAL_SCHEMA_ID).canonical()
}

/// Writes or verifies `<repo_root>/schemas/trilean.schema.json` against [`published_schema`].
pub fn write_root_schema(repo_root: &Path, check: bool) -> Result<(), String> {
    let schema_dir = repo_root.join("schemas");
    let path = schema_dir.join("trilean.schema.json");
    let expected = published_schema();
    if check {
        let actual =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        if actual != expected {
            return Err(format!(
                "{} is out of date; run `sh scripts/rust.sh xtask schema`",
                path.display()
            ));
        }
        return Ok(());
    }
    fs::create_dir_all(&schema_dir).map_err(|error| error.to_string())?;
    fs::write(&path, expected).map_err(|error| format!("{}: {error}", path.display()))
}

/// The version a package manifest declares.
fn manifest_version(package_directory: &Path) -> Result<String, String> {
    let path = package_directory.join("package.json");
    let manifest =
        fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value: trilean_json_shape::Value =
        serde_json::from_str(&manifest).map_err(|error| format!("{}: {error}", path.display()))?;
    value
        .get("version")
        .and_then(trilean_json_shape::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no version", path.display()))
}
