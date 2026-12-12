//! GAP_FILL over the input fixture: a row at each bucket start from every series' first time to its last, its values left NULL, carried forward or interpolated as BigQuery fills them.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::expressions::intervals::known;
use crate::bigquery::conversion::_helpers::functions::buckets::{
    MONTH_ORIGIN_REASON, bucket_at, bucket_index, bucket_width_allowed, default_origin,
    month_origin_unproven,
};
use crate::bigquery::conversion::_helpers::support::guards::quoted_text;
use crate::bigquery::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_function, quoted, understood,
};
use crate::bigquery::conversion::constants::TEMPORAL_RULE;
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

const GAP_FILL: &str = "GAP_FILL";
/// GAP_FILL's parameters in order; an argument fills one of the first three by position or any by name.
const PARAMETERS: [&str; 7] = [
    "time_series_table",
    "ts_column",
    "bucket_width",
    "partitioning_columns",
    "value_columns",
    "origin",
    "ignore_null_values",
];
const POSITIONAL: usize = 3;
const TABLE: usize = 0;
const TIME: usize = 1;
const WIDTH: usize = 2;
const PARTITIONS: usize = 3;
const VALUES: usize = 4;
const ORIGIN: usize = 5;
const IGNORE_NULLS: usize = 6;
const NULL_METHOD: &str = "null";
const LOCF: &str = "locf";
const LINEAR: &str = "linear";
const METHODS: [&str; 3] = [NULL_METHOD, LOCF, LINEAR];
const STRING_LITERAL: &str = "string";
const ARRAY_FUNCTION: &str = "ARRAY";
const STRUCT_FUNCTION: &str = "STRUCT";
/// The types a partitioning column may have: those whose equality DuckDB shares with BigQuery.
const PARTITION_TYPES: [BigqueryType; 8] = [
    BigqueryType::Int64,
    BigqueryType::String,
    BigqueryType::Bool,
    BigqueryType::Bytes,
    BigqueryType::Date,
    BigqueryType::Datetime,
    BigqueryType::Time,
    BigqueryType::Timestamp,
];
/// The types a value column filled with NULL or carried forward may have.
const VALUE_TYPES: [BigqueryType; 10] = [
    BigqueryType::Int64,
    BigqueryType::Float64,
    BigqueryType::Numeric,
    BigqueryType::String,
    BigqueryType::Bool,
    BigqueryType::Bytes,
    BigqueryType::Date,
    BigqueryType::Datetime,
    BigqueryType::Time,
    BigqueryType::Timestamp,
];
/// The message of the guard raising where rows of one series share a time with different values, among which BigQuery's choice is not known.
const SERIES_ERROR: &str = "statement unsupported: rows of one GAP_FILL series share a time with different values, and which one BigQuery keeps is not known";

/// The DuckDB relation and result columns of `GAP_FILL(TABLE fixture, ...)` in FROM; `None` when FROM reads no GAP_FILL.
pub(crate) fn gap_fill(
    from: &Value,
    fixture: (&str, &Columns),
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    let from = understood(from, "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Ok(None);
    };
    let Some(("function", call)) = node_kind(source) else {
        return Ok(None);
    };
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let named = field(call, "name")
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(GAP_FILL));
    if !named || !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Ok(None);
    }
    let _rule = log.rule(TEMPORAL_RULE);
    let scope = Scope::default();
    let site = Site {
        log,
        scope: &scope,
        outputs: false,
    };
    let filling = read(&slots(list(call, "args"))?, fixture, site)?;
    Ok(Some((filling.sql(fixture.0), filling.columns())))
}

