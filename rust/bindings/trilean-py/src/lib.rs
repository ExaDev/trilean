//! Pure-Rust Python extension module (`abi3-py311`) for `trilean`.

use std::convert::Infallible;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use trilean_eval::evaluate::{Evaluation, Evaluator, Resolution, SyncResolvers};
use trilean_eval::schemas::{
    enumerations, published_document, read, read_expression, read_predicate,
};
use trilean_eval::{
    ComputedValue, DurationUnit, IndeterminateCode, IndeterminateReason, JsonValue, Unit,
};
use trilean_json_shape::{Shape, Value};

const CANONICAL_SCHEMA_ID: &str =
    "https://raw.githubusercontent.com/ExaDev/trilean/main/schemas/trilean.schema.json";

fn parse_shape_value(input: &str, what: &str) -> PyResult<Value> {
    serde_json::from_str::<Value>(input)
        .map_err(|error| PyValueError::new_err(format!("invalid {what} JSON: {error}")))
}

fn lookup_path<'a>(context: &'a Value, key: &str) -> Option<&'a Value> {
    if let Some(found) = context.get(key) {
        return Some(found);
    }
    if !key.contains('.') {
        return None;
    }
    let mut current = context;
    for segment in key.split('.') {
        current = current.get(segment)?;
    }
    Some(current)
}

fn value_to_computed(value: &Value) -> Result<Option<ComputedValue>, String> {
    match value {
        Value::Null => Ok(None),
        Value::Bool(flag) => Ok(Some(ComputedValue::Boolean { value: *flag })),
        Value::Number(number) => Ok(Some(ComputedValue::Number {
            value: *number,
            unit: None,
        })),
        Value::String(text) => Ok(Some(ComputedValue::Text {
            value: text.clone(),
        })),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match value_to_computed(item)? {
                    Some(converted) => out.push(converted),
                    None => {
                        return Err(
                            "list elements passed in JSON context cannot be null".to_owned()
                        );
                    }
                }
            }
            Ok(Some(ComputedValue::List { items: out }))
        }
        Value::Object(map) => {
            if map.iter().any(|(key, _)| key == "kind") {
                ComputedValue::from_json(value)
                    .map(Some)
                    .map_err(|issues| issues.to_string())
            } else {
                Err(
                    "object values without a ComputedValue 'kind' cannot be bound as scalar values"
                        .to_owned(),
                )
            }
        }
    }
}

struct JsonContextResolvers;

impl SyncResolvers<Value> for JsonContextResolvers {
    type Error = Infallible;

    fn resolve_value(&self, key: &JsonValue, context: &Value) -> Result<Resolution, Self::Error> {
        let Value::String(key_str) = &key.0 else {
            return Ok(Resolution::Absent {
                not_yet_known: false,
            });
        };
        let Some(found) = lookup_path(context, key_str) else {
            return Ok(Resolution::Absent {
                not_yet_known: false,
            });
        };
        match value_to_computed(found) {
            Ok(Some(computed)) => Ok(Resolution::Found(computed)),
            Ok(None) | Err(_) => Ok(Resolution::Absent {
                not_yet_known: false,
            }),
        }
    }

    fn resolve_lookup(
        &self,
        _table: &JsonValue,
        _keys: &[ComputedValue],
        _context: &Value,
    ) -> Result<Resolution, Self::Error> {
        Ok(Resolution::Absent {
            not_yet_known: false,
        })
    }

    fn resolve_collection(
        &self,
        collection: &JsonValue,
        context: &Value,
    ) -> Result<Vec<Value>, Self::Error> {
        let Value::String(key_str) = &collection.0 else {
            return Ok(Vec::new());
        };
        let Some(Value::Array(items)) = lookup_path(context, key_str) else {
            return Ok(Vec::new());
        };
        Ok(items.clone())
    }
}

fn reason_value(reason: &IndeterminateReason) -> Value {
    let code = match reason.code {
        IndeterminateCode::NotFound => "not-found",
        IndeterminateCode::NotYetKnown => "not-yet-known",
        IndeterminateCode::WrongType => "wrong-type",
        IndeterminateCode::DomainError => "domain-error",
    };
    Value::Object(vec![
        ("code".to_owned(), Value::String(code.to_owned())),
        ("message".to_owned(), Value::String(reason.message.clone())),
    ])
}

