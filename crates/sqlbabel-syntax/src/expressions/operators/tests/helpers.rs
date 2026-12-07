use crate::expressions::operators::models::{Parameter, ParameterStyle};
use crate::expressions::types::models::DataType;
use crate::tokens::models::SourceSpan;

/// A parameter named `p` with the given style, expression and type.
pub(crate) fn parameter(
    style: ParameterStyle,
    expression: Option<&str>,
    data_type: Option<DataType>,
) -> Parameter {
    Parameter {
        name: Some("p".to_owned()),
        index: None,
        style,
        quoted: false,
        string_quoted: false,
        expression: expression.map(str::to_owned),
        data_type,
        span: SourceSpan::default(),
    }
}
