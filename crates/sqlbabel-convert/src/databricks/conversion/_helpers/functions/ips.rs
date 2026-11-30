//! The IP address functions: addresses and CIDR blocks in their strict common shapes, rejecting text no reading takes as an address, and raising loudly for shapes whose Databricks reading no recording shows.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    IP_ADDRESS_CHARACTERS, IP_BLANK, IP_GROUP, IP_INVALID_ERROR, IP_PADDING, IP_PREFIX,
    IP_SHAPE_ERROR, IPV4_ADDRESS,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The lambda parameter holding an IP function's argument. The argument is bound once outside every lambda, so its own SQL never sits in a lambda body, where a parameter of the same name would capture its column reads.
const IP_BOUND: &str = "ip_s";

/// The rewrite of the IP function `name`, `None` when none handles it.
pub(crate) fn ip_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "IP_HOST" => |values| single(values, Function::Host, false),
        "TRY_IP_HOST" => |values| single(values, Function::Host, true),
        "IP_VERSION" => |values| single(values, Function::Version, false),
        "IP_CIDR" => |values| single(values, Function::Cidr, false),
        "TRY_IP_CIDR" => |values| single(values, Function::Cidr, true),
        "IP_NETWORK" | "IP_NETWORK_FIRST" => |values| single(values, Function::First, false),
        "IP_NETWORK_LAST" => |values| single(values, Function::Last, false),
        "IP_PREFIX_LENGTH" => |values| single(values, Function::Prefix, false),
        "IP_AS_BINARY" => |values| single(values, Function::AsBinary, false),
        "TRY_IP_AS_BINARY" => |values| single(values, Function::AsBinary, true),
        "IP_AS_STRING" => |values| single(values, Function::AsString, false),
        "TRY_IP_AS_STRING" => |values| single(values, Function::AsString, true),
        "IP_CIDR_CONTAINS" => cidr_contains,
        _ => return None,
    };
    Some(rewrite)
}

/// What a one-argument IP function returns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Function {
    /// The address in its canonical text, or its bytes for bytes.
    Host,
    /// 4 or 6.
    Version,
    /// The block's network address and prefix length.
    Cidr,
    /// The block's first address.
    First,
    /// The block's last address.
    Last,
    /// The block's prefix length.
    Prefix,
    /// The address's bytes.
    AsBinary,
    /// The address's canonical text from its bytes.
    AsString,
}

/// What an argument may be: a plain address, a CIDR block, or either.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Accepts {
    Address,
    Block,
    Either,
}

impl Function {
    /// The argument it reads.
    fn accepts(self) -> Accepts {
        match self {
            Self::Host => Accepts::Address,
            Self::Version | Self::AsBinary | Self::AsString => Accepts::Either,
            Self::Cidr | Self::First | Self::Last | Self::Prefix => Accepts::Block,
        }
    }
}

/// `CAST(k AS UHUGEINT)`, the type every address value is computed in.
fn wide(k: impl std::fmt::Display) -> String {
    format!("CAST({k} AS UHUGEINT)")
}

/// The raise of a value no reading takes as an address: an argument rejection, or NULL for a TRY_ function.
fn invalid(result: DatabricksType, try_read: bool) -> String {
    match try_read {
        true => format!("CAST(NULL AS {})", result.duckdb_name()),
        false => format!(
            "CAST(error('{ARGUMENT_REJECTED}: {IP_INVALID_ERROR}') AS {})",
            result.duckdb_name()
        ),
    }
}

/// The raise of a shape whose Databricks reading no recording shows.
fn unread(result: DatabricksType) -> String {
    format!(
        "CAST(error('{IP_SHAPE_ERROR}') AS {})",
        result.duckdb_name()
    )
}

/// The colon-separated groups of IPv6 text `x`, none for empty text.
fn groups(x: &str) -> String {
    format!("(CASE WHEN {x} = '' THEN CAST([] AS VARCHAR[]) ELSE string_split({x}, ':') END)")
}