fn unit_value(unit: &Unit) -> Value {
    Value::Object(
        unit.0
            .iter()
            .map(|(dimension, exponent)| (dimension.clone(), Value::Number(*exponent)))
            .collect(),
    )
}

fn duration_unit_name(unit: DurationUnit) -> &'static str {
    match unit {
        DurationUnit::Ms => "ms",
        DurationUnit::S => "s",
        DurationUnit::Min => "min",
        DurationUnit::H => "h",
        DurationUnit::D => "d",
    }
}

fn computed_to_value(value: &ComputedValue) -> Value {
    let mut members = Vec::new();
    let push_unit = |members: &mut Vec<(String, Value)>, unit: &Option<Unit>| {
        if let Some(unit) = unit {
            members.push(("unit".to_owned(), unit_value(unit)));
        }
    };
    let text = |s: &str| Value::String(s.to_owned());
    match value {
        ComputedValue::Number { value, unit } => {
            members.push(("kind".to_owned(), text("number")));
            members.push(("value".to_owned(), Value::Number(*value)));
            push_unit(&mut members, unit);
        }
        ComputedValue::Text { value } => {
            members.push(("kind".to_owned(), text("text")));
            members.push(("value".to_owned(), text(value)));
        }
        ComputedValue::Boolean { value } => {
            members.push(("kind".to_owned(), text("boolean")));
            members.push(("value".to_owned(), Value::Bool(*value)));
        }
        ComputedValue::Instant { value } => {
            members.push(("kind".to_owned(), text("instant")));
            members.push(("value".to_owned(), text(value)));
        }
        ComputedValue::Duration { value, unit } => {
            members.push(("kind".to_owned(), text("duration")));
            members.push(("value".to_owned(), Value::Number(*value)));
            members.push(("unit".to_owned(), text(duration_unit_name(*unit))));
        }
        ComputedValue::Complex { re, im, unit } => {
            members.push(("kind".to_owned(), text("complex")));
            members.push(("re".to_owned(), Value::Number(*re)));
            members.push(("im".to_owned(), Value::Number(*im)));
            push_unit(&mut members, unit);
        }
        ComputedValue::List { items } => {
            members.push(("kind".to_owned(), text("list")));
            members.push((
                "items".to_owned(),
                Value::Array(items.iter().map(computed_to_value).collect()),
            ));
        }
        ComputedValue::Matrix {
            rows,
            imaginary,
            unit,
        } => {
            let grid = |rows: &[Vec<f64>]| {
                Value::Array(
                    rows.iter()
                        .map(|row| Value::Array(row.iter().copied().map(Value::Number).collect()))
                        .collect(),
                )
            };
            members.push(("kind".to_owned(), text("matrix")));
            members.push(("rows".to_owned(), grid(rows)));
            if let Some(imaginary) = imaginary {
                members.push(("imaginary".to_owned(), grid(imaginary)));
            }
            push_unit(&mut members, unit);
        }
    }
    Value::Object(members)
}

fn predicate_eval_json(evaluation: &Evaluation<bool>) -> String {
    match evaluation {
        Evaluation::Definite(value) => Value::Object(vec![
            ("status".to_owned(), Value::String("definite".to_owned())),
            ("value".to_owned(), Value::Bool(*value)),
        ])
        .to_string(),
        Evaluation::Indeterminate(reason) => Value::Object(vec![
            (
                "status".to_owned(),
                Value::String("indeterminate".to_owned()),
            ),
            ("reason".to_owned(), reason_value(reason)),
        ])
        .to_string(),
    }
}

fn value_eval_json(evaluation: &Evaluation<ComputedValue>) -> String {
    match evaluation {
        Evaluation::Definite(value) => Value::Object(vec![
            ("status".to_owned(), Value::String("definite".to_owned())),
            ("value".to_owned(), computed_to_value(value)),
        ])
        .to_string(),
        Evaluation::Indeterminate(reason) => Value::Object(vec![
            (
                "status".to_owned(),
                Value::String("indeterminate".to_owned()),
            ),
            ("reason".to_owned(), reason_value(reason)),
        ])
        .to_string(),
    }
}

