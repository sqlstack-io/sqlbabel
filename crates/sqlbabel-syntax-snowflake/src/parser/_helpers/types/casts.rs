//! Parser types: casts.

use crate::parser::_helpers::types::data_types::convert_name_is_known_custom;
use crate::parser::constants::CHAR;
use crate::parser::constants::CHARACTER;
use crate::parser::constants::INTEGER;
use crate::parser::constants::NATIONAL;
use crate::parser::constants::NCHAR;
use crate::parser::constants::NVARCHAR;
use crate::parser::constants::REAL;
use crate::parser::constants::TABLE_TYPE;
use crate::parser::models::Parser;
use crate::parser::models::ParserDepthScope;
use sqlbabel_syntax::expressions::names::main::identifier_from_token::identifier_from_token;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::operators::models::Case;
use sqlbabel_syntax::expressions::operators::models::Cast;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::expressions::types::models::DataType;
use sqlbabel_syntax::expressions::types::models::IntervalQualifier;
use sqlbabel_syntax::expressions::types::models::IntervalUnit;
use sqlbabel_syntax::expressions::types::models::IntervalUnitSpec;
use sqlbabel_syntax::expressions::types::models::TableArgumentType;
use sqlbabel_syntax::tokens::models::SeparatorSpans;
use sqlbabel_syntax::tokens::models::SourceSpan;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

impl Parser {
    /// Check (without consuming) if the next tokens match a sequence of keywords by text (case-insensitive)
    pub(crate) fn check_text_seq(&self, keywords: &[&str]) -> bool {
        for (i, &kw) in keywords.iter().enumerate() {
            if self.current + i >= self.tokens.len() {
                return false;
            }
            let token = &self.tokens[self.current + i];
            if Self::text_match_excludes_token(token.token_type)
                || !token.text.eq_ignore_ascii_case(kw)
            {
                return false;
            }
        }
        true
    }

    /// Match any of the given texts (case-insensitive)
    pub(crate) fn match_texts(&mut self, texts: &[&str]) -> bool {
        if self.is_at_end() {
            return false;
        }
        if !self.current_token_allows_text_match() {
            return false;
        }
        for text in texts {
            if self.peek_text().eq_ignore_ascii_case(text) {
                self.skip();
                return true;
            }
        }
        false
    }

    /// Parse CASE expression
    pub(crate) fn parse_case(&mut self) -> Result<Expression> {
        let mut keywords = SeparatorSpans::default();
        self.expect_token(TokenType::Case)?;
        keywords.0.extend(self.token_range(self.current - 1).0);
        let case_comments = self.previous_trailing_comments().to_vec();

        let operand = if !self.check(TokenType::When) {
            Some(self.parse_expression()?)
        } else {
            None
        };

        let mut when_spans = SeparatorSpans::default();
        let mut whens: Vec<(Expression, Expression)> = Vec::new();
        while self.match_token(TokenType::When) {
            keywords.0.extend(self.token_range(self.current - 1).0);
            let when_at = self.current - 1;
            let condition = self.parse_expression()?;
            when_spans.0.extend(self.source_range(when_at).0);
            self.expect_token(TokenType::Then)?;
            keywords.0.extend(self.token_range(self.current - 1).0);
            let result = self.parse_expression()?;

            whens.push((condition, result));
        }

        let mut else_span = SourceSpan::default();
        let else_ = if self.match_token(TokenType::Else) {
            let else_at = self.current - 1;
            keywords.0.extend(self.token_range(else_at).0);
            let value = self.parse_expression()?;
            else_span = self.source_range(else_at);
            Some(value)
        } else {
            None
        };

        self.expect_token(TokenType::End)?;
        keywords.0.extend(self.token_range(self.current - 1).0);

        Ok(Expression::Case(Box::new(Case {
            when_spans,
            operand,
            whens,
            else_,
            comments: case_comments,
            inferred_type: None,
            span: SourceSpan::default(),
            keyword_spans: keywords,
            else_span,
        })))
    }

    /// Parses a cast operand without its AS/type separator, as a nested expression context.
    pub(crate) fn parse_cast_operand(&mut self) -> Result<Expression> {
        let outer_path = std::mem::take(&mut self.parsing_duckdb_json_path);
        let result = self.with_recursive_stack(|parser| parser.parse_duckdb_json_arrow());
        self.parsing_duckdb_json_path = outer_path;
        result
    }

    /// Parse CAST expression
    pub(crate) fn parse_cast(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::Cast)?;
        self.expect_token(TokenType::LParen)?;
        let expr = self.parse_cast_operand()?;

        let expr = { expr };

        let expr = self.try_clickhouse_implicit_alias(expr);

        self.expect_token(TokenType::As)?;

        let expr = {
            {
                expr
            }
        };

        let data_type = self.parse_data_type()?;

        let default = if self.match_token(TokenType::Default) {
            let default_val = self.parse_primary()?;
            if !self.match_text_seq(&["ON", "CONVERSION", "ERROR"]) {
                return Err(self.parse_error("Expected ON CONVERSION ERROR"));
            }
            Some(Box::new(default_val))
        } else {
            None
        };

        let format = if self.match_token(TokenType::Format) {
            let wrapped = self.match_token(TokenType::LParen);
            let fmt_expr = self.parse_primary()?;
            if wrapped {
                self.expect_token(TokenType::RParen)?;
            }
            let fmt_with_tz = if self.match_text_seq(&["AT", "TIME", "ZONE"]) {
                let zone = self.parse_primary()?;
                Expression::AtTimeZone(Box::new(
                    sqlbabel_syntax::expressions::typed_functions::models::AtTimeZone {
                        this: fmt_expr,
                        zone,
                    },
                ))
            } else {
                fmt_expr
            };
            Some(Box::new(fmt_with_tz))
        } else if !self.applies_snowflake_context_rules() && self.match_token(TokenType::Comma) {
            Some(Box::new(self.parse_expression()?))
        } else {
            None
        };

        self.expect_token(TokenType::RParen)?;
        let trailing_comments = self.previous_trailing_comments().to_vec();