/// A GAP_FILL being converted: its time column, bucket width and origin, partitioning columns, and value columns each with its method.
struct Filling {
    time: (String, BigqueryType),
    width: [i128; 3],
    origin: Emitted,
    partitions: Columns,
    values: Vec<(String, BigqueryType, &'static str)>,
}

/// A refusal of GAP_FILL `why`.
fn unsupported(why: &str) -> Refusal {
    outside_function(GAP_FILL, format!("no rule converts GAP_FILL {why}"))
}

/// Each parameter's argument, by position or by name, each at most once.
fn slots(arguments: &[Value]) -> Result<[Option<&Value>; 7], Refusal> {
    let mut slots: [Option<&Value>; 7] = Default::default();
    for (index, argument) in arguments.iter().enumerate() {
        let (slot, value) = match node_kind(argument) {
            Some(("named_argument", named)) => {
                let parameter = named
                    .get("name")
                    .and_then(|name| name.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                (
                    PARAMETERS
                        .iter()
                        .position(|known| known.eq_ignore_ascii_case(parameter)),
                    named.get("value").unwrap_or(&Value::Null),
                )
            }
            _ => ((index < POSITIONAL).then_some(index), argument),
        };
        let slot = slot
            .filter(|slot| slots[*slot].is_none())
            .ok_or_else(|| unsupported("with this argument"))?;
        slots[slot] = Some(value);
    }
    Ok(slots)
}

/// The GAP_FILL the arguments describe, refused where BigQuery rejects them or no rule proves them.
fn read(
    slots: &[Option<&Value>; 7],
    (fixture, columns): (&str, &Columns),
    site: Site<'_>,
) -> Result<Filling, Refusal> {
    let reads_fixture = match slots[TABLE].and_then(node_kind) {
        Some(("table_argument", table)) => understood(table, "table_argument", &["prefix", "this"])
            .and_then(|table| table_name(field(table, "this")))?
            .is_some_and(|name| name.eq_ignore_ascii_case(fixture)),
        _ => false,
    };
    if !reads_fixture {
        return Err(unsupported("over anything but TABLE of the input fixture"));
    }
    let time = column(columns, slots[TIME].and_then(text))?;
    if !matches!(
        time.1,
        BigqueryType::Date | BigqueryType::Datetime | BigqueryType::Timestamp
    ) {
        return Err(unsupported("over a time column that is no date or time"));
    }
    let width = match slots[WIDTH] {
        Some(width) => known(&expression(width, site)?),
        None => None,
    }
    .filter(|parts| bucket_width_allowed(time.1, *parts))
    .ok_or_else(|| unsupported("without a known bucket width BigQuery allows"))?;
    let origin = match slots[ORIGIN] {
        Some(origin) => expression(origin, site)?,
        None => default_origin(time.1),
    };
    if origin.data_type != time.1 || !matches!(origin.constant, Some(Constant::Temporal(_))) {
        return Err(unsupported(
            "without a known origin of the time column's type",
        ));
    }
    if month_origin_unproven(time.1, Some(width), &origin) {
        return Err(unsupported(MONTH_ORIGIN_REASON));
    }
    let ignores_nulls = match slots[IGNORE_NULLS] {
        Some(flag) => expression(flag, site)?.constant == Some(Constant::Bool(true)),
        None => true,
    };
    if !ignores_nulls {
        return Err(unsupported("unless it ignores NULL values"));
    }
    let partitions = match slots[PARTITIONS] {
        Some(names) => named_columns(columns, names)?,
        None => Vec::new(),
    };
    if partitions
        .iter()
        .any(|(_, data_type)| !PARTITION_TYPES.contains(data_type))
    {
        return Err(unsupported("partitioned by a column of this type"));
    }
    let values = match slots[VALUES] {
        Some(pairs) => filled_columns(columns, pairs)?,
        None => columns
            .iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case(&time.0))
            .filter(|(name, _)| !contains(&partitions, name))
            .map(|(name, data_type)| (name.clone(), *data_type, NULL_METHOD))
            .collect(),
    };
    let mut used: Vec<String> = vec![time.0.to_ascii_lowercase()];
    used.extend(partitions.iter().map(|(name, _)| name.to_ascii_lowercase()));
    used.extend(values.iter().map(|(name, ..)| name.to_ascii_lowercase()));
    used.sort();
    if used.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(unsupported("using a column more than once"));
    }
    if values.iter().any(|value| !fillable(value)) {
        return Err(unsupported("filling a column of this type this way"));
    }
    Ok(Filling {
        time,
        width,
        origin,
        partitions,
        values,
    })
}