/// A STRUCT of text `a` read as an address: `k` 0 for an address, 1 for text no reading takes as one, 2 for a shape no rule reads; `v` 4 or 6; `n` its value.
fn parsed(a: &str) -> String {
    let null = wide("NULL");
    let state = |k: u8, v: &str, n: &str| format!("{{'k': {k}, 'v': {v}, 'n': {n}}}");
    let (rejected, unknown) = (state(1, "0", &null), state(2, "0", &null));
    let octets = format!("string_split({a}, '.')");
    let v4 = format!(
        "list_reduce(list_transform({octets}, lambda o: CAST(o AS UHUGEINT)), lambda m, o: m * {} + o)",
        wide(256)
    );
    let (head, tail) = (
        groups(&format!("split_part({a}, '::', 1)")),
        groups(&format!("split_part({a}, '::', 2)")),
    );
    let hex = |g: &str| {
        format!(
            "coalesce(list_bool_and(list_transform({g}, lambda e: regexp_full_match(e, '{IP_GROUP}'))), TRUE)"
        )
    };
    let pairs = format!("(length({a}) - length(replace({a}, '::', ''))) // 2");
    let well_formed = format!(
        "(NOT contains({a}, ':::') AND {pairs} <= 1 AND {} AND {} AND CASE WHEN contains({a}, '::') \
         THEN len({head}) + len({tail}) <= 7 ELSE len({}) = 8 END)",
        hex(&head),
        hex(&tail),
        groups(a)
    );
    let every = format!(
        "(CASE WHEN contains({a}, '::') THEN {head} || list_transform(range(8 - len({head}) - len({tail})), lambda z: '0') || {tail} \
         ELSE {} END)",
        groups(a)
    );
    let v6 = format!(
        "list_reduce(list_transform({every}, lambda e: CAST(('0x' || e) AS UHUGEINT)), lambda m, e: m * {} + e)",
        wide(65536)
    );
    format!(
        "(CASE WHEN contains({a}, '%') OR (contains({a}, '.') AND contains({a}, ':')) \
         OR (regexp_matches({a}, '{IP_PADDING}') AND NOT regexp_full_match({a}, '{IP_BLANK}')) THEN {unknown} \
         WHEN {a} = '' OR NOT regexp_full_match({a}, '{IP_ADDRESS_CHARACTERS}') THEN {rejected} \
         WHEN regexp_full_match({a}, '{IPV4_ADDRESS}') THEN CASE WHEN list_max(list_transform({octets}, lambda o: CAST(o AS INTEGER))) <= 255 \
         THEN {} ELSE {rejected} END \
         WHEN regexp_full_match({a}, '[0-9A-Fa-f:]+') AND contains({a}, ':') THEN CASE WHEN {well_formed} THEN {} ELSE {rejected} END \
         WHEN regexp_full_match({a}, '[0-9.]+') THEN {unknown} \
         ELSE {rejected} END)",
        state(0, "4", &v4),
        state(0, "6", &v6),
    )
}

