pub(crate) struct FloatColumnTestCase {
    pub(crate) description: &'static str,
    pub(crate) warehouse: &'static str,
    pub(crate) bits: u16,
    pub(crate) expected_unread: Option<&'static str>,
}
