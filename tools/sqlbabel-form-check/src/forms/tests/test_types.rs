pub(crate) struct FloatColumnTestCase {
    pub(crate) description: &'static str,
    pub(crate) warehouse: &'static str,
    pub(crate) bits: u16,
    pub(crate) expected_unread: Option<&'static str>,
}

pub(crate) struct ZeroSignTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_names: &'static [&'static str],
}
