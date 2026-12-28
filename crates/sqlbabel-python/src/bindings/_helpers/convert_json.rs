//! `convert_json`: what `sqlbabel convert --json` reports, with the rendered diagnostics.

use pyo3::exceptions::PyValueError;
use pyo3::{PyResult, pyfunction};
use sqlbabel::cli::main::convert_report::convert_report;
use sqlbabel::cli::models::{
    ColorArguments, ConvertArguments, OutputArguments, OutputFormat, ParseArguments,
    PolicyArguments,
};
use sqlbabel_diagnostics::diagnostics::main::render_diagnostics::render_diagnostics;
use sqlbabel_diagnostics::diagnostics::models::Diagnostic;
use sqlbabel_parse::parsing::main::checked_call_depth::checked_call_depth;
use sqlbabel_semantics::snowflake::types::errors::SchemaError;
use sqlbabel_semantics::snowflake::types::main::parse_schema::parse_schema;
use sqlbabel_semantics::snowflake::typing::types::Schema;

use crate::bindings::models::{ConvertRequest, Rendered};

/// The convert report of `sql` under the JSON `request`; `ValueError` where the command exits 2.
#[pyfunction]
pub(crate) fn convert_json(sql: &str, request: &str, path: &str) -> PyResult<String> {
    let request: ConvertRequest =
        serde_json::from_str(request).map_err(|error| PyValueError::new_err(error.to_string()))?;
    let schema = request_schema(request.schema.as_ref())?;
    let conversion = policy_arguments(&request)?;
    let arguments = ConvertArguments {
        placed_steps: false,
        path: None,
        dialect: request.dialect,
        target: request.target,
        schema,
        overrides: request.overrides,
        verified_overrides: pairs(request.verified_overrides),
        session: pairs(request.session),
        bindings: pairs(request.bindings),
        compact: request.compact,
        no_bind_check: request.no_bind_check,
        view: request.view,
        verbose: false,
        output: OutputArguments {
            format: OutputFormat::Json,
            json: false,
        },
        colors: ColorArguments::default(),
        conversion,
    };
    let report = convert_report(&arguments, sql).map_err(PyValueError::new_err)?;
    let diagnostics: Vec<Diagnostic> = report
        .refusals
        .iter()
        .filter_map(|refusal| refusal.diagnostic.clone())
        .collect();
    let rendered = render_diagnostics(&diagnostics, sql, path);
    serde_json::to_string(&Rendered { report, rendered })
        .map_err(|error| PyValueError::new_err(error.to_string()))
}

/// The in-memory `schema` option, parsed as `--schema` would be; `ValueError` when it is no schema.
pub(crate) fn request_schema(schema: Option<&serde_json::Value>) -> PyResult<Option<Schema>> {
    schema
        .map(|schema| {
            parse_schema(&schema.to_string()).map_err(|error| match error {
                SchemaError::Shape(reason) => {
                    format!("the schema option is not a schema: {reason}")
                }
                SchemaError::Declaration(reason) => format!("the schema option: {reason}"),
            })
        })
        .transpose()
        .map_err(PyValueError::new_err)
}

/// The configuration the request reads and what it confirms, as the command line's flags give them.
pub(crate) fn policy_arguments(request: &ConvertRequest) -> PyResult<PolicyArguments> {
    Ok(PolicyArguments {
        project: request.project.clone(),
        config: request.config.clone(),
        no_config: request.no_config,
        strict: request.strict,
        allow_differences: false,
        defer_allowances: false,
        python_runtime: request.python_runtime,
        allow: request.allow.clone(),
        allow_location: request.allow_location.clone(),
        parse: ParseArguments {
            max_call_depth: request
                .max_call_depth
                .map(checked_call_depth)
                .transpose()
                .map_err(|reason| PyValueError::new_err(format!("max_call_depth: {reason}")))?,
        },
    })
}

/// `NAME=VALUE` arguments, as the command line takes them.
pub(crate) fn pairs(values: std::collections::BTreeMap<String, String>) -> Vec<String> {
    values
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect()
}