/// Evaluates a trilean predicate JSON tree against a JSON context object.
#[pyfunction]
fn evaluate_predicate(py: Python<'_>, tree_json: &str, context_json: &str) -> PyResult<String> {
    let tree_value = parse_shape_value(tree_json, "predicate tree")?;
    let context_value = parse_shape_value(context_json, "context")?;
    let node = read_predicate(&tree_value)
        .map_err(|issues| PyValueError::new_err(format!("invalid predicate tree: {issues:?}")))?;
    let result = py.detach(move || {
        let evaluator = Evaluator::new();
        evaluator.evaluate_predicate(&node, &context_value, &JsonContextResolvers)
    });
    match result {
        Ok(evaluation) => Ok(predicate_eval_json(&evaluation)),
        Err(error) => Err(PyValueError::new_err(error.to_string())),
    }
}

/// Evaluates a trilean expression JSON tree against a JSON context object.
#[pyfunction]
fn evaluate_expression(py: Python<'_>, tree_json: &str, context_json: &str) -> PyResult<String> {
    let tree_value = parse_shape_value(tree_json, "expression tree")?;
    let context_value = parse_shape_value(context_json, "context")?;
    let node = read_expression(&tree_value)
        .map_err(|issues| PyValueError::new_err(format!("invalid expression tree: {issues:?}")))?;
    let result = py.detach(move || {
        let evaluator = Evaluator::new();
        evaluator.evaluate_value(&node, &context_value, &JsonContextResolvers)
    });
    match result {
        Ok(evaluation) => Ok(value_eval_json(&evaluation)),
        Err(error) => Err(PyValueError::new_err(error.to_string())),
    }
}

/// Validates and normalises a predicate tree JSON string.
#[pyfunction]
fn validate_predicate(tree_json: &str) -> PyResult<String> {
    let tree_value = parse_shape_value(tree_json, "predicate tree")?;
    let _ = read_predicate(&tree_value)
        .map_err(|issues| PyValueError::new_err(format!("invalid predicate tree: {issues:?}")))?;
    match read("PredicateNodeSchema", &tree_value) {
        Some(Ok(normalised)) => Ok(normalised.to_string()),
        Some(Err(issues)) => Err(PyValueError::new_err(format!(
            "invalid predicate tree: {issues:?}"
        ))),
        None => Err(PyValueError::new_err("PredicateNodeSchema missing")),
    }
}

/// Validates and normalises an expression tree JSON string.
#[pyfunction]
fn validate_expression(tree_json: &str) -> PyResult<String> {
    let tree_value = parse_shape_value(tree_json, "expression tree")?;
    let _ = read_expression(&tree_value)
        .map_err(|issues| PyValueError::new_err(format!("invalid expression tree: {issues:?}")))?;
    match read("ExpressionNodeSchema", &tree_value) {
        Some(Ok(normalised)) => Ok(normalised.to_string()),
        Some(Err(issues)) => Err(PyValueError::new_err(format!(
            "invalid expression tree: {issues:?}"
        ))),
        None => Err(PyValueError::new_err("ExpressionNodeSchema missing")),
    }
}

/// Returns the canonical RFC 8785 Draft 2020-12 JSON Schema for trilean.
#[pyfunction]
fn published_schema() -> String {
    published_document(CANONICAL_SCHEMA_ID).canonical()
}

fn enumeration(name: &str) -> Vec<String> {
    enumerations()
        .into_iter()
        .find(|(key, _, _)| *key == name)
        .map(|(_, _, members)| members)
        .unwrap_or_default()
}

/// Returns all predicate node kind names supported by this build.
#[pyfunction]
fn predicate_kinds() -> Vec<String> {
    enumeration("predicateKinds")
}

/// Returns all expression node kind names supported by this build.
#[pyfunction]
fn expression_kinds() -> Vec<String> {
    enumeration("expressionKinds")
}

/// Returns all text comparison operators supported by this build.
#[pyfunction]
fn text_comparison_operators() -> Vec<String> {
    enumeration("textComparisonOperators")
}

/// Pure-Rust three-valued predicate & expression evaluator module.
#[pymodule]
fn trilean(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(evaluate_predicate, m)?)?;
    m.add_function(wrap_pyfunction!(evaluate_expression, m)?)?;
    m.add_function(wrap_pyfunction!(validate_predicate, m)?)?;
    m.add_function(wrap_pyfunction!(validate_expression, m)?)?;
    m.add_function(wrap_pyfunction!(published_schema, m)?)?;
    m.add_function(wrap_pyfunction!(predicate_kinds, m)?)?;
    m.add_function(wrap_pyfunction!(expression_kinds, m)?)?;
    m.add_function(wrap_pyfunction!(text_comparison_operators, m)?)?;
    Ok(())
}