        Ok(Expression::Cast(Box::new(Cast {
            this: expr,
            to: data_type,
            trailing_comments,
            double_colon_syntax: false,
            typed_literal: false,
            format,
            default,
            inferred_type: None,
            span: SourceSpan::default(),
        })))
    }

    /// Parse TRY_CAST expression
    pub(crate) fn parse_try_cast(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::TryCast)?;
        self.expect_token(TokenType::LParen)?;
        let expr = self.parse_cast_operand()?;
        self.expect_token(TokenType::As)?;
        let data_type = self.parse_data_type()?;

        let format = if self.match_token(TokenType::Format) {
            Some(Box::new(self.parse_expression()?))
        } else {
            None
        };

        self.expect_token(TokenType::RParen)?;
        let trailing_comments = self.previous_trailing_comments().to_vec();

        Ok(Expression::TryCast(Box::new(Cast {
            this: expr,
            to: data_type,
            trailing_comments,
            double_colon_syntax: false,
            typed_literal: false,
            format,
            default: None,
            inferred_type: None,
            span: SourceSpan::default(),
        })))
    }

    /// Parse SAFE_CAST expression (BigQuery)
    pub(crate) fn parse_safe_cast(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::SafeCast)?;
        self.expect_token(TokenType::LParen)?;
        let expr = self.parse_cast_operand()?;
        self.expect_token(TokenType::As)?;
        let data_type = self.parse_data_type()?;

        let format = if self.match_token(TokenType::Format) {
            Some(Box::new(self.parse_expression()?))
        } else {
            None
        };

        self.expect_token(TokenType::RParen)?;
        let trailing_comments = self.previous_trailing_comments().to_vec();

        Ok(Expression::SafeCast(Box::new(Cast {
            this: expr,
            to: data_type,
            trailing_comments,
            double_colon_syntax: false,
            typed_literal: false,
            format,
            default: None,
            inferred_type: None,
            span: SourceSpan::default(),
        })))
    }

    /// Recognize equivalent signed 128-bit type names across parser entry points.
    pub(crate) fn is_int128_type_name(&self, name: &str) -> bool {
        name.eq_ignore_ascii_case("INT128") || name.eq_ignore_ascii_case("HUGEINT")
    }

    /// Reads Snowflake's `( n )` after an interval field; Vertica's `SECOND(3)` is read elsewhere.
    pub(crate) fn parse_interval_field_precision(&mut self, unit: String) -> Result<String> {
        use crate::parser::constants::{
            SECOND_PREVIOUS_OFFSET, SNOWFLAKE_INTERVAL_FRACTION, SNOWFLAKE_INTERVAL_LEADING,
            SNOWFLAKE_INTERVAL_SECOND,
        };
        if !self.is_snowflake() || !self.check(TokenType::LParen) {
            return Ok(unit);
        }
        let after_to = self.current >= SECOND_PREVIOUS_OFFSET
            && self.tokens[self.current - SECOND_PREVIOUS_OFFSET].token_type == TokenType::To;
        let range = match after_to && unit == SNOWFLAKE_INTERVAL_SECOND {
            true => SNOWFLAKE_INTERVAL_FRACTION,
            false => SNOWFLAKE_INTERVAL_LEADING,
        };
        self.skip();
        let number = self.check(TokenType::Number);
        match self.peek_text().parse::<u8>() {
            Ok(digits) if number && range.contains(&digits) => {
                self.skip();
                self.expect_token(TokenType::RParen)?;
                Ok(format!("{unit}({digits})"))
            }
            _ => Err(self.parse_error(format!(
                "Expected an interval precision from {} to {}",
                range.start(),
                range.end()
            ))),
        }
    }

    /// Reads Snowflake's interval literal qualifier when a field has a precision, as `DAY(9) TO SECOND(3)`.
    pub(crate) fn try_parse_snowflake_interval_qualifier(
        &mut self,
    ) -> Result<Option<IntervalUnitSpec>> {
        let precise = self.is_type_at(1, TokenType::LParen)
            || self.is_to_at(1)
                && self.interval_field_at(2).is_some()
                && self.is_type_at(3, TokenType::LParen);
        let Some(this) = self
            .interval_field_at(0)
            .filter(|_| precise && self.applies_snowflake_context_rules())
        else {
            return Ok(None);
        };
        self.skip();
        let leading_precision = self.parse_snowflake_interval_precision()?;
        let mut qualifier = IntervalQualifier {
            this,
            leading_precision,
            expression: None,
            fractional_precision: None,
        };
        if let Some(end) = self.interval_field_at(1).filter(|_| self.is_to_at(0)) {
            self.skip();
            self.skip();
            qualifier.expression = Some(end);
            if end == IntervalUnit::Second {
                qualifier.fractional_precision = self.parse_snowflake_interval_precision()?;
            }
        }
        Ok(Some(IntervalUnitSpec::Qualifier(qualifier)))
    }

    /// Whether the token `offset` ahead has type `token_type`.
    fn is_type_at(&self, offset: usize, token_type: TokenType) -> bool {
        self.tokens
            .get(self.current + offset)
            .is_some_and(|token| token.token_type == token_type)
    }

    /// Whether the token `offset` ahead is TO.
    fn is_to_at(&self, offset: usize) -> bool {
        self.tokens
            .get(self.current + offset)
            .is_some_and(|token| token.text.eq_ignore_ascii_case("TO"))
    }

    /// The Snowflake interval field `offset` ahead: YEAR, MONTH, DAY, HOUR, MINUTE or SECOND.
    fn interval_field_at(&self, offset: usize) -> Option<IntervalUnit> {
        let text = self
            .tokens
            .get(self.current + offset)?
            .text
            .to_ascii_uppercase();
        match text.as_str() {
            "YEAR" => Some(IntervalUnit::Year),
            "MONTH" => Some(IntervalUnit::Month),
            "DAY" => Some(IntervalUnit::Day),
            "HOUR" => Some(IntervalUnit::Hour),
            "MINUTE" => Some(IntervalUnit::Minute),
            "SECOND" => Some(IntervalUnit::Second),
            _ => None,
        }
    }

    /// Reads an optional `( n )` interval field precision.
    fn parse_snowflake_interval_precision(&mut self) -> Result<Option<u32>> {
        if !self.match_token(TokenType::LParen) {
            return Ok(None);
        }
        let number = self.check(TokenType::Number);
        let digits = match self.peek_text().parse::<u32>() {
            Ok(digits) if number => digits,
            _ => return Err(self.parse_error("Expected an interval precision")),
        };
        self.skip();
        self.expect_token(TokenType::RParen)?;
        Ok(Some(digits))
    }

    /// Refuses Snowflake's INTERVAL type without a field, or with TO and no field after it.
    pub(crate) fn refuse_snowflake_bare_interval(
        &self,
        unit: &Option<String>,
        to: &Option<String>,
    ) -> Result<()> {
        let dangling_to = to.is_none() && self.previous().token_type == TokenType::To;
        match self.is_snowflake() && (unit.is_none() || dangling_to) {
            true => {
                Err(self.parse_error("Expected an interval field such as DAY or YEAR TO MONTH"))
            }
            false => Ok(()),
        }
    }

    /// Parse a data type.
    pub(crate) fn parse_data_type(&mut self) -> Result<DataType> {
        if self.applies_snowflake_context_rules()
            && matches!(
                self.peek().token_type,
                TokenType::Var | TokenType::Identifier
            )
            && ["PRECISION", "VARYING"]
                .iter()
                .any(|word| self.peek().text.eq_ignore_ascii_case(word))
        {
            return Err(self.parse_error("Expected a data type, not PRECISION or VARYING alone"));
        }
        let data_type = self.with_parser_depth(|parser| parser.parse_data_type_inner())?;
        self.within_type_depth(data_type.nesting_depth())?;
        Ok(self.normalize_dialect_data_type(data_type))
    }

    /// The column types of a `TABLE ( ... )` argument type, after its opening parenthesis; a column is never another TABLE.
    #[inline(never)]
    fn parse_table_argument_type(&mut self) -> Result<DataType> {
        let mut column_types: Vec<DataType> = Vec::new();
        loop {
            if self.check(TokenType::Table) {
                return Err(self.parse_error("Expected a type parameter, not a reserved keyword"));
            }
            column_types.push(self.parse_data_type()?);
            if !self.match_token(TokenType::Comma) {
                break;
            }
        }
        self.expect_token(TokenType::RParen)?;
        Ok(DataType::Table(TableArgumentType { column_types }))
    }

    /// Applies dialect type aliasing after parsing a type, such as Vertica's 64-bit integers.
    pub(crate) fn normalize_dialect_data_type(&self, data_type: DataType) -> DataType {
        data_type
    }

    #[inline(never)]
    pub(crate) fn parse_data_type_inner(&mut self) -> Result<DataType> {
        if let Some(data_type) = self.parse_vertica_data_type()? {
            return Ok(data_type);
        }
        if self.check(TokenType::Geometry) {
            let _token = self.advance()?;
            let (subtype, srid) = self.parse_spatial_type_args()?;
            return Ok(DataType::Geometry {
                subtype,
                srid,
                crs: None,
            });
        }
        if self.applies_snowflake_context_rules()
            && self.check(TokenType::Table)
            && self.check_next(TokenType::LParen)
        {
            self.current += 2;
            return self.parse_table_argument_type();
        }
        if self.applies_snowflake_context_rules()
            && self.check(TokenType::QuotedIdentifier)
            && !self.check_next(TokenType::Dot)
            && !self.check_next(TokenType::LParen)
        {
            let token = self.advance()?;
            return Ok(DataType::UserDefined {
                name: Box::new(identifier_from_token(token, true)),
                arguments: Vec::new(),
            });
        }
        let mut raw_name = self.expect_identifier_or_keyword()?;
        while self.match_token(TokenType::Dot) {
            let part = self.expect_identifier_or_keyword()?;
            raw_name.push('.');
            raw_name.push_str(&part);
        }
        let mut name = raw_name.to_ascii_uppercase();

        if name == NATIONAL {
            let next_upper = if !self.is_at_end() {
                self.peek_text().to_ascii_uppercase()
            } else {
                String::new()
            };
            if next_upper == CHAR || next_upper == CHARACTER {
                self.skip();
                name = "NCHAR".to_string();
                if next_upper == CHARACTER && self.check_identifier("VARYING") {
                    self.skip();
                    let length = if self.match_token(TokenType::LParen) {
                        if self.check(TokenType::RParen) {
                            self.skip();
                            None
                        } else {
                            let n = self.expect_number()? as u32;
                            self.expect_token(TokenType::RParen)?;
                            Some(n)
                        }
                    } else {
                        None
                    };
                    return Ok(DataType::VarChar {
                        length,
                        parenthesized_length: false,
                    });
                }
            }
        }

        let base_type = match name.as_str() {
            "ARRAY" => self.parse_array_data_type(),
            "MAP" => self.parse_map_data_type(),
            "STRUCT" => self.parse_struct_data_type(),
            "ROW" => self.parse_row_data_type(),
            "RECORD" => self.parse_record_data_type(),
            _ => self.parse_scalar_data_type(name, raw_name),
        }?;

        self.finish_data_type(base_type)
    }

    #[inline(never)]
    pub(crate) fn finish_data_type(&mut self, base_type: DataType) -> Result<DataType> {
        let mut result_type = base_type;

        result_type = self.maybe_parse_collated_data_type(result_type)?;

        let result_type = self.maybe_parse_array_dimensions(result_type)?;

        Ok(result_type)
    }

    #[inline(never)]
    pub(crate) fn parse_scalar_data_type(
        &mut self,
        name: String,
        raw_name: String,
    ) -> Result<DataType> {
        match name.as_str() {
            name if DataType::from_unsigned_name(name).is_some() => {
                Ok(DataType::from_unsigned_name(name).ok_or_else(|| {
                    sqlbabel_syntax::tokens::errors::Error::internal(
                        "a value the parser checked is missing",
                    )
                })?)
            }
            name if self.is_int128_type_name(name) => Ok(DataType::Int128 { spelling: None }),
            "INT" | "INTEGER" => self.parse_int_data_type(name),
            "BIGINT" => self.parse_bigint_data_type(),
            "SMALLINT" => self.parse_smallint_data_type(),
            "TINYINT" => self.parse_tinyint_data_type(),
            "FLOAT" | "REAL" => self.parse_float_data_type(name),
            "BINARY_FLOAT" => Ok(DataType::Float {
                precision: None,
                scale: None,
                real_spelling: false,
            }),
            "BINARY_DOUBLE" => Ok(DataType::Double {
                precision: None,
                scale: None,
            }),
            "DOUBLE" => self.parse_double_data_type(),
            "DECIMAL" | "NUMERIC" => self.parse_decimal_data_type(),
            "NUMBER" if self.is_snowflake() && self.check(TokenType::LParen) => {
                let (precision, scale) = self.decimal_parameters()?;
                Ok(named_data_type(&name, precision, scale, None))
            }
            "BOOLEAN" | "BOOL" => Ok(DataType::Boolean),
            "CHAR" | "CHARACTER" | "NCHAR" => self.parse_char_data_type(name),
            "VARCHAR" | "NVARCHAR" => self.parse_varchar_data_type(name),
            "TEXT" | "NTEXT" => {
                if self.match_token(TokenType::LParen) {
                    let n = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Ok(DataType::TextWithLength { length: n })
                } else {
                    Ok(DataType::Text)
                }
            }
            "STRING" => {
                let empty = self.is_snowflake()
                    && self.check(TokenType::LParen)
                    && self.check_next(TokenType::RParen);
                if empty {
                    self.skip();
                    self.skip();
                }
                let length = if self.match_token(TokenType::LParen) {
                    let n = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Some(n)
                } else {
                    None
                };
                Ok(DataType::String { length })
            }
            "DATE" => Ok(DataType::Date),
            "TIME" => self.parse_time_data_type(),
            "TIMETZ" => {
                let precision = if self.match_token(TokenType::LParen) {
                    let p = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Some(p)
                } else {
                    None
                };
                Ok(DataType::Time {
                    spelling: None,
                    precision,
                    timezone: true,
                })
            }
            "TIMESTAMP" => self.parse_timestamp_data_type(),
            "TIMESTAMPTZ" | "TIMESTAMP_TZ" => {
                let precision = if self.match_token(TokenType::LParen) {
                    let p = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Some(p)
                } else {
                    None
                };
                Ok(DataType::Timestamp {
                    precision,
                    timezone: true,
                    spelling: None,
                })
            }
            "TIMESTAMPLTZ" | "TIMESTAMP_LTZ" | "TIMESTAMPNTZ" | "TIMESTAMP_NTZ" => {
                self.parse_named_precision_data_type(name)
            }
            "INTERVAL" => self.parse_interval_data_type(),
            _ => self.parse_other_scalar_data_type(name, raw_name),
        }
    }

    fn parse_other_scalar_data_type(&mut self, name: String, raw_name: String) -> Result<DataType> {
        match name.as_str() {
            "JSON" => Ok(DataType::Json),
            "JSONB" => Ok(DataType::JsonB),
            "UUID" => Ok(DataType::Uuid),
            "BLOB" => Ok(DataType::Blob),
            "BYTEA" => Ok(DataType::VarBinary { length: None }),
            "BIT" => {
                let length = if self.match_token(TokenType::LParen) {
                    let n = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Some(n)
                } else {
                    None
                };
                Ok(DataType::Bit { length })
            }
            "VARBIT" | "BIT VARYING" => {
                let length = if self.match_token(TokenType::LParen) {
                    let n = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Some(n)
                } else {
                    None
                };
                Ok(DataType::VarBit { length })
            }
            "BINARY" => self.parse_binary_data_type(),
            "VARBINARY" => self.parse_varbinary_data_type(),

            "VECTOR" => self.parse_vector_data_type(),
            "OBJECT" => self.parse_object_data_type(),

            "ENUM" => self.parse_enum_data_type(),
            "SET" => self.parse_set_data_type(),
            "UNION" if self.check(TokenType::LParen) => {
                self.skip();
                let struct_fields = self.parse_struct_type_fields(true)?;
                self.expect_token(TokenType::RParen)?;
                let fields: Vec<(String, DataType)> = struct_fields
                    .into_iter()
                    .map(|f| (f.name, f.data_type))
                    .collect();
                Ok(DataType::Union {
                    fields,
                    fields_quoted: Vec::new(),
                })
            }
            "GEOMETRY" => {
                let (subtype, srid) = self.parse_spatial_type_args()?;
                Ok(DataType::Geometry {
                    subtype,
                    srid,
                    crs: None,
                })
            }
            "GEOGRAPHY" => {
                let (subtype, srid) = self.parse_spatial_type_args()?;
                Ok(DataType::Geography { subtype, srid })
            }
            "POINT" | "LINESTRING" | "POLYGON" | "MULTIPOINT" | "MULTILINESTRING"
            | "MULTIPOLYGON" | "GEOMETRYCOLLECTION" => {
                let srid = if self.match_identifier("SRID") {
                    Some(self.expect_number()? as u32)
                } else {
                    None
                };
                Ok(DataType::Geometry {
                    subtype: Some(name),
                    srid,
                    crs: None,
                })
            }
            "ANY" => {
                if self.match_token(TokenType::Type) {
                    Ok(DataType::Custom {
                        name: "ANY TYPE".to_string(),
                    })
                } else {
                    Ok(DataType::Custom {
                        name: "ANY".to_string(),
                    })
                }
            }
            "LONG" => self.parse_long_data_type(),
            "SIGNED" | "UNSIGNED" => {
                if self.check_identifier("INTEGER")
                    || self.check_keyword_text("INTEGER")
                    || self.check_keyword_text("INT")
                {
                    self.skip();
                }
                Ok(DataType::Custom { name })
            }
            "NULLABLE" => {
                self.expect_token(TokenType::LParen)?;
                let inner = self.parse_data_type()?;
                self.expect_token(TokenType::RParen)?;
                Ok(DataType::Nullable {
                    inner: Box::new(inner),
                })
            }
            _ => self.parse_named_data_type(name, raw_name),
        }
    }

    fn parse_int_data_type(&mut self, name: String) -> Result<DataType> {
        if self.is_snowflake() && self.check(TokenType::LParen) {
            return Err(self.parse_error("Snowflake's INT and INTEGER take no precision"));
        }
        let length = if self.match_token(TokenType::LParen) {
            if self.check(TokenType::RParen) {
                self.skip();
                None
            } else {
                let n = self.expect_number()? as u32;
                self.expect_token(TokenType::RParen)?;
                Some(n)
            }
        } else {
            None
        };
        let integer_spelling = name == INTEGER;
        Ok(DataType::Int {
            length,
            integer_spelling,
            spelling: None,
        })
    }

    fn parse_bigint_data_type(&mut self) -> Result<DataType> {
        let length = if self.match_token(TokenType::LParen) {
            if self.check(TokenType::RParen) {
                self.skip();
                None
            } else {
                let n = self.expect_number()? as u32;
                self.expect_token(TokenType::RParen)?;
                Some(n)
            }
        } else {
            None
        };
        Ok(DataType::BigInt {
            length,
            spelling: None,
        })
    }

    fn parse_smallint_data_type(&mut self) -> Result<DataType> {
        let length = if self.match_token(TokenType::LParen) {
            if self.check(TokenType::RParen) {
                self.skip();
                None
            } else {
                let n = self.expect_number()? as u32;
                self.expect_token(TokenType::RParen)?;
                Some(n)
            }
        } else {
            None
        };
        Ok(DataType::SmallInt {
            length,
            spelling: None,
        })
    }

    fn parse_tinyint_data_type(&mut self) -> Result<DataType> {
        let length = if self.match_token(TokenType::LParen) {
            if self.check(TokenType::RParen) {
                self.skip();
                None
            } else {
                let n = self.expect_number()? as u32;
                self.expect_token(TokenType::RParen)?;
                Some(n)
            }
        } else {
            None
        };
        Ok(DataType::TinyInt {
            length,
            spelling: None,
        })
    }

    fn parse_float_data_type(&mut self, name: String) -> Result<DataType> {
        let real_spelling = name == REAL;
        let (precision, scale) = if self.match_token(TokenType::LParen) {
            let p = self.expect_number()? as u32;
            let s = if self.match_token(TokenType::Comma) {
                Some(self.expect_number()? as u32)
            } else {
                None
            };
            self.expect_token(TokenType::RParen)?;
            (Some(p), s)
        } else {
            (None, None)
        };
        Ok(DataType::Float {
            precision,
            scale,
            real_spelling,
        })
    }

    fn parse_double_data_type(&mut self) -> Result<DataType> {
        let _ = self.match_identifier("PRECISION");
        let (precision, scale) = if self.match_token(TokenType::LParen) {
            let p = self.expect_number()? as u32;
            let s = if self.match_token(TokenType::Comma) {
                Some(self.expect_number()? as u32)
            } else {
                None
            };
            self.expect_token(TokenType::RParen)?;
            (Some(p), s)
        } else {
            (None, None)
        };
        Ok(DataType::Double { precision, scale })
    }

    fn decimal_parameters(&mut self) -> Result<(Option<u32>, Option<u32>)> {
        if !self.match_token(TokenType::LParen) {
            return Ok((None, None));
        }
        let precision = self.decimal_modifier("precision")?;
        let scale = if self.match_token(TokenType::Comma) {
            Some(self.decimal_modifier("scale")?)
        } else {
            None
        };
        self.expect_token(TokenType::RParen)?;
        Ok((Some(precision), scale))
    }

    /// Checks only Snowflake modifiers because PostgreSQL allows negative scales. Snowflake rejects `NUMBER(39)` at type checking.
    fn decimal_modifier(&mut self, name: &str) -> Result<u32> {
        if !self.is_snowflake() {
            return Ok(self.expect_number()? as u32);
        }
        let invalid = || format!("Decimal {name} out of range");
        let number = self
            .expect_number()
            .map_err(|_| self.parse_error(invalid()))?;
        u32::try_from(number).map_err(|_| self.parse_error(invalid()))
    }

    pub(crate) fn parse_decimal_data_type(&mut self) -> Result<DataType> {
        let (precision, scale) = self.decimal_parameters()?;
        Ok(DataType::Decimal {
            precision,
            scale,
            spelling: None,
            empty_parens: false,
            empty_scale: false,
        })
    }

    fn parse_char_data_type(&mut self, name: String) -> Result<DataType> {
        let is_nchar = name == NCHAR;
        if self.match_identifier("LARGE") && self.match_identifier("OBJECT") {
            return Ok(DataType::Text);
        }
        if self.match_identifier("VARYING") {
            let length = if self.match_token(TokenType::LParen) {
                if self.check(TokenType::RParen) {
                    self.skip();
                    None
                } else {
                    let n = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Some(n)
                }
            } else {
                None
            };
            if is_nchar {
                return Ok(named_data_type("NCHAR VARYING", None, None, length));
            }
            Ok(DataType::VarChar {
                length,
                parenthesized_length: false,
            })
        } else {
            let mut empty_length = false;
            let length = if self.match_token(TokenType::LParen) {
                if self.check(TokenType::RParen) {
                    self.skip();
                    empty_length = self.applies_snowflake_context_rules();
                    None
                } else {
                    let n = self.expect_number()? as u32;
                    self.expect_token(TokenType::RParen)?;
                    Some(n)
                }
            } else {
                None
            };
            if length.is_none()
                && self.match_identifier("CHARACTER")
                && self.match_token(TokenType::Set)
            {
                let charset = self.expect_identifier_or_keyword()?;
                return Ok(DataType::CharacterSet { name: charset });
            }
            if is_nchar {
                return Ok(match length {
                    Some(length) => named_data_type(NCHAR, None, None, Some(length)),
                    None => DataType::Custom {
                        name: NCHAR.to_string(),
                    },
                });
            }
            Ok(DataType::Char {
                length,
                empty_length,
            })
        }
    }

    fn parse_varchar_data_type(&mut self, name: String) -> Result<DataType> {
        let is_nvarchar = name == NVARCHAR;
        if self.match_token(TokenType::LParen) {
            if self.check(TokenType::RParen) {
                self.skip();
                if is_nvarchar {
                    return Ok(DataType::Custom {
                        name: "NVARCHAR".to_string(),
                    });
                }
                Ok(DataType::VarChar {
                    length: None,
                    parenthesized_length: false,
                })
            } else if self.check_identifier("MAX") {
                self.skip();
                self.expect_token(TokenType::RParen)?;
                let type_name = if is_nvarchar {
                    "NVARCHAR(MAX)"
                } else {
                    "VARCHAR(MAX)"
                };
                Ok(DataType::Custom {
                    name: type_name.to_string(),
                })
            } else {
                let parenthesized_length = self.match_token(TokenType::LParen);
                let n = self.expect_number()? as u32;
                if parenthesized_length {
                    self.expect_token(TokenType::RParen)?;
                }
                self.expect_token(TokenType::RParen)?;
                if is_nvarchar {
                    return Ok(named_data_type(NVARCHAR, None, None, Some(n)));
                }
                Ok(DataType::VarChar {
                    length: Some(n),
                    parenthesized_length,
                })
            }
        } else {
            if is_nvarchar {
                return Ok(DataType::Custom {
                    name: "NVARCHAR".to_string(),
                });
            }
            Ok(DataType::VarChar {
                length: None,
                parenthesized_length: false,
            })
        }
    }

    fn parse_time_data_type(&mut self) -> Result<DataType> {
        let precision = if self.match_token(TokenType::LParen) {
            let p = self.expect_number()? as u32;
            self.expect_token(TokenType::RParen)?;
            Some(p)
        } else {
            None
        };
        let timezone = if self.match_token(TokenType::With) {
            self.match_keyword("TIME");
            self.match_keyword("ZONE");
            true
        } else if self.match_keyword("WITHOUT") {
            self.match_keyword("TIME");
            self.match_keyword("ZONE");
            false
        } else {
            false
        };
        Ok(DataType::Time {
            spelling: None,
            precision,
            timezone,
        })
    }

    fn parse_timestamp_data_type(&mut self) -> Result<DataType> {
        let precision = if self.match_token(TokenType::LParen) {
            let p = self.expect_number()? as u32;
            self.expect_token(TokenType::RParen)?;
            Some(p)
        } else {
            None
        };
        if self.match_token(TokenType::With) {
            if self.match_token(TokenType::Local) {
                self.match_time_zone_words()?;
                Ok(named_data_type(
                    "TIMESTAMP WITH LOCAL TIME ZONE",
                    precision,
                    None,
                    None,
                ))
            } else {
                self.match_time_zone_words()?;
                Ok(DataType::Timestamp {
                    precision,
                    timezone: true,
                    spelling: None,
                })
            }
        } else if self.match_keyword("WITHOUT") {
            self.match_time_zone_words()?;
            Ok(self.timestamp_without_time_zone(precision))
        } else {
            Ok(DataType::Timestamp {
                precision,
                timezone: false,
                spelling: None,
            })
        }
    }

    /// A type whose only parameter is a precision, kept under its written `name`, as `TIMESTAMP_LTZ(9)`.
    pub(crate) fn parse_named_precision_data_type(&mut self, name: String) -> Result<DataType> {
        let precision = if self.match_token(TokenType::LParen) {
            let p = self.expect_number()? as u32;
            self.expect_token(TokenType::RParen)?;
            Some(p)
        } else {
            None
        };
        Ok(named_data_type(&name, precision, None, None))
    }

    fn parse_interval_data_type(&mut self) -> Result<DataType> {
        let unit = if (self.check(TokenType::Identifier)
            || self.check(TokenType::Var)
            || self.check_keyword())
            && !self.check(TokenType::Generated)
            && !self.check(TokenType::As)
            && !self.check(TokenType::From)
            && !self.check(TokenType::Not)
            && !self.check(TokenType::Null)
            && !self.check(TokenType::Default)
            && !self.check(TokenType::PrimaryKey)
            && !self.check(TokenType::Unique)
            && !self.check(TokenType::Check)
            && !self.check(TokenType::Constraint)
            && !self.check(TokenType::References)
            && !self.check(TokenType::Collate)
            && !self.check(TokenType::Comment)
            && !self.check(TokenType::RParen)
            && !self.check(TokenType::Comma)
        {
            {
                let unit = self.advance_text()?.to_ascii_uppercase();
                Some(self.parse_interval_field_precision(unit)?)
            }
        } else {
            None
        };
        let to = if self.match_token(TokenType::To) {
            if self.check(TokenType::Identifier)
                || self.check(TokenType::Var)
                || self.check_keyword()
            {
                {
                    let unit = self.advance_text()?.to_ascii_uppercase();
                    Some(self.parse_interval_field_precision(unit)?)
                }
            } else {
                None
            }
        } else {
            None
        };
        self.refuse_snowflake_bare_interval(&unit, &to)?;
        Ok(DataType::Interval { unit, to })
    }

    pub(crate) fn binary_length(&mut self) -> Result<u32> {
        u32::try_from(self.expect_number()?)
            .map_err(|_| self.parse_error("Binary length out of range"))
    }

    fn parse_binary_data_type(&mut self) -> Result<DataType> {
        if self.match_identifier("LARGE") && self.match_identifier("OBJECT") {
            return Ok(DataType::Blob);
        }
        if self.match_identifier("VARYING") {
            let length = if self.match_token(TokenType::LParen) {
                let len = self.binary_length()?;
                self.expect_token(TokenType::RParen)?;
                Some(len)
            } else {
                None
            };
            Ok(DataType::VarBinary { length })
        } else {
            let length = if self.match_token(TokenType::LParen) {
                let len = self.binary_length()?;
                self.expect_token(TokenType::RParen)?;
                Some(len)
            } else {
                None
            };
            Ok(DataType::Binary { length })
        }
    }

    fn parse_varbinary_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::LParen) {
            if self.check_identifier("MAX") {
                self.skip();
                self.expect_token(TokenType::RParen)?;
                Ok(DataType::Custom {
                    name: "VARBINARY(MAX)".to_string(),
                })
            } else {
                let len = self.binary_length()?;
                self.expect_token(TokenType::RParen)?;
                Ok(DataType::VarBinary { length: Some(len) })
            }
        } else {
            Ok(DataType::VarBinary { length: None })
        }
    }

    fn parse_vector_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::LParen) {
            if self.check(TokenType::Number) {
                let dimension = self.expect_number()? as u32;
                let element_type = if self.match_token(TokenType::Comma) {
                    let type_alias = self.expect_identifier_or_keyword()?;
                    let mapped_type = match type_alias.to_ascii_uppercase().as_str() {
                        "I8" => DataType::TinyInt {
                            length: None,
                            spelling: None,
                        },
                        "I16" => DataType::SmallInt {
                            length: None,
                            spelling: None,
                        },
                        "I32" => DataType::Int {
                            length: None,
                            integer_spelling: false,
                            spelling: None,
                        },
                        "I64" => DataType::BigInt {
                            length: None,
                            spelling: None,
                        },
                        "F32" => DataType::Float {
                            precision: None,
                            scale: None,
                            real_spelling: false,
                        },
                        "F64" => DataType::Double {
                            precision: None,
                            scale: None,
                        },
                        _ => DataType::Custom {
                            name: type_alias.to_string(),
                        },
                    };
                    Some(Box::new(mapped_type))
                } else {
                    None
                };
                self.expect_token(TokenType::RParen)?;
                Ok(DataType::Vector {
                    element_type,
                    dimension: Some(dimension),
                })
            } else {
                self.expect_snowflake_vector_element()?;
                let element_type = self.parse_data_type()?;
                self.expect_token(TokenType::Comma)?;
                let dimension = self.expect_number()? as u32;
                self.expect_token(TokenType::RParen)?;
                Ok(DataType::Vector {
                    element_type: Some(Box::new(element_type)),
                    dimension: Some(dimension),
                })
            }
        } else {
            Ok(DataType::Custom {
                name: "VECTOR".to_string(),
            })
        }
    }

    /// Snowflake `OBJECT(<name> <type> [NOT NULL], ...)`, or `OBJECT` alone as a named type.
    pub(crate) fn parse_object_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::LParen) {
            let mut fields: Vec<(String, DataType, bool)> = Vec::new();
            if !self.check(TokenType::RParen) {
                loop {
                    let quoted = self.check(TokenType::QuotedIdentifier);
                    let name = self.expect_identifier_or_keyword()?;
                    let field_name = if quoted {
                        Identifier::quoted(name).to_type_field_name()
                    } else {
                        name
                    };
                    let field_type = self.parse_data_type()?;
                    let not_null = if self.match_keyword("NOT") {
                        if !self.match_keyword("NULL") {
                            return Err(self.parse_error("Expected NULL after NOT"));
                        }
                        true
                    } else {
                        false
                    };
                    fields.push((field_name, field_type, not_null));
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
            }
            self.expect_token(TokenType::RParen)?;
            let modifier = if self.match_keyword("RENAME") {
                if self.match_keyword("FIELDS") {
                    Some("RENAME FIELDS".to_string())
                } else {
                    Some("RENAME".to_string())
                }
            } else if self.match_keyword("ADD") {
                if self.match_keyword("FIELDS") {
                    Some("ADD FIELDS".to_string())
                } else {
                    Some("ADD".to_string())
                }
            } else {
                None
            };
            Ok(DataType::Object { fields, modifier })
        } else {
            Ok(DataType::Custom {
                name: "OBJECT".to_string(),
            })
        }
    }

    fn parse_enum_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::LParen) {
            let mut values: Vec<String> = Vec::new();
            let mut assignments: Vec<Option<String>> = Vec::new();
            if !self.check(TokenType::RParen) {
                loop {
                    let val = { self.expect_string()? };
                    values.push(val);
                    if self.match_token(TokenType::Eq) {
                        let negative = self.match_token(TokenType::Dash);
                        let num_token = self.advance()?;
                        let val = if negative {
                            format!("-{}", num_token.text)
                        } else {
                            num_token.text.to_string()
                        };
                        assignments.push(Some(val));
                    } else {
                        assignments.push(None);
                    }
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
            }
            self.expect_token(TokenType::RParen)?;
            Ok(DataType::Enum {
                values,
                assignments,
            })
        } else {
            Ok(DataType::Custom {
                name: "ENUM".to_string(),
            })
        }
    }

    fn parse_set_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::LParen) {
            let mut values: Vec<String> = Vec::new();
            if !self.check(TokenType::RParen) {
                loop {
                    let val = self.expect_string()?;
                    values.push(val);
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
            }
            self.expect_token(TokenType::RParen)?;
            Ok(DataType::Set { values })
        } else {
            Ok(DataType::Custom {
                name: "SET".to_string(),
            })
        }
    }

    fn parse_long_data_type(&mut self) -> Result<DataType> {
        if self.match_identifier("VARCHAR") {
            if self.match_token(TokenType::LParen) {
                let length = self.expect_number()? as u32;
                self.expect_token(TokenType::RParen)?;
                Ok(DataType::TextWithLength { length })
            } else {
                Ok(DataType::Text)
            }
        } else if self.match_identifier("VARBINARY") {
            if self.match_token(TokenType::LParen) {
                let length = self.expect_number()?;
                self.expect_token(TokenType::RParen)?;
                Ok(DataType::Custom {
                    name: format!("LONG VARBINARY({})", length),
                })
            } else {
                Ok(DataType::Blob)
            }
        } else {
            Ok(DataType::Custom {
                name: "LONG".to_string(),
            })
        }
    }

    fn parse_named_data_type(&mut self, name: String, raw_name: String) -> Result<DataType> {
        if matches!(
            self.config.dialect,
            Some(sqlbabel_syntax::tokens::models::DialectType::Snowflake)
        ) && self.previous().token_type != TokenType::QuotedIdentifier
            && name != TABLE_TYPE
            && crate::parser::constants::SNOWFLAKE_RESERVED_KEYWORDS.contains(&name.as_str())
        {
            return Err(self.parse_error(format!(
                "Reserved word {name} cannot be an unquoted type name"
            )));
        }
        let is_known = convert_name_is_known_custom(&name);
        let user_defined = self.is_snowflake() && !is_known && !raw_name.contains('.');
        let quoted = self.previous().token_type == TokenType::QuotedIdentifier;
        let custom_name = if is_known {
            name.clone()
        } else {
            raw_name.clone()
        };
        if self.match_token(TokenType::LParen) {
            {
                let mut args: Vec<String> = Vec::new();
                let mut arguments: Vec<Identifier> = Vec::new();
                let mut after_comma = true;
                loop {
                    if self.check(TokenType::RParen) {
                        if after_comma && !(args.is_empty() && name == TABLE_TYPE) {
                            return Err(self.parse_error("Expected a type parameter"));
                        }
                        break;
                    }
                    if self.is_snowflake() && self.check(TokenType::String) {
                        return Err(self.parse_error("Expected a type parameter, not a string"));
                    }
                    if self.is_snowflake_reserved_keyword() {
                        return Err(
                            self.parse_error("Expected a type parameter, not a reserved keyword")
                        );
                    }
                    let token = self.advance()?;
                    if !after_comma && !args.is_empty() {
                        if let Some(last) = args.last_mut() {
                            *last = format!("{} {}", last, token.text);
                        }
                        if let Some(last) = arguments.last_mut() {
                            last.name = format!("{} {}", last.name, token.text);
                            last.quoted = false;
                        }
                    } else {
                        args.push(token.text.to_string());
                        let token_quoted = token.token_type == TokenType::QuotedIdentifier;
                        arguments.push(identifier_from_token(token, token_quoted));
                    }
                    after_comma = self.match_token(TokenType::Comma);
                }
                self.expect_token(TokenType::RParen)?;
                if let Some(named) = self.snowflake_named_parameters(&name, &args) {
                    return Ok(named);
                }
                if user_defined {
                    return Ok(DataType::UserDefined {
                        name: Box::new(match quoted {
                            true => Identifier::quoted(raw_name),
                            false => Identifier::new(raw_name),
                        }),
                        arguments,
                    });
                }
                Ok(DataType::Custom {
                    name: format!("{}({})", custom_name, args.join(", ")),
                })
            }
        } else if user_defined && quoted {
            Ok(DataType::UserDefined {
                name: Box::new(Identifier::quoted(raw_name)),
                arguments: Vec::new(),
            })
        } else {
            Ok(DataType::Custom { name: custom_name })
        }
    }

    /// Snowflake's `DATETIME(p)`, `VARCHAR2(n)` or `NVARCHAR2(n)` with fields.
    fn snowflake_named_parameters(&self, name: &str, args: &[String]) -> Option<DataType> {
        if !self.is_snowflake() {
            return None;
        }
        let numbers: Vec<u32> = match args
            .iter()
            .map(|argument| argument.parse::<u32>())
            .collect::<std::result::Result<Vec<u32>, _>>()
        {
            Ok(numbers) => numbers,
            Err(_) => return None,
        };
        match (name, numbers.as_slice()) {
            ("DATETIME", [precision]) => Some(named_data_type(name, Some(*precision), None, None)),
            ("VARCHAR2" | "NVARCHAR2", [length]) => {
                Some(named_data_type(name, None, None, Some(*length)))
            }
            _ => None,
        }
    }

    #[inline(never)]
    pub(crate) fn parse_array_data_type(&mut self) -> Result<DataType> {
        let close = if self.match_token(TokenType::Lt) {
            TokenType::Gt
        } else if self.match_token(TokenType::LParen) {
            TokenType::RParen
        } else {
            return Ok(DataType::Custom {
                name: "ARRAY".to_string(),
            });
        };
        let mut closes = vec![close];
        let mut scopes: Vec<ParserDepthScope> = Vec::new();
        while !self.is_at_end()
            && !self.check(TokenType::QuotedIdentifier)
            && self.peek_text().eq_ignore_ascii_case("ARRAY")
            && (self.check_next(TokenType::Lt) || self.check_next(TokenType::LParen))
        {
            scopes.push(self.enter_parser_depth(1)?);
            self.skip();
            closes.push(if self.match_token(TokenType::Lt) {
                TokenType::Gt
            } else {
                self.expect_token(TokenType::LParen)?;
                TokenType::RParen
            });
        }
        let mut element = self.parse_data_type()?;
        element = self.parse_snowflake_not_null(element);
        while let Some(close) = closes.pop() {
            if close == TokenType::Gt {
                self.expect_gt()?;
            } else {
                self.expect_token(TokenType::RParen)?;
            }
            element = self.array_type(element, None, None)?;
            if !closes.is_empty() {
                element = self.finish_data_type(element)?;
                scopes.pop();
            }
        }
        Ok(element)
    }

    /// `inner` with a trailing Snowflake `NOT NULL` on a structured type's element or value.
    fn parse_snowflake_not_null(&mut self, inner: DataType) -> DataType {
        let not_null = self.applies_snowflake_context_rules()
            && self.check(TokenType::Not)
            && self.check_next(TokenType::Null);
        if !not_null {
            return inner;
        }
        self.skip();
        self.skip();
        DataType::NotNull {
            inner: Box::new(inner),
        }
    }

    #[inline(never)]
    pub(crate) fn parse_map_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::Lt) {
            let key_type = self.parse_data_type()?;
            self.expect_token(TokenType::Comma)?;
            let value_type = self.parse_data_type()?;
            self.expect_gt()?;
            Ok(DataType::Map {
                key_type: Box::new(key_type),
                value_type: Box::new(value_type),
            })
        } else if self.match_token(TokenType::LBracket) {
            let key_type = self.parse_data_type()?;
            self.expect_token(TokenType::FArrow)?;
            let value_type = self.parse_data_type()?;
            self.expect_token(TokenType::RBracket)?;
            Ok(DataType::Map {
                key_type: Box::new(key_type),
                value_type: Box::new(value_type),
            })
        } else if self.match_token(TokenType::LParen) {
            let key_type = self.parse_data_type()?;
            self.expect_token(TokenType::Comma)?;
            let parsed_value = self.parse_data_type()?;
            let value_type = self.parse_snowflake_not_null(parsed_value);
            self.expect_token(TokenType::RParen)?;
            Ok(DataType::Map {
                key_type: Box::new(key_type),
                value_type: Box::new(value_type),
            })
        } else {
            Ok(DataType::Custom {
                name: "MAP".to_string(),
            })
        }
    }

    #[inline(never)]
    pub(crate) fn parse_struct_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::Lt) {
            let fields = self.parse_struct_type_fields(false)?;
            self.expect_gt()?;
            Ok(DataType::Struct {
                fields,
                nested: false,
            })
        } else if self.match_token(TokenType::LParen) {
            let fields = self.parse_struct_type_fields(true)?;
            self.expect_token(TokenType::RParen)?;
            Ok(DataType::Struct {
                fields,
                nested: true,
            })
        } else {
            Ok(DataType::Custom {
                name: "STRUCT".to_string(),
            })
        }
    }

    #[inline(never)]
    pub(crate) fn parse_row_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::LParen) {
            let fields = self.parse_struct_type_fields(true)?;
            self.expect_token(TokenType::RParen)?;
            Ok(DataType::Struct {
                fields,
                nested: true,
            })
        } else {
            Ok(DataType::Custom {
                name: "ROW".to_string(),
            })
        }
    }

    #[inline(never)]
    pub(crate) fn parse_record_data_type(&mut self) -> Result<DataType> {
        if self.match_token(TokenType::LParen) {
            let fields = self.parse_struct_type_fields(true)?;
            self.expect_token(TokenType::RParen)?;
            Ok(DataType::Struct {
                fields,
                nested: true,
            })
        } else {
            Ok(DataType::Custom {
                name: "RECORD".to_string(),
            })
        }
    }

    /// Folds a COLLATE after a type into the type, except in Snowflake, where COLLATE is a column option that the column reader records.
    pub(crate) fn maybe_parse_collated_data_type(
        &mut self,
        data_type: DataType,
    ) -> Result<DataType> {
        if self.is_snowflake()
            || !(self.match_token(TokenType::Collate) || self.match_identifier("COLLATE"))
        {
            return Ok(data_type);
        }

        let collation_start = self.current;
        if self.check(TokenType::String) {
            self.skip();
        } else if self.is_snowflake() {
            return Err(self.parse_error("Expected a collation string after COLLATE"));
        } else {
            self.expect_identifier_or_keyword()?;
            while self.match_token(TokenType::Dot) {
                self.expect_identifier_or_keyword()?;
            }
        }
        let collation = if self.current > collation_start {
            let start_span = self.tokens[collation_start].span.start;
            let end_span = self.tokens[self.current - 1].span.end;
            let raw = self.source_text_range(start_span, end_span);
            if raw.is_empty() {
                self.tokens_to_sql(collation_start, self.current)
            } else {
                raw
            }
        } else {
            String::new()
        };
        let base = self.data_type_to_string(&data_type);

        Ok(DataType::Custom {
            name: format!("{} COLLATE {}", base, collation),
        })
    }

    /// Parses a `::TYPE` cast type; DuckDB reads `INT[3]` as a fixed-size array.
    pub(crate) fn parse_data_type_for_cast(&mut self) -> Result<DataType> {
        let data_type = self.with_parser_depth(|parser| parser.parse_data_type_for_cast_inner())?;
        self.within_type_depth(data_type.nesting_depth())?;
        Ok(self.normalize_dialect_data_type(data_type))
    }
}

/// A [`DataType::Named`] type with the parameters the SQL wrote.
pub(crate) fn named_data_type(
    name: &str,
    precision: Option<u32>,
    scale: Option<u32>,
    length: Option<u32>,
) -> DataType {
    DataType::Named {
        name: name.to_string(),
        precision,
        scale,
        length,
    }
}
