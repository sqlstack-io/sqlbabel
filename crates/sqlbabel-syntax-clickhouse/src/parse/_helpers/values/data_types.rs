//! `ParserDataType`: a type kept with its name as written, since type names are case-sensitive.

use sqlbabel_syntax::DataType;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::{Identifier, Literal};
use sqlbabel_syntax::expressions::types::models::{
    ClickHouseDataType, ClickHouseTypeArgument, StructField,
};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};
use crate::parse::_helpers::tree::nodes::{binary, boolean, column_from, literal, null, string};
use crate::parse::_helpers::values::primary::string_token;
use crate::parse::constants::{
    ENUM_TYPE_NAMES, TYPE_NAME_REFUSED, TYPE_SUFFIXES, VERSIONED_AGGREGATE_TYPE,
};
use crate::scan::main::unquote::unquote;
use crate::scan::models::TokenKind;

impl Parser<'_> {
    /// `ParserDataType`: a type name, its suffix words, and its arguments in brackets.
    pub(crate) fn data_type(&mut self) -> Parsing<DataType> {
        self.deeper(|parser| parser.data_type_inner())
    }

    fn data_type_inner(&mut self) -> Parsing<DataType> {
        let Some(token) = self.peek().cloned().filter(is_identifier) else {
            return Err(self.error());
        };
        let name: String = match token.kind {
            TokenKind::QuotedIdentifier => unquote(&token.value),
            _ => token.value.clone(),
        };
        let upper: String = name.to_ascii_uppercase();
        if !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '$'
        }) || TYPE_NAME_REFUSED.contains(&upper.as_str())
        {
            return Err(self.error());
        }
        self.at += 1;
        let (words, display_width) = self.type_suffix(&upper)?;
        if self.is(TokenKind::Comma) && self.kind_at(1, TokenKind::ClosingRoundBracket) {
            self.at += 1;
        }
        let mut written: ClickHouseDataType = ClickHouseDataType {
            name,
            words,
            display_width,
            arguments: None,
        };
        if ENUM_TYPE_NAMES.contains(&upper.as_str()) && self.is(TokenKind::OpeningRoundBracket) {
            let elements = self.optional(|parser| {
                parser.at += 1;
                let elements = parser.comma_list(|parser| parser.enum_element())?;
                parser.expect_kind(TokenKind::ClosingRoundBracket)?;
                Ok(elements)
            });
            if let Some(elements) = elements {
                written.arguments = Some(elements);
                return Ok(shared_or_written(written));
            }
        }
        if !self.eat(TokenKind::OpeningRoundBracket) {
            return Ok(shared_or_written(written));
        }
        let mut arguments: Vec<ClickHouseTypeArgument> = Vec::new();
        let versioned: bool =
            written.name == VERSIONED_AGGREGATE_TYPE && self.is(TokenKind::Number);
        if versioned {
            let version: String = self.tokens[self.at].value.clone();
            self.at += 1;
            arguments.push(ClickHouseTypeArgument::Value {
                value: literal(Literal::Number(version)),
            });
        }
        loop {
            if !arguments.is_empty() && !self.eat(TokenKind::Comma) {
                break;
            }
            let Some(argument) = self.type_argument(&written.name, arguments.len(), versioned)
            else {
                break;
            };
            arguments.push(argument);
        }
        self.expect_kind(TokenKind::ClosingRoundBracket)?;
        written.arguments = Some(arguments);
        Ok(shared_or_written(written))
    }

    /// The words some type names take after them: `DOUBLE PRECISION`, `INT(11) UNSIGNED`, ….
    fn type_suffix(&mut self, upper: &str) -> Parsing<(Vec<String>, Option<String>)> {
        if let Some((_, suffixes)) = TYPE_SUFFIXES.iter().find(|(name, _)| *name == upper) {
            let mut words: Vec<String> = Vec::new();
            if let Some(found) = suffixes.iter().find(|found| self.kws(found)) {
                words = self.tokens[self.at..self.at + found.len()]
                    .iter()
                    .map(|token| token.value.clone())
                    .collect();
                self.at += found.len();
            }
            return Ok((words, None));
        }
        if !upper.contains("INT") {
            return Ok((Vec::new(), None));
        }
        let mut display_width: Option<String> = None;
        if self.eat(TokenKind::OpeningRoundBracket) {
            if self.is(TokenKind::Number) {
                display_width = Some(self.tokens[self.at].value.clone());
                self.at += 1;
            }
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
        }
        let words: Vec<String> = self
            .peek()
            .filter(|_| self.kw_in(0, &["SIGNED", "UNSIGNED"]))
            .map(|token| vec![token.value.clone()])
            .unwrap_or_default();
        self.at += words.len();
        Ok((words, display_width))
    }

    /// `'name' = [-]number` of an enum type.
    fn enum_element(&mut self) -> Parsing<ClickHouseTypeArgument> {
        let Some(name) = self.peek().cloned().filter(|token| {
            token.kind == TokenKind::StringLiteral && !token.value.starts_with(['b', 'B', 'x', 'X'])
        }) else {
            return Err(self.error());
        };
        self.at += 1;
        self.expect_kind(TokenKind::Equals)?;
        let negative: bool = self.eat(TokenKind::Minus);
        let digits: String = self
            .peek()
            .filter(|token| token.kind == TokenKind::Number)
            .map(|token| token.value.clone())
            .ok_or_else(|| self.error())?;
        self.at += 1;
        let value: String = match negative {
            true => format!("-{digits}"),
            false => digits,
        };
        Ok(ClickHouseTypeArgument::EnumElement {
            label: string(&unquote(&name.value)),
            value: Some(literal(Literal::Number(value))),
        })
    }

    /// One argument of type `name` at `index`, as each parser tries in turn; none when none parses.
    fn type_argument(
        &mut self,
        name: &str,
        index: usize,
        versioned: bool,
    ) -> Option<ClickHouseTypeArgument> {
        match name {
            "Nested" => self.optional(|parser| parser.name_type_pair()),
            "Tuple" => self
                .optional(|parser| parser.name_type_pair())
                .or_else(|| self.optional(|parser| parser.type_only())),
            "Dynamic" => self.optional(|parser| {
                let setting: Identifier = parser.ident()?;
                parser.expect_kind(TokenKind::Equals)?;
                Ok(ClickHouseTypeArgument::Setting {
                    name: vec![setting],
                    value: parser.type_number()?,
                })
            }),
            "AggregateFunction" | "SimpleAggregateFunction" => {
                match index == usize::from(versioned) {
                    true => self.optional(|parser| {
                        let parts: Vec<Identifier> = parser.compound_identifier()?;
                        let function: Expression = match parser.eat(TokenKind::OpeningRoundBracket)
                        {
                            true => parser.function_layer(parts)?,
                            false => column_from(parts),
                        };
                        Ok(ClickHouseTypeArgument::Function { function })
                    }),
                    false => self.optional(|parser| parser.type_only()),
                }
            }
            _ if name.eq_ignore_ascii_case("json") => {
                self.optional(|parser| parser.json_argument())
            }
            _ => self
                .optional(|parser| parser.literal_argument(name))
                .or_else(|| self.optional(|parser| parser.type_only())),
        }
    }

    /// A literal argument; `label = value` and an enum's bare label are enum elements, `a = b = c` as `(a = b) = c`.
    fn literal_argument(&mut self, name: &str) -> Parsing<ClickHouseTypeArgument> {
        let first: Expression = self.type_literal()?;
        if !self.eat(TokenKind::Equals) {
            return Ok(
                match ENUM_TYPE_NAMES.contains(&name.to_ascii_uppercase().as_str()) {
                    true => ClickHouseTypeArgument::EnumElement {
                        label: first,
                        value: None,
                    },
                    false => ClickHouseTypeArgument::Value { value: first },
                },
            );
        }
        let mut label: Expression = first;
        let mut value: Expression = self.type_literal()?;
        while self.eat(TokenKind::Equals) {
            label = binary(Expression::Eq, label, value);
            value = self.type_literal()?;
        }
        Ok(ClickHouseTypeArgument::EnumElement {
            label,
            value: Some(value),
        })
    }

    /// A nested type as an argument.
    fn type_only(&mut self) -> Parsing<ClickHouseTypeArgument> {
        Ok(ClickHouseTypeArgument::Type {
            data_type: Box::new(self.data_type()?),
        })
    }

    /// `ParserNameTypePair`: `name Type`.
    fn name_type_pair(&mut self) -> Parsing<ClickHouseTypeArgument> {
        let name: Identifier = self.ident()?;
        Ok(ClickHouseTypeArgument::Field {
            name,
            data_type: Box::new(self.data_type()?),
        })
    }

    /// `ParserLiteral` in a type's arguments: a number, string, `NULL`, `TRUE` or `FALSE`.
    fn type_literal(&mut self) -> Parsing<Expression> {
        if self.is(TokenKind::Minus) || self.is(TokenKind::Plus) {
            let sign: &str = if self.is(TokenKind::Minus) { "-" } else { "+" };
            self.at += 1;
            let number: Expression = self.type_number()?;
            return Ok(match number {
                Expression::Literal(written) => match *written {
                    Literal::Number(digits) => literal(Literal::Number(format!("{sign}{digits}"))),
                    other => Expression::Literal(Box::new(other)),
                },
                other => other,
            });
        }
        let Some(token) = self.peek().cloned() else {
            return Err(self.error());
        };
        if token.kind == TokenKind::Number {
            return self.type_number();
        }
        if token.kind == TokenKind::StringLiteral {
            self.at += 1;
            return Ok(string_token(&token.value));
        }
        if self.kw_in(0, &["NULL"]) {
            self.at += 1;
            return Ok(null());
        }
        if self.kw_in(0, &["TRUE", "FALSE"]) {
            self.at += 1;
            return Ok(boolean(token.value.eq_ignore_ascii_case("TRUE")));
        }
        Err(self.error())
    }

    /// A number token as a literal.
    fn type_number(&mut self) -> Parsing<Expression> {
        let digits: String = self
            .peek()
            .filter(|token| token.kind == TokenKind::Number)
            .map(|token| token.value.clone())
            .ok_or_else(|| self.error())?;
        self.at += 1;
        Ok(literal(Literal::Number(digits)))
    }

    /// `ObjectArgumentParser`: `SKIP REGEXP 'r'`, `SKIP path`, `path = n` or `path Type`.
    fn json_argument(&mut self) -> Parsing<ClickHouseTypeArgument> {
        if self.eat_kw("SKIP") {
            if self.eat_kw("REGEXP") {
                let pattern = self
                    .peek()
                    .filter(|token| token.kind == TokenKind::StringLiteral)
                    .map(|token| unquote(&token.value))
                    .ok_or_else(|| self.error())?;
                self.at += 1;
                return Ok(ClickHouseTypeArgument::SkipRegexp { pattern });
            }
            return Ok(ClickHouseTypeArgument::Skip {
                segments: self.compound_identifier()?,
            });
        }
        let segments: Vec<Identifier> = self.compound_identifier()?;
        if self.eat(TokenKind::Equals) {
            return Ok(ClickHouseTypeArgument::Setting {
                name: segments,
                value: self.type_number()?,
            });
        }
        Ok(ClickHouseTypeArgument::TypedPath {
            segments,
            data_type: Box::new(self.data_type()?),
        })
    }
}