/// A STRUCT of `s`, text or bytes, read as `accepts` takes it: the address fields of [`parsed`], `p` the prefix length of a block.
fn read(s: &Emitted, accepts: Accepts) -> String {
    let x = &s.sql;
    if s.data_type == DatabricksType::Binary {
        let n = format!("CAST(('0x' || hex({x})) AS UHUGEINT)");
        let k = match accepts {
            Accepts::Block => 2,
            Accepts::Address | Accepts::Either => 0,
        };
        return format!(
            "(CASE WHEN octet_length({x}) = 4 THEN {{'k': {k}, 'v': 4, 'n': {n}, 'p': NULL::INTEGER}} \
             WHEN octet_length({x}) = 16 THEN {{'k': {k}, 'v': 6, 'n': {n}, 'p': NULL::INTEGER}} \
             ELSE {{'k': 1, 'v': 0, 'n': {}, 'p': NULL::INTEGER}} END)",
            wide("NULL")
        );
    }
    let address = parsed(&format!("split_part({x}, '/', 1)"));
    let prefix = format!("split_part({x}, '/', 2)");
    let (block, plain) = match accepts {
        Accepts::Address => (1, 0),
        Accepts::Block => (0, 2),
        Accepts::Either => (0, 0),
    };
    format!(
        "list_transform([{address}], lambda ip_a: CASE \
         WHEN ip_a['k'] <> 0 THEN {{'k': ip_a['k'], 'v': 0, 'n': ip_a['n'], 'p': NULL::INTEGER}} \
         WHEN NOT contains({x}, '/') THEN {{'k': {plain}, 'v': ip_a['v'], 'n': ip_a['n'], 'p': NULL::INTEGER}} \
         WHEN {block} = 1 THEN {{'k': 1, 'v': 0, 'n': ip_a['n'], 'p': NULL::INTEGER}} \
         WHEN length({x}) - length(replace({x}, '/', '')) > 1 THEN {{'k': 2, 'v': 0, 'n': ip_a['n'], 'p': NULL::INTEGER}} \
         WHEN regexp_full_match({prefix}, '{IP_PREFIX}') AND CAST({prefix} AS INTEGER) <= CASE WHEN ip_a['v'] = 4 THEN 32 ELSE 128 END \
         THEN {{'k': 0, 'v': ip_a['v'], 'n': ip_a['n'], 'p': CAST({prefix} AS INTEGER)}} \
         ELSE {{'k': 2, 'v': 0, 'n': ip_a['n'], 'p': NULL::INTEGER}} END)[1]"
    )
}

/// The host bits of a block of version `v` and prefix `p`, all ones.
fn host_mask(v: &str, p: &str) -> String {
    let bits = format!("(CASE WHEN {v} = 4 THEN 32 ELSE 128 END - {p})");
    format!(
        "(CASE WHEN {bits} = 128 THEN {} ELSE ({} << CAST({bits} AS UHUGEINT)) - {} END)",
        wide("'340282366920938463463374607431768211455'"),
        wide(1),
        wide(1)
    )
}

/// The canonical text of address `n` of version `v`: dotted decimal, or RFC 5952 IPv6; raising for an IPv4-mapped or IPv4-compatible address, whose text no recording shows.
fn text(v: &str, n: &str) -> String {
    let byte = |shift: u8| format!("({n} >> {}) & {}", wide(shift), wide(255));
    let v4 = format!(
        "concat_ws('.', {}, {}, {}, {})",
        byte(24),
        byte(16),
        byte(8),
        byte(0)
    );
    let words = format!(
        "list_transform(range(8), lambda i: CAST(({n} >> CAST(16 * (7 - i) AS UHUGEINT)) & {} AS INTEGER))",
        wide(65535)
    );
    let hexes = format!("list_transform({words}, lambda g: lower(hex(g)))");
    let flags = format!(
        "array_to_string(list_transform({words}, lambda g: CASE WHEN g = 0 THEN '0' ELSE 'x' END), '')"
    );
    let run =
        format!("list_max(list_transform(string_split_regex({flags}, 'x+'), lambda r: length(r)))");
    let start = format!("instr({flags}, repeat('0', {run}))");
    let v6 = format!(
        "(CASE WHEN {run} >= 2 THEN array_to_string({hexes}[1:{start} - 1], ':') || '::' || array_to_string({hexes}[{start} + {run}:], ':') \
         ELSE array_to_string({hexes}, ':') END)"
    );
    let embedded = format!(
        "({n} >> {w32} = {} OR ({n} >> {w32} = {} AND {n} > {}))",
        wide(65535),
        wide(0),
        wide(1),
        w32 = wide(32)
    );
    format!(
        "(CASE WHEN {v} = 4 THEN {v4} WHEN {embedded} THEN {} ELSE {v6} END)",
        unread(DatabricksType::String)
    )
}

/// The bytes of address `n` of version `v`.
fn bytes(v: &str, n: &str) -> String {
    format!("unhex(lpad(hex({n}), CASE WHEN {v} = 4 THEN 8 ELSE 32 END, '0'))")
}