/// Whether a value column of its type may be filled by its method.
fn fillable((_, data_type, method): &(String, BigqueryType, &'static str)) -> bool {
    match *method {
        LINEAR => matches!(data_type, BigqueryType::Int64 | BigqueryType::Float64),
        _ => VALUE_TYPES.contains(data_type),
    }
}

/// The name of an unaliased table node, `None` for any other node.
fn table_name(node: &Value) -> Result<Option<String>, Refusal> {
    let Some(("table", table)) = node_kind(node) else {
        return Ok(None);
    };
    let table = understood(table, "table", &["name"])?;
    Ok(Some(identifier(field(table, "name"))?))
}

/// The text of a string literal node.
fn text(node: &Value) -> Option<String> {
    let Some(("literal", literal)) = node_kind(node) else {
        return None;
    };
    match literal.get("literal_type").and_then(Value::as_str) {
        Some(STRING_LITERAL) => literal
            .get("value")
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    }
}

/// The fixture column a name names, compared without case, by its own name and type.
fn column(columns: &Columns, name: Option<String>) -> Result<(String, BigqueryType), Refusal> {
    let name = name.ok_or_else(|| unsupported("naming a column other than by a string literal"))?;
    columns
        .iter()
        .find(|(column, _)| column.eq_ignore_ascii_case(&name))
        .cloned()
        .ok_or_else(|| unsupported(&format!("naming `{name}`, which the fixture lacks")))
}

/// Whether `columns` holds `name`, compared without case.
fn contains(columns: &Columns, name: &str) -> bool {
    columns
        .iter()
        .any(|(column, _)| column.eq_ignore_ascii_case(name))
}

/// The items of an `ARRAY` or `[...]` node.
fn array_items(node: &Value) -> Result<&[Value], Refusal> {
    let Some(("function", array)) = node_kind(node) else {
        return Err(unsupported("with a column list that is no array literal"));
    };
    let array = understood(
        array,
        "function",
        &["name", "args", "set_quantifier", "use_bracket_syntax"],
    )?;
    match field(array, "name").as_str() {
        Some(name) if name.eq_ignore_ascii_case(ARRAY_FUNCTION) => Ok(list(array, "args")),
        _ => Err(unsupported("with a column list that is no array literal")),
    }
}

/// The columns an array of string literals names.
fn named_columns(columns: &Columns, names: &Value) -> Result<Columns, Refusal> {
    array_items(names)?
        .iter()
        .map(|name| column(columns, text(name)))
        .collect()
}

/// The columns and methods an array of `(column, method)` pairs names.
fn filled_columns(
    columns: &Columns,
    pairs: &Value,
) -> Result<Vec<(String, BigqueryType, &'static str)>, Refusal> {
    let mut filled: Vec<(String, BigqueryType, &'static str)> = Vec::new();
    for pair in array_items(pairs)? {
        let [name, method] = pair_items(pair)?[..] else {
            return Err(unsupported("with a value column that is no pair"));
        };
        let (name, data_type) = column(columns, text(name))?;
        let method = text(method)
            .and_then(|method| METHODS.into_iter().find(|known| *known == method))
            .ok_or_else(|| unsupported("with a fill method other than null, locf or linear"))?;
        filled.push((name, data_type, method));
    }
    Ok(filled)
}

/// The two items of a `(a, b)` tuple or `STRUCT(a, b)`, each unaliased.
fn pair_items(pair: &Value) -> Result<Vec<&Value>, Refusal> {
    let items = match node_kind(pair) {
        Some(("tuple", tuple)) => {
            list(understood(tuple, "tuple", &["expressions"])?, "expressions")
        }
        Some(("function", call)) => {
            let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
            match field(call, "name").as_str() {
                Some(name) if name.eq_ignore_ascii_case(STRUCT_FUNCTION) => list(call, "args"),
                _ => return Err(unsupported("with a value column that is no pair")),
            }
        }
        _ => return Err(unsupported("with a value column that is no pair")),
    };
    items.iter().map(unaliased).collect()
}

/// An item with any `AS name` removed.
fn unaliased(item: &Value) -> Result<&Value, Refusal> {
    match node_kind(item) {
        Some(("alias", alias)) => Ok(field(
            understood(alias, "alias", &["this", "alias"])?,
            "this",
        )),
        _ => Ok(item),
    }
}

impl Filling {
    /// The result columns: the time column, the partitioning columns, then the value columns.
    fn columns(&self) -> Columns {
        let mut columns = vec![self.time.clone()];
        columns.extend(self.partitions.iter().cloned());
        columns.extend(
            self.values
                .iter()
                .map(|(name, data_type, _)| (name.clone(), *data_type)),
        );
        columns
    }

    /// The relation as DuckDB SQL, aliased: the fixture's rows with a time, a bucket start for each series from its first time to its last, and each value filled at those starts.
    fn sql(&self, fixture: &str) -> String {
        let kind = self.time.1;
        let partitions: Vec<String> = (1..=self.partitions.len())
            .map(|index| format!("\"gap_p{index}\""))
            .collect();
        let keys: String = partitions.iter().map(|key| format!("{key}, ")).collect();
        let group = match partitions.is_empty() {
            true => String::new(),
            false => format!(" GROUP BY {}", partitions.join(", ")),
        };
        let within = match partitions.is_empty() {
            true => String::new(),
            false => format!("PARTITION BY {} ", partitions.join(", ")),
        };
        let time = quoted(&self.time.0);
        let sources: String =
            self.partitions
                .iter()
                .zip(&partitions)
                .map(|((name, _), key)| format!(", {} AS {key}", quoted(name)))
                .chain(
                    self.values.iter().enumerate().map(|(index, (name, ..))| {
                        format!(", {} AS \"gap_v{index}\"", quoted(name))
                    }),
                )
                .collect();
        let values: String = (0..self.values.len())
            .map(|index| format!("\"gap_v{index}\", "))
            .collect();
        let nulls = "NULL, ".repeat(self.values.len());
        let [low, high] = ["\"gap_low\"", "\"gap_high\""]
            .map(|edge| bucket_index(kind, edge, self.width, &self.origin));
        let start = bucket_at(kind, "\"gap_k\"", self.width, &self.origin.sql);
        let windows: String = self
            .values
            .iter()
            .enumerate()
            .map(|(index, (_, _, method))| window(index, method))
            .collect();
        let outputs: String = self
            .partitions
            .iter()
            .zip(&partitions)
            .map(|((name, _), key)| format!(", {key} AS {}", quoted(name)))
            .chain(self.values.iter().enumerate().map(|(index, value)| {
                format!(", {} AS {}", filled(index, value), quoted(&value.0))
            }))
            .collect();
        let methods: Vec<&str> = self.values.iter().map(|(.., method)| *method).collect();
        let definitions: Vec<String> = [
            (
                &[NULL_METHOD][..],
                format!("\"gap_at\" AS (PARTITION BY {keys}\"gap_time\")"),
            ),
            (
                &[LOCF, LINEAR][..],
                format!("\"gap_back\" AS ({within}ORDER BY \"gap_time\" NULLS FIRST, \"gap_grid\" NULLS FIRST ROWS UNBOUNDED PRECEDING)"),
            ),
            (
                &[LINEAR][..],
                format!("\"gap_ahead\" AS ({within}ORDER BY \"gap_time\" NULLS FIRST, \"gap_grid\" DESC NULLS LAST ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING)"),
            ),
        ]
        .into_iter()
        .filter(|(users, _)| uses_any(&methods, users))
        .map(|(_, definition)| definition)
        .collect();
        let named = match definitions.is_empty() {
            true => String::new(),
            false => format!(" WINDOW {}", definitions.join(", ")),
        };
        let clashes: Vec<String> = self
            .values
            .iter()
            .enumerate()
            .map(|(index, (_, data_type, _))| match data_type {
                BigqueryType::Float64 => {
                    format!("count(DISTINCT CAST(\"gap_v{index}\" AS VARCHAR)) > 1")
                }
                _ => format!("count(DISTINCT \"gap_v{index}\") > 1"),
            })
            .collect();
        let clash = match clashes.is_empty() {
            true => String::new(),
            false => format!(
                " AND CASE WHEN EXISTS (SELECT 1 FROM \"gap_source\" GROUP BY {keys}\"gap_time\" HAVING {}) THEN error({}) ELSE TRUE END",
                clashes.join(" OR "),
                quoted_text(SERIES_ERROR)
            ),
        };
        format!(
            "(WITH \"gap_source\" AS (SELECT {time} AS \"gap_time\"{sources} FROM {fixture} WHERE {time} IS NOT NULL), \
             \"gap_edges\" AS (SELECT {keys}min(\"gap_time\") AS \"gap_low\", max(\"gap_time\") AS \"gap_high\" FROM \"gap_source\"{group}), \
             \"gap_points\" AS (SELECT {keys}\"gap_time\" FROM (SELECT {keys}\"gap_low\", {start} AS \"gap_time\" FROM (SELECT {keys}\"gap_low\", unnest(range({low}, {high} + 1)) AS \"gap_k\" FROM \"gap_edges\")) WHERE \"gap_time\" >= \"gap_low\"), \
             \"gap_rows\" AS (SELECT {keys}\"gap_time\", {values}0 AS \"gap_grid\" FROM \"gap_source\" UNION ALL SELECT {keys}\"gap_time\", {nulls}1 FROM \"gap_points\") \
             SELECT \"gap_time\" AS {time}{outputs} FROM (SELECT *{windows} FROM \"gap_rows\" \
             {named}) \
             WHERE \"gap_grid\" = 1{clash}) AS \"gap_fill\"",
            fixture = quoted(fixture),
        )
    }
}

/// Whether any of `methods` is one of `users`.
fn uses_any(methods: &[&str], users: &[&str]) -> bool {
    methods.iter().any(|method| users.contains(method))
}

/// The window columns value column `index` is filled from: its value at the same time, the last before, or the last before and first after with their times.
fn window(index: usize, method: &str) -> String {
    let value = format!("\"gap_v{index}\"");
    match method {
        NULL_METHOD => format!(", max({value}) OVER \"gap_at\" AS \"gap_f{index}\""),
        LOCF => format!(", last_value({value} IGNORE NULLS) OVER \"gap_back\" AS \"gap_f{index}\""),
        _ => {
            let at = format!("CASE WHEN {value} IS NOT NULL THEN \"gap_time\" END");
            format!(
                ", last_value({value} IGNORE NULLS) OVER \"gap_back\" AS \"gap_a{index}\", \
                 last_value({at} IGNORE NULLS) OVER \"gap_back\" AS \"gap_s{index}\", \
                 first_value({value} IGNORE NULLS) OVER \"gap_ahead\" AS \"gap_b{index}\", \
                 first_value({at} IGNORE NULLS) OVER \"gap_ahead\" AS \"gap_u{index}\""
            )
        }
    }
}

/// Value column `index` filled at a bucket start: interpolated between the values before and after as BigQuery interpolates, an INT64 rounded half away from zero, a finite FLOAT64 as C++'s `std::lerp` and any other as `t * b + (1 - t) * a`.
fn filled(index: usize, (_, data_type, method): &(String, BigqueryType, &'static str)) -> String {
    if *method != LINEAR {
        return format!("\"gap_f{index}\"");
    }
    let [a, b, since, until] = ["a", "b", "s", "u"].map(|part| format!("\"gap_{part}{index}\""));
    let span = format!("(epoch_us({until}) - epoch_us({since}))");
    let elapsed = format!("(epoch_us(\"gap_time\") - epoch_us({since}))");
    let between = match data_type {
        BigqueryType::Int64 => {
            let scaled = format!("((CAST({b} AS HUGEINT) - {a}) * {elapsed})");
            format!(
                "{a} + CAST(sign({scaled}) * ((2 * abs({scaled}) + {span}) // (2 * {span})) AS BIGINT)"
            )
        }
        _ => {
            let ratio = format!("(CAST({elapsed} AS DOUBLE) / CAST({span} AS DOUBLE))");
            let step = format!("{a} + {ratio} * ({b} - {a})");
            format!(
                "CASE WHEN NOT (isfinite({a}) AND isfinite({b})) OR ({a} <= 0 AND {b} >= 0) OR ({a} >= 0 AND {b} <= 0) THEN {ratio} * {b} + (1 - {ratio}) * {a} WHEN {a} = {b} THEN {b} WHEN {b} > {a} THEN least({step}, {b}) ELSE greatest({step}, {b}) END"
            )
        }
    };
    format!(
        "(CASE WHEN {since} = \"gap_time\" THEN {a} WHEN {since} IS NULL OR {until} IS NULL THEN NULL ELSE {between} END)"
    )
}
