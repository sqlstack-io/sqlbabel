//! Data types: the built-in types with their lengths, precisions and scales, and user types.

use sqlbabel_syntax::DataType;

use crate::keywords::main::is_reserved::is_reserved;
use crate::parse::constants::{INTEGER_SPELLING, MAX_INTEGER_DIGITS, NCHAR_TYPE, XML_TYPE};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_any_name, is_name};
use crate::scan::models::{NumberKind, Token, TokenKind};

/// A type modifier: a number, or `MAX` for the variable-length types.
enum Modifier {
    Number(u32),
    Max,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TypeContext {
    Scalar,
    Column,
    Identity,
}

/// The shared-tree type for a built-in name and its modifiers; others keep their written text.
fn built_in(name: &str, modifiers: &[Modifier], text: &str) -> DataType {
    let first: Option<u32> = match modifiers.first() {
        Some(Modifier::Number(number)) => Some(*number),
        _ => None,
    };
    let second: Option<u32> = match modifiers.get(1) {
        Some(Modifier::Number(number)) => Some(*number),
        _ => None,
    };
    let max: bool = matches!(modifiers.first(), Some(Modifier::Max));
    match (name, max) {
        ("INT" | "INTEGER", _) => DataType::Int {
            length: None,
            integer_spelling: name == INTEGER_SPELLING,
            spelling: None,
        },
        ("BIGINT", _) => DataType::BigInt {
            length: None,
            spelling: None,
        },
        ("SMALLINT", _) => DataType::SmallInt {
            length: None,
            spelling: None,
        },
        ("TINYINT", _) => DataType::TinyInt {
            length: None,
            spelling: None,
        },
        ("BIT", _) => DataType::Bit { length: None },
        ("DECIMAL" | "DEC" | "NUMERIC", _) => DataType::Decimal {
            precision: first,
            scale: second,
            spelling: None,
            empty_parens: false,
            empty_scale: false,
        },
        ("REAL", _) => DataType::Float {
            precision: None,
            scale: None,
            real_spelling: true,
        },
        ("FLOAT", _) => DataType::Double {
            precision: first,
            scale: None,
        },
        ("DATE", _) => DataType::Date,
        ("TIME", _) => DataType::Time {
            spelling: None,
            precision: first,
            timezone: false,
        },
        ("CHAR" | "CHARACTER", _) => DataType::Char {
            length: first,
            empty_length: false,
        },
        ("VARCHAR", false) => DataType::VarChar {
            length: first,
            parenthesized_length: first.is_some(),
        },
        ("BINARY", _) => DataType::Binary { length: first },
        ("VARBINARY", false) => DataType::VarBinary { length: first },
        _ => DataType::Custom {
            name: text.to_owned(),
        },
    }
}

impl<'sql> Parser<'sql> {
    fn modifier_number(&mut self) -> Parsing<u32> {
        self.expect_token(|token| {
            token.kind == TokenKind::Number(NumberKind::Integer)
                && token.value.len() <= MAX_INTEGER_DIGITS
        })?
        .value
        .parse()
        .map_err(|_| self.error_at(self.at - 1))
    }

    /// PARSEONLY allows a wider precision in column definitions than in variables and casts.
    fn type_modifiers(&mut self, name: &str, context: TypeContext) -> Parsing<Vec<Modifier>> {
        if self.eat_kw("MAX") {
            if context == TypeContext::Identity
                || matches!(name, "CHAR" | "CHARACTER" | "NCHAR" | "BINARY")
                || (context == TypeContext::Scalar && matches!(name, "DEC" | "DECIMAL" | "NUMERIC"))
            {
                return Err(self.error_at(self.at - 1));
            }
            return Ok(vec![Modifier::Max]);
        }
        let size = self.modifier_number()?;
        if self.eat_char(',') {
            let negative = context == TypeContext::Column && self.eat_char('-');
            let scale = self.modifier_number()?;
            let precision = match context {
                TypeContext::Scalar => 1..=38,
                TypeContext::Column => 1..=8000,
                TypeContext::Identity => 0..=8000,
            };
            if !precision.contains(&size) || scale > size || (negative && scale != 0) {
                return Err(self.error());
            }
            return Ok(vec![Modifier::Number(size), Modifier::Number(scale)]);
        }
        let range = match (context, name) {
            (TypeContext::Identity, _) => 0..=8000,
            (_, "TIME" | "DATETIME2" | "DATETIMEOFFSET") => 0..=7,
            _ => 1..=8000,
        };
        if !range.contains(&size) {
            return Err(self.error_at(self.at - 1));
        }
        Ok(vec![Modifier::Number(size)])
    }