/// The shared type for the exact spellings `Nullable`, `Array`, `Map` and `Tuple`, else the type as written.
fn shared_or_written(written: ClickHouseDataType) -> DataType {
    if !written.words.is_empty() || written.display_width.is_some() {
        return clickhouse(written);
    }
    let Some(arguments) = written.arguments.as_deref() else {
        return clickhouse(written);
    };
    let types: Vec<&DataType> = arguments
        .iter()
        .filter_map(|argument| match argument {
            ClickHouseTypeArgument::Type { data_type } => Some(data_type.as_ref()),
            _ => None,
        })
        .collect();
    let all_types: bool = types.len() == arguments.len();
    match (written.name.as_str(), types.as_slice()) {
        ("Nullable", [inner]) if all_types => DataType::Nullable {
            inner: Box::new((*inner).clone()),
        },
        ("Array", [element]) if all_types => DataType::Array {
            element_type: Box::new((*element).clone()),
            dimension: None,
        },
        ("Map", [key, value]) if all_types => DataType::Map {
            key_type: Box::new((*key).clone()),
            value_type: Box::new((*value).clone()),
        },
        ("Tuple", _) if !arguments.is_empty() => match tuple_fields(arguments) {
            Some(fields) => DataType::Struct {
                fields,
                nested: true,
            },
            None => clickhouse(written),
        },
        _ => clickhouse(written),
    }
}

/// A `Tuple`'s elements as struct fields: a named one by its name as written, an unnamed one as "".
fn tuple_fields(arguments: &[ClickHouseTypeArgument]) -> Option<Vec<StructField>> {
    arguments
        .iter()
        .map(|argument| match argument {
            ClickHouseTypeArgument::Type { data_type } => {
                Some(StructField::new(String::new(), (**data_type).clone()))
            }
            ClickHouseTypeArgument::Field { name, data_type } => {
                Some(StructField::new(written_name(name), (**data_type).clone()))
            }
            _ => None,
        })
        .collect()
}

/// A name as written: a quoted one in double quotes, as a delimited identifier.
fn written_name(name: &Identifier) -> String {
    match name.quoted {
        true => format!("\"{}\"", name.name.replace('"', "\"\"")),
        false => name.name.clone(),
    }
}

fn clickhouse(written: ClickHouseDataType) -> DataType {
    DataType::ClickHouse {
        clickhouse_type: Box::new(written),
    }
}
