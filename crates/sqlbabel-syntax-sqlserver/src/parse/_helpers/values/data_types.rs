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

/// SQL Server counts the decoded identifier in UTF-16 code units, excluding the delimiters.
fn is_xml_identifier(token: &Token) -> bool {
    const MAX_IDENTIFIER_UNITS: usize = 128;
    is_name(token) && (1..=MAX_IDENTIFIER_UNITS).contains(&token.value.encode_utf16().count())
}

/// The shared-tree type for a built-in name and its modifiers; others keep their written text.
fn built_in(name: &str, modifiers: &[Modifier], text: &str) -> DataType {
    let (first, second) = match modifiers {
        [] => (None, None),
        [Modifier::Number(n)] => (Some(*n), None),
        [Modifier::Number(n), Modifier::Number(m)] => (Some(*n), Some(*m)),
        _ => {
            return DataType::Custom {
                name: text.to_owned(),
            };
        }
    };
    let named = || DataType::Named {
        name: name.to_owned(),
        precision: first,
        scale: second,
        length: None,
    };
    match name {
        "INT" | "INTEGER" | "BIGINT" | "SMALLINT" | "TINYINT" | "BIT" | "REAL" | "DATE"
            if first.is_some() =>
        {
            named()
        }
        "FLOAT" | "TIME" | "CHAR" | "CHARACTER" | "VARCHAR" | "BINARY" | "VARBINARY"
            if second.is_some() =>
        {
            named()
        }
        "INT" | "INTEGER" => DataType::Int {
            length: None,
            integer_spelling: name == INTEGER_SPELLING,
            spelling: None,
        },
        "BIGINT" => DataType::BigInt {
            length: None,
            spelling: None,
        },
        "SMALLINT" => DataType::SmallInt {
            length: None,
            spelling: None,
        },
        "TINYINT" => DataType::TinyInt {
            length: None,
            spelling: None,
        },
        "BIT" => DataType::Bit { length: None },
        "DECIMAL" | "DEC" | "NUMERIC" => DataType::Decimal {
            precision: first,
            scale: second,
            spelling: None,
            empty_parens: false,
            empty_scale: false,
        },
        "REAL" => DataType::Float {
            precision: None,
            scale: None,
            real_spelling: true,
        },
        "FLOAT" => DataType::Double {
            precision: first,
            scale: None,
        },
        "DATE" => DataType::Date,
        "TIME" => DataType::Time {
            spelling: None,
            precision: first,
            timezone: false,
        },
        "CHAR" | "CHARACTER" => DataType::Char {
            length: first,
            empty_length: false,
        },
        "VARCHAR" => DataType::VarChar {
            length: first,
            parenthesized_length: first.is_some(),
        },
        "BINARY" => DataType::Binary { length: first },
        "VARBINARY" => DataType::VarBinary { length: first },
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
        let size_at = self.at - 1;
        let invalid_size = |parser: &Self| {
            let mut error = parser.error_at(size_at);
            if size == 0 {
                error.message =
                    format!("Length or precision specification 0 is invalid for {name}.");
            }
            error
        };
        if self.eat_char(',') {
            let negative = context == TypeContext::Column && self.eat_char('-');
            let scale = self.modifier_number()?;
            let precision = match context {
                TypeContext::Scalar => 1..=38,
                TypeContext::Column => 1..=8000,
                TypeContext::Identity => 0..=8000,
            };
            if size == 0 && !precision.contains(&size) {
                return Err(invalid_size(self));
            }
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
            return Err(invalid_size(self));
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
            self.xml_collection()?;
        }
        self.expect_char(')')
    }

    fn xml_collection(&mut self) -> Parsing<()> {
        if self.kw_in(0, &["CONTENT", "DOCUMENT"]) && !self.char_at(1, '.') {
            self.at += 1;
        }
        self.expect_token(is_xml_identifier)?;
        if self.eat_char('.') {
            self.expect_token(is_xml_identifier)?;
        }
        Ok(())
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
            self.at += 1;
            self.xml_collection()?;
            self.expect_char(')')?;
            return Ok(DataType::Custom {
                name: self.sql[first.start..self.last_end()].to_owned(),
            });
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
