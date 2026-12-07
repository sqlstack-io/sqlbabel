use crate::expressions::operators::models::Parameter;

pub(crate) struct ParameterJsonTestCase {
    pub(crate) description: &'static str,
    pub(crate) parameter: Parameter,
    pub(crate) expected_json: &'static str,
}
