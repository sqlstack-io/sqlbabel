//! Why a tree was not written.

use std::fmt::{self, Display};

use crate::writing::constants::MAX_ADDED_CHARACTERS;

/// Why no SQL was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The writer has no recipe for this operation. The work is unfinished, not impossible.
    NoRecipe {
        /// The operation.
        operation: &'static str,
    },
    /// Only the warehouse the SQL came from gives this answer, and no SQL on another one can.
    OnlyAtHome {
        /// The operation.
        operation: &'static str,
    },
    /// The warehouse has no exact SQL for this, only SQL with a known difference, and those are not allowed here.
    OnlyWithDifference {
        /// The operation.
        operation: &'static str,
        /// The difference's name.
        difference: &'static str,
    },
    /// The recipe adds more characters than one operation may.
    TooLong {
        /// The operation.
        operation: &'static str,
        /// The characters it adds.
        added: usize,
    },
    /// The operation has the wrong number of operands, or one that is not what the operation says it is.
    WrongOperands {
        /// The operation.
        operation: &'static str,
        /// How many it was given.
        given: usize,
    },
    /// The recipe uses an operand the operation does not have.
    UnknownOperand {
        /// The operation.
        operation: &'static str,
    },
    /// The recipe leaves out an operand, so its answer cannot depend on it.
    UnusedOperand {
        /// The operation.
        operation: &'static str,
        /// Which one, from 0.
        operand: usize,
    },
    /// A name is empty, a name or text holds a NUL character, or a number has too many digits or is infinite or NaN.
    Unwritable,
}

impl Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRecipe { operation } => {
                write!(
                    formatter,
                    "{operation} is not written for this warehouse yet"
                )
            }
            Self::OnlyAtHome { operation } => {
                write!(
                    formatter,
                    "{operation} differs between warehouses, so it stays on its own"
                )
            }
            Self::OnlyWithDifference {
                operation,
                difference,
            } => write!(
                formatter,
                "{operation} can only be written with a known difference: {difference}"
            ),
            Self::TooLong { operation, added } => write!(
                formatter,
                "{operation} adds {added} characters, over the limit of {MAX_ADDED_CHARACTERS}"
            ),
            Self::WrongOperands { operation, given } => {
                write!(formatter, "{operation} was given {given} operands")
            }
            Self::UnknownOperand { operation } => {
                write!(
                    formatter,
                    "{operation}'s recipe uses an operand it does not have"
                )
            }
            Self::UnusedOperand { operation, operand } => {
                write!(
                    formatter,
                    "{operation}'s recipe leaves out operand {operand}"
                )
            }
            Self::Unwritable => formatter.write_str(
                "a name is empty, a name or text holds a NUL character, or a number has too many digits",
            ),
        }
    }
}

impl std::error::Error for Refusal {}