/// A one-argument IP function of text or bytes; NULL for NULL.
fn single(values: &[Emitted], function: Function, try_read: bool) -> Option<Emitted> {
    let [value] = values else { return None };
    let binary = value.data_type == DatabricksType::Binary;
    if !matches!(
        value.data_type,
        DatabricksType::String | DatabricksType::Binary
    ) {
        return None;
    }
    let result = match function {
        Function::Version | Function::Prefix => DatabricksType::Int,
        Function::AsBinary => DatabricksType::Binary,
        Function::AsString => DatabricksType::String,
        _ if binary => DatabricksType::Binary,
        _ => DatabricksType::String,
    };
    let bound = typed(IP_BOUND.to_owned(), value.data_type);
    let network = format!("(ip['n'] & ~{})", host_mask("ip['v']", "ip['p']"));
    let answer = match (function, binary) {
        (Function::Host, true) => IP_BOUND.to_owned(),
        (Function::Host, false) => text("ip['v']", "ip['n']"),
        (Function::Version, _) => "ip['v']".to_owned(),
        (Function::AsString, true) => text("ip['v']", "ip['n']"),
        (Function::AsBinary, false) => format!(
            "(CASE WHEN contains({IP_BOUND}, '/') THEN {} ELSE {} END)",
            unread(result),
            bytes("ip['v']", "ip['n']")
        ),
        (Function::Cidr, false) => format!("{} || '/' || ip['p']", text("ip['v']", &network)),
        (Function::First, false) => text("ip['v']", &network),
        (Function::Last, false) => text(
            "ip['v']",
            &format!("(ip['n'] | {})", host_mask("ip['v']", "ip['p']")),
        ),
        (Function::Prefix, false) => "ip['p']".to_owned(),
        _ => unread(result),
    };
    Some(typed(
        format!(
            "list_transform([{x}], lambda {IP_BOUND}: CASE WHEN {IP_BOUND} IS NULL THEN NULL \
             ELSE list_transform([{}], lambda ip: CASE \
             WHEN ip['k'] = 1 THEN {} WHEN ip['k'] = 2 THEN {} ELSE {answer} END)[1] END)[1]",
            read(&bound, function.accepts()),
            invalid(result, try_read),
            unread(result),
            x = value.sql
        ),
        result,
    ))
}

/// `IP_CIDR_CONTAINS(block, address)` of text or bytes: NULL for a NULL argument, FALSE across versions, else whether the block holds the address; bytes of an address's length raise loudly, as no recording shows how it reads them.
fn cidr_contains(values: &[Emitted]) -> Option<Emitted> {
    let [block, address] = values else {
        return None;
    };
    let readable = |value: &Emitted| {
        matches!(
            value.data_type,
            DatabricksType::String | DatabricksType::Binary
        )
    };
    if !readable(block) || !readable(address) {
        return None;
    }
    let address_accepts = match address.data_type {
        DatabricksType::Binary => Accepts::Block,
        _ => Accepts::Address,
    };
    let result = DatabricksType::Boolean;
    let raise = |state: &str| {
        format!(
            "WHEN {state}['k'] = 1 THEN {} WHEN {state}['k'] = 2 THEN {}",
            invalid(result, false),
            unread(result)
        )
    };
    let field =
        |name: &str, value: &Emitted| typed(format!("{IP_BOUND}['{name}']"), value.data_type);
    Some(typed(
        format!(
            "list_transform([{{'b': {b}, 'a': {a}}}], lambda {IP_BOUND}: \
             CASE WHEN {IP_BOUND}['b'] IS NULL OR {IP_BOUND}['a'] IS NULL THEN NULL \
             ELSE list_transform([{}], lambda ip_b: list_transform([{}], lambda ip_h: CASE \
             {} {} WHEN ip_b['v'] <> ip_h['v'] THEN FALSE \
             ELSE (ip_h['n'] & ~{mask}) = (ip_b['n'] & ~{mask}) END)[1])[1] END)[1]",
            read(&field("b", block), Accepts::Block),
            read(&field("a", address), address_accepts),
            raise("ip_b"),
            raise("ip_h"),
            b = block.sql,
            a = address.sql,
            mask = host_mask("ip_b['v']", "ip_b['p']"),
        ),
        result,
    ))
}
