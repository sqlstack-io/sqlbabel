//! `postgres_operator_resolves`: whether PostgreSQL finds an operator for operands of given types.

use crate::postgres::profile::_helpers::typing::operator_resolves;

/// Whether PostgreSQL resolves operator `name` over operands of these type spellings, left first, as its operator lookup does with implicit casts; a prefix operator takes one operand, and an untyped string literal is `None`. `None` when an operand's type is not in PostgreSQL's catalogue.
pub fn postgres_operator_resolves(name: &str, operands: &[Option<&str>]) -> Option<bool> {
    operator_resolves(name, operands)
}