    /// DECLARE keeps the complete type spelling, including the XML collection and mode.
    pub(crate) fn declaration_type(&mut self) -> Parsing<()> {
        let offset = if self.char_at(1, '.') { 2 } else { 0 };
        if !self.char_at(offset + 1, '(')
            || !self
                .peek_at(offset)
                .is_some_and(|token| token.value.eq_ignore_ascii_case(XML_TYPE) && is_name(token))
        {
            self.data_type()?;
            return Ok(());
        }
        if offset != 0 {
            self.name()?;
            self.expect_char('.')?;
        }
        self.name()?;
        self.expect_char('(')?;
        if self.is(|token| token.kind == TokenKind::Number(NumberKind::Integer)) {
            self.type_modifiers(XML_TYPE, TypeContext::Scalar)?;
        } else {
            if self.kw_in(0, &["CONTENT", "DOCUMENT"]) && !self.char_at(1, '.') {
                self.at += 1;
            }
            self.name()?;
            if self.eat_char('.') {
                self.name()?;
            }
        }
        self.expect_char(')')
    }

    pub(crate) fn data_type(&mut self) -> Parsing<DataType> {
        self.parse_type(TypeContext::Scalar)
    }

    pub(crate) fn column_type(&mut self) -> Parsing<DataType> {
        self.parse_type(TypeContext::Column)
    }

    pub(crate) fn identity_type(&mut self) -> Parsing<DataType> {
        self.parse_type(TypeContext::Identity)
    }

    /// A data type: `[schema.]name [( n [, m] | MAX )]`, with the two-word spellings.
    fn parse_type(&mut self, context: TypeContext) -> Parsing<DataType> {
        let first: Token = self.expect_token(is_any_name)?;
        let quoted: bool = first.kind != TokenKind::Word;
        let mut name: String = first.value.to_ascii_uppercase();
        let mut written: String = self.sql[first.start..first.end].to_owned();
        if self.is_char('.') {
            if !quoted && is_reserved(&first.value) {
                return Err(self.error_at(self.at - 1));
            }
            self.at += 1;
            let second: Token = self.expect_token(is_name)?;
            written = format!("{written}.{}", &self.sql[second.start..second.end]);
            name = second.value.to_ascii_uppercase();
        } else if !quoted {
            let two_words: Option<&str> = match (name.as_str(), self.word_at(0).as_deref()) {
                ("DOUBLE", Some("PRECISION")) => Some("FLOAT"),
                ("CHAR" | "CHARACTER", Some("VARYING")) => Some("VARCHAR"),
                ("NATIONAL", Some("CHAR" | "CHARACTER")) => Some("NCHAR"),
                ("NATIONAL", Some("TEXT")) => Some("NTEXT"),
                ("BINARY", Some("VARYING")) => Some("VARBINARY"),
                _ => None,
            };
            if two_words.is_none() && is_reserved(&name) {
                return Err(self.error_at(self.at - 1));
            }
            if let Some(two_words) = two_words {
                self.at += 1;
                name = two_words.to_owned();
                if name == NCHAR_TYPE && self.eat_kw("VARYING") {
                    name = "NVARCHAR".to_owned();
                }
                written = name.clone();
            } else {
                written = name.clone();
            }
        }
        let mut modifiers: Vec<Modifier> = Vec::new();
        if name == XML_TYPE && self.is_char('(') && self.peek_at(1).is_some_and(is_name) {
            if self.char_at(2, ',') {
                return Err(self.error_at(self.at + 2));
            }
            return Err(self.gap("xml_schema_collection", self.offset()));
        }
        if self.is_char('(') {
            self.at += 1;
            modifiers = self.type_modifiers(&name, context)?;
            self.expect_char(')')?;
            let rendered: Vec<String> = modifiers
                .iter()
                .map(|modifier| match modifier {
                    Modifier::Number(number) => number.to_string(),
                    Modifier::Max => "MAX".to_owned(),
                })
                .collect();
            written = format!("{written}({})", rendered.join(", "));
        }
        Ok(match quoted || written.contains('.') {
            true => DataType::Custom { name: written },
            false => built_in(&name, &modifiers, &written),
        })
    }
}
