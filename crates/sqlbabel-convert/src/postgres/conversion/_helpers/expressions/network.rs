//! `inet`, `cidr`, `macaddr` and `macaddr8` as network.c, inet_net_pton.c, inet_net_ntop.c, inet_cidr_ntop.c, mac.c and mac8.c read, write and compute them. An address is a struct of its family, 4 or 6, its mask length and its bits in a UHUGEINT, an IPv4 address in the low 32; a MAC address is its bytes in a UBIGINT. A constant is read and written at convert time; on a column each operator and function is an expression over the struct's fields, behind a NULL check only where it builds a struct, which DuckDB does not make NULL from NULL fields.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::postgres::conversion::constants::{COALESCE, NETWORK_RULE, WHOLE_ADDRESS_MASK};
use crate::postgres::conversion::models::{Address, Emitted, Literal, Net, PostgresType};

/// The error an address operation past the family's addresses raises, as PostgreSQL's message reads it.
const RESULT_RANGE_ERROR: &str = "result is out of range";
/// The error text raises where no rule shows how PostgreSQL reads it as a network type.
const UNREAD_NETWORK_ERROR: &str = "no rule reads this text as PostgreSQL reads a network address";
/// Every bit of a UHUGEINT, from which a family's masks are shifted.
const ALL_BITS: &str = "~ CAST(0 AS UHUGEINT)";
/// The bits of an IPv4 and an IPv6 address.
const IPV4_BITS: u32 = 32;
const IPV6_BITS: u32 = 128;
/// The bit `macaddr8_set7bit` sets, the 7th of the first byte, and the bytes `trunc` keeps of each MAC address.
const SEVENTH_BIT: u64 = 0x0200_0000_0000_0000;
const MAC_PREFIX: u64 = 0xFFFF_FF00_0000;
const MAC8_PREFIX: u64 = 0xFFFF_FF00_0000_0000;
/// Every bit of a `macaddr`.
const MAC_BITS: u64 = 0xFFFF_FFFF_FFFF;
/// The text concatenation operator, which PostgreSQL's `anynonarray || text` and `text || anynonarray` take any type beside.
const CONCATENATION: &str = "||";
/// The operands of a binary operator.
pub(crate) const BINARY: usize = 2;
/// The functions every PostgreSQL overload of which takes only network arguments.
const NETWORK_FUNCTIONS: &[&str] = &[
    "abbrev",
    "broadcast",
    "family",
    "host",
    "hostmask",
    "inet_merge",
    "inet_same_family",
    "macaddr8_set7bit",
    "masklen",
    "netmask",
    "network",
    "set_masklen",
];
/// The largest octet.
const OCTET_MAX: u32 = 255;
/// The octets of an IPv4 address, the bytes of an IPv6 one, and of a macaddr8.
const IPV4_OCTETS: usize = 4;
const IPV6_BYTES: usize = 16;
const MAC8_BYTES: usize = 8;
/// The bytes of an IPv6 group, and the most hexadecimal digits one takes.
const GROUP_BYTES: usize = 2;
const GROUP_DIGITS: u32 = 4;
/// The hexadecimal digits of a byte.
const BYTE_DIGITS: u32 = 2;
/// The most mask digits the IPv4 readers take, past which C's int may wrap.
const MASK_DIGITS: u32 = 9;
/// The first octet of a class D address, whose class mask is 4 bits.
const MULTICAST_OCTET: u8 = 224;
/// The shortest run of zero groups inet_net_ntop writes as `::`.
const ZERO_RUN: usize = 2;
/// The groups above the IPv4 address in an IPv4-mapped IPv6 one.
const V4_MAPPED: u128 = 0xFFFF;
/// The largest bigint, as an address difference.
const BIGINT_MAX: u128 = i64::MAX.unsigned_abs() as u128;
/// The word an IPv6 address's IPv4 tail starts at: its last two words hold the IPv4 octets.
const IPV4_TAIL_WORD: usize = 6;
/// The mask length past which inet_cidr_ntop_ipv6 writes an IPv4 tail's last octet.
const LAST_OCTET_FROM: u32 = 120;
/// The bytes of a macaddr.
const MAC_BYTES: usize = 6;

/// How text reads as a network value: its value, rejected as PostgreSQL rejects it, or unread where no rule shows how PostgreSQL reads it.
enum Read<T> {
    Value(T),
    Rejected,
    Unread,
}

/// `name` of typed values, none a string literal or NULL, where every overload of `name` takes one of the types `names` belong to: PostgreSQL rejects it, since no text, number or other type casts implicitly to a network, range or multirange type. `None` for any other name or a string literal or NULL argument, whose type PostgreSQL resolves from the call.
pub(crate) fn off_family(
    name: &str,
    args: &[Emitted],
    (names, rule): (&[&str], &'static str),
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let typed = args.iter().all(|value| {
        !matches!(value.literal, Some(Literal::Text(_))) && value.data_type != PostgresType::Null
    });
    if !names.contains(&name) || args.is_empty() || !typed {
        return None;
    }
    let _rule = site.log.rule(rule);
    let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
    Some(Err(outside_function(
        name,
        format!("PostgreSQL has no {name} of {}", types.join(", ")),
    )))
}

/// Whether every PostgreSQL overload of `name` is known beside a network, range or multirange argument: a function of `own`, the family's own, or an operator, `||` aside, whose `anynonarray || text` takes any type. A generic function such as `greatest` or `max` takes these types too, so where no rule converts it, no claim is made that PostgreSQL has none.
pub(crate) fn overloads_known(name: &str, own: &[&str]) -> bool {
    own.contains(&name)
        || (name != CONCATENATION
            && !name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_'))
}

/// An operator or function on network values, `None` where no argument is one, or for `coalesce`, which the caller resolves to the arguments' common type, so the caller's rules apply.
pub(crate) fn network(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if name == COALESCE {
        return None;
    }
    let net = |value: &Emitted| match value.data_type {
        PostgresType::Network(net) => Some(net),
        _ => None,
    };
    let kinds: Vec<Option<Net>> = args.iter().map(net).collect();
    let Some(first) = kinds.iter().flatten().next().copied() else {
        return off_family(name, args, (NETWORK_FUNCTIONS, NETWORK_RULE), site);
    };
    let _rule = site.log.rule(NETWORK_RULE);
    let outside = || {
        let types: String = args
            .iter()
            .map(|value| value.data_type.name())
            .collect::<Vec<_>>()
            .join(", ");
        Err(match overloads_known(name, NETWORK_FUNCTIONS) {
            true => outside_function(name, format!("PostgreSQL has no {name} of {types}")),
            false => refused_function(name, format!("no rule converts {name} of {types}")),
        })
    };
    if args
        .iter()
        .any(|value| value.data_type == PostgresType::Null)
    {
        return Some(Err(refused_function(
            name,
            format!("no rule converts {name} of a bare NULL"),
        )));
    }
    let args: Vec<Emitted> = args
        .iter()
        .map(|value| match &value.literal {
            Some(Literal::Text(text)) if args.len() == BINARY => network_literal(text, first),
            _ => value.clone(),
        })
        .collect();
    let address = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::Network(Net::Inet | Net::Cidr)
        )
    };
    let integer = |value: &Emitted| value.data_type.is_integral();
    let converted = match (name, args.as_slice()) {
        ("~", [x]) if address(x) => Some(Ok(on_address(x, |v| {
            built(v, &v.bits, &format!("xor({}, {})", v.address, v.all()))
        }))),
        ("&" | "|", [x, y]) if address(x) && address(y) => {
            let verb = match name {
                "&" => "AND",
                _ => "OR",
            };
            Some(Ok(on_addresses(x, y, |a, b| {
                let bits = match (&a.known, &b.known) {
                    (Some(p), Some(q)) => p.bits.max(q.bits).to_string(),
                    _ => format!("greatest({}, {})", a.bits, b.bits),
                };
                same_family(
                    a,
                    b,
                    &format!("cannot {verb} inet values of different sizes"),
                    built(a, &bits, &format!("({} {name} {})", a.address, b.address)),
                )
            })))
        }
        ("+", [x, n]) | ("+", [n, x]) if address(x) && integer(n) => Some(offset(x, n, false)),
        ("-", [x, n]) if address(x) && integer(n) => Some(offset(x, n, true)),
        ("-", [x, y]) if address(x) && address(y) => {
            if let (Some(Literal::Address(a)), Some(Literal::Address(b))) = (&x.literal, &y.literal)
            {
                return Some(Ok(address_difference(a, b)));
            }
            let difference = on_addresses(x, y, |a, b| {
                same_family(
                    a,
                    b,
                    "cannot subtract inet values of different sizes",
                    format!(
                        "if({a} >= {b}, CAST({a} - {b} AS BIGINT), CAST(-CAST({b} - {a} AS HUGEINT) AS BIGINT))",
                        a = a.address,
                        b = b.address
                    ),
                )
            });
            Some(Ok(typed(difference.sql, PostgresType::BigInt)))
        }
        ("<<" | "<<=" | ">>" | ">>=" | "&&", [x, y]) if address(x) && address(y) => {
            Some(Ok(contains(name, x, y)))
        }
        ("abbrev", [x]) if address(x) => Some(Ok(abbreviated(x))),
        ("broadcast", [x]) if address(x) => Some(Ok(on_address(x, |v| {
            built(
                v,
                &v.bits,
                &format!("({} | {})", v.address, v.host_mask(&v.bits)),
            )
        }))),
        ("network", [x]) if address(x) => {
            let network = on_address(x, |v| {
                built(
                    v,
                    &v.bits,
                    &format!("({} & {})", v.address, v.net_mask(&v.bits)),
                )
            });
            Some(Ok(typed(network.sql, PostgresType::Network(Net::Cidr))))
        }
        ("netmask", [x]) if address(x) => Some(Ok(on_address(x, |v| {
            built(v, &v.max(), &v.net_mask(&v.bits))
        }))),
        ("hostmask", [x]) if address(x) => Some(Ok(on_address(x, |v| {
            built(v, &v.max(), &v.host_mask(&v.bits))
        }))),
        ("family" | "masklen", [x]) if address(x) => {
            let field = match name {
                "family" => "family",
                _ => "bits",
            };
            let sql = bind(x, "net_a", |v| match field {
                "family" => v.family.clone(),
                _ => v.bits.clone(),
            });
            Some(Ok(typed(sql, PostgresType::Integer)))
        }
        ("host" | "text", [x]) if address(x) => Some(Ok(typed(
            address_text(
                x,
                match name {
                    "host" => Suffix::None,
                    _ => Suffix::Always,
                },
            ),
            PostgresType::Text,
        ))),
        ("inet_same_family", [x, y]) if address(x) && address(y) => {
            let same = bind(x, "net_a", |a| {
                bind(y, "net_b", |b| format!("({} = {})", a.family, b.family))
            });
            Some(Ok(typed(same, PostgresType::Boolean)))
        }
        ("inet_merge", [x, y]) if address(x) && address(y) => Some(Ok(merged(x, y))),
        ("set_masklen", [x, n]) if address(x) && integer(n) => Some(Ok(set_masklen(x, n))),
        ("~", [m]) if net(m) == Some(Net::Macaddr) => Some(Ok(mac_sql(
            format!("xor({}, CAST({MAC_BITS} AS UBIGINT))", m.sql),
            Net::Macaddr,
        ))),
        ("~", [m]) if net(m) == Some(Net::Macaddr8) => {
            Some(Ok(mac_sql(format!("(~ {})", m.sql), Net::Macaddr8)))
        }
        ("&" | "|", [m, k]) if net(m).is_some_and(is_mac) && net(m) == net(k) => {
            Some(Ok(mac_sql(format!("({} {name} {})", m.sql, k.sql), first)))
        }
        ("trunc", [m]) if net(m) == Some(Net::Macaddr) => Some(Ok(mac_sql(
            format!("({} & CAST({MAC_PREFIX} AS UBIGINT))", m.sql),
            Net::Macaddr,
        ))),
        ("trunc", [m]) if net(m) == Some(Net::Macaddr8) => Some(Ok(mac_sql(
            format!("({} & CAST({MAC8_PREFIX} AS UBIGINT))", m.sql),
            Net::Macaddr8,
        ))),
        ("macaddr8_set7bit", [m]) if net(m) == Some(Net::Macaddr8) => Some(Ok(mac_sql(
            format!("({} | CAST({SEVENTH_BIT} AS UBIGINT))", m.sql),
            Net::Macaddr8,
        ))),
        _ => None,
    };
    Some(converted.unwrap_or_else(outside))
}

/// Whether `net` is a MAC address type.
fn is_mac(net: Net) -> bool {
    matches!(net, Net::Macaddr | Net::Macaddr8)
}

/// A MAC address value of `net` from its SQL.
fn mac_sql(sql: String, net: Net) -> Emitted {
    typed(sql, PostgresType::Network(net))
}

/// The family `family()` returns for an address.
fn family_of(address: &Address) -> u32 {
    if address.v6 { 6 } else { 4 }
}

/// The bits of an address's family.
fn max_bits(address: &Address) -> u32 {
    if address.v6 { IPV6_BITS } else { IPV4_BITS }
}

/// An address operand's fields as DuckDB SQL: constants where the operand is one, else its struct's fields.
struct Fields {
    family: String,
    bits: String,
    address: String,
    known: Option<Address>,
}

impl Fields {
    /// The fields of `value`, whose SQL is `sql`: a column, or the name a lambda binds it to.
    fn of(value: &Emitted, sql: &str) -> Fields {
        match &value.literal {
            Some(Literal::Address(a)) => Fields {
                family: family_of(a).to_string(),
                bits: a.bits.to_string(),
                address: format!("CAST({} AS UHUGEINT)", a.value),
                known: Some(*a),
            },
            _ => Fields {
                family: format!("{sql}['family']"),
                bits: format!("{sql}['bits']"),
                address: format!("{sql}['address']"),
                known: None,
            },
        }
    }

    /// The bits of the family, 32 or 128.
    fn max(&self) -> String {
        match &self.known {
            Some(a) => max_bits(a).to_string(),
            None => format!("if({} = 4, {IPV4_BITS}, {IPV6_BITS})", self.family),
        }
    }

    /// Every bit of the family's addresses.
    fn all(&self) -> String {
        match &self.known {
            Some(a) => format!("CAST({} AS UHUGEINT)", ones(max_bits(a))),
            None => format!(
                "({ALL_BITS} >> {})",
                count(&format!("{IPV6_BITS} - {}", self.max()))
            ),
        }
    }

    /// The bits right of a mask of `bits` bits.
    fn host_mask(&self, bits: &str) -> String {
        match (&self.known, bits.parse::<u32>()) {
            (Some(a), Ok(bits)) => format!("CAST({} AS UHUGEINT)", ones(max_bits(a) - bits)),
            _ => format!(
                "({ALL_BITS} >> {})",
                count(&format!("{IPV6_BITS} - {} + {bits}", self.max()))
            ),
        }
    }

    /// The mask of `bits` bits.
    fn net_mask(&self, bits: &str) -> String {
        match (&self.known, bits.parse::<u32>()) {
            (Some(a), Ok(bits)) => format!(
                "CAST({} AS UHUGEINT)",
                ones(max_bits(a)) ^ ones(max_bits(a) - bits)
            ),
            _ => format!("xor({}, {})", self.all(), self.host_mask(bits)),
        }
    }
}

/// The number whose low `bits` bits are set.
fn ones(bits: u32) -> u128 {
    match bits {
        0 => 0,
        bits => u128::MAX >> (IPV6_BITS - bits),
    }
}

/// A shift count, which DuckDB takes on a UHUGEINT only as a UHUGEINT unless it is a constant.
fn count(sql: &str) -> String {
    match sql.parse::<u32>() {
        Ok(_) => sql.to_owned(),
        Err(_) => format!("CAST({sql} AS UHUGEINT)"),
    }
}

/// Whether `sql` is a plain column reference, which may be named more than once.
pub(crate) fn plain(sql: &str) -> bool {
    !sql.is_empty()
        && sql
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '"' | '.'))
}

/// `body` over the fields of `value`, bound once by a lambda where its SQL is more than a column.
fn bind(value: &Emitted, name: &str, body: impl FnOnce(&Fields) -> String) -> String {
    if value.literal.is_some() || plain(&value.sql) {
        return body(&Fields::of(value, &value.sql));
    }
    format!(
        "list_transform([{}], lambda {name}: {})[1]",
        value.sql,
        body(&Fields::of(value, name))
    )
}

/// The key DuckDB orders `value`, an inet or cidr, by as PostgreSQL's network_cmp does: the family, then the network's bits as 0s and 1s, whose common part compares first and the shorter of which sorts first, then the whole address; a constant's key is folded.
pub(crate) fn ordering_key(value: &Emitted) -> String {
    if let Some(Literal::Address(a)) = &value.literal {
        let digits = format!("{:0width$b}", a.value, width = max_bits(a) as usize);
        return format!(
            "{{'family': {}, 'prefix': {}, 'address': CAST({} AS UHUGEINT)}}",
            family_of(a),
            quoted_text(&digits[..a.bits as usize]),
            a.value
        );
    }
    bind(value, "net_key", |v| {
        not_null(
            &[(value, v)],
            format!(
                "{{'family': {}, 'prefix': left(lpad(bin({}), if({} = 4, {IPV4_BITS}, {IPV6_BITS}), '0'), {}), 'address': {}}}",
                v.family, v.address, v.family, v.bits, v.address
            ),
        )
    })
}

/// `struct` behind a check that `values` are not NULL, left out for a constant.
fn not_null(values: &[(&Emitted, &Fields)], result: String) -> String {
    let checks: Vec<String> = values
        .iter()
        .filter(|(value, fields)| fields.known.is_none() && value.literal.is_none())
        .map(|(_, fields)| format!("{} IS NOT NULL", fields.family))
        .collect();
    match checks.is_empty() {
        true => result,
        false => format!("CASE WHEN {} THEN {result} END", checks.join(" AND ")),
    }
}

/// An address of `v`'s family with mask length `bits` and bits `address`.
fn built(v: &Fields, bits: &str, address: &str) -> String {
    format!(
        "{{'family': {}, 'bits': {bits}, 'address': {address}}}",
        v.family
    )
}

/// An `inet` from one address operand, NULL where it is.
fn on_address(x: &Emitted, body: impl FnOnce(&Fields) -> String) -> Emitted {
    let sql = bind(x, "net_a", |v| {
        let result = body(v);
        let check = match v.known {
            Some(_) => None,
            None => Some(format!("{} IS NOT NULL", v.family)),
        };
        match check {
            Some(check) => format!("CASE WHEN {check} THEN {result} END"),
            None => result,
        }
    });
    typed(sql, PostgresType::Network(Net::Inet))
}

/// An `inet` from two address operands, NULL where either is.
fn on_addresses(
    x: &Emitted,
    y: &Emitted,
    body: impl FnOnce(&Fields, &Fields) -> String,
) -> Emitted {
    let sql = bind(x, "net_a", |a| {
        bind(y, "net_b", |b| {
            let result = body(a, b);
            not_null(&[(x, a), (y, b)], result)
        })
    });
    typed(sql, PostgresType::Network(Net::Inet))
}

/// `result` where both addresses are of one family, else PostgreSQL's error `message`; folded where both families are known.
fn same_family(a: &Fields, b: &Fields, message: &str, result: String) -> String {
    match (&a.known, &b.known) {
        (Some(p), Some(q)) if p.v6 == q.v6 => result,
        (Some(_), Some(_)) => format!("error({})", rejected(message)),
        _ => format!(
            "CASE WHEN {} <> {} THEN error({}) ELSE {result} END",
            a.family,
            b.family,
            rejected(message)
        ),
    }
}

/// `x + n` or, where `minus`, `x - n` with `n` a bigint: PostgreSQL's `internal_inetpl`, which raises past the family's addresses and negates the smallest bigint to itself.
fn offset(x: &Emitted, n: &Emitted, minus: bool) -> Result<Emitted, Refusal> {
    let known = match &n.literal {
        Some(Literal::Number(digits)) => {
            let Ok(known) = digits.parse::<i64>() else {
                return Err(refused_function(
                    if minus { "-" } else { "+" },
                    format!("no rule adds the number {digits} to an address"),
                ));
            };
            Some(known)
        }
        _ => None,
    };
    let sql = bind(x, "net_a", |v| {
        let sum = match known {
            Some(k) => {
                let k = if minus { k.wrapping_neg() } else { k };
                match k >= 0 {
                    true => format!("{} + CAST({k} AS UHUGEINT)", v.address),
                    false => format!(
                        "{} - CAST({} AS UHUGEINT)",
                        v.address,
                        i128::from(k).unsigned_abs()
                    ),
                }
            }
            None if minus => format!(
                "if({n} > 0 OR {n} = -9223372036854775808, {a} - CAST(abs(CAST({n} AS HUGEINT)) AS UHUGEINT), {a} + CAST(-CAST({n} AS HUGEINT) AS UHUGEINT))",
                n = n.sql,
                a = v.address
            ),
            None => format!(
                "if({n} >= 0, {a} + CAST({n} AS UHUGEINT), {a} - CAST(-CAST({n} AS HUGEINT) AS UHUGEINT))",
                n = n.sql,
                a = v.address
            ),
        };
        let address = match &v.known {
            Some(a) if a.v6 => sum,
            _ => format!(
                "list_transform([{sum}], lambda net_sum: if(net_sum >> {} = 0, net_sum, error('{RESULT_RANGE_ERROR}')))[1]",
                count(&v.max())
            ),
        };
        let result = built(v, &v.bits, &address);
        let mut checks: Vec<String> = Vec::new();
        if v.known.is_none() {
            checks.push(format!("{} IS NOT NULL", v.family));
        }
        if known.is_none() {
            checks.push(format!("{} IS NOT NULL", n.sql));
        }
        match checks.is_empty() {
            true => result,
            false => format!("CASE WHEN {} THEN {result} END", checks.join(" AND ")),
        }
    });
    Ok(typed(sql, PostgresType::Network(Net::Inet)))
}

/// `a - b` of two address constants, folded as inetmi computes it: a bigint, or its error where the families differ or the difference is past a bigint.
fn address_difference(a: &Address, b: &Address) -> Emitted {
    let difference = match a.value >= b.value {
        true => (a.value - b.value <= BIGINT_MAX).then(|| (a.value - b.value) as i64),
        false => {
            (b.value - a.value <= BIGINT_MAX + 1).then(|| (-((b.value - a.value) as i128)) as i64)
        }
    };
    let sql = match (a.v6 == b.v6, difference) {
        (false, _) => format!(
            "error({})",
            rejected("cannot subtract inet values of different sizes")
        ),
        (true, Some(difference)) => format!("CAST({difference} AS BIGINT)"),
        (true, None) => format!("error('{RESULT_RANGE_ERROR}')"),
    };
    typed(sql, PostgresType::BigInt)
}

/// `<<`, `<<=`, `>>`, `>>=` or `&&`: whether one address's network holds the other's, as network_sub and its siblings compare the leading bits; each part names both operands, so a NULL one makes it NULL.
fn contains(name: &str, x: &Emitted, y: &Emitted) -> Emitted {
    let sql = bind(x, "net_a", |a| {
        bind(y, "net_b", |b| {
            let (order, prefix) = match name {
                "<<" => (Some(format!("{} > {}", a.bits, b.bits)), b.bits.clone()),
                "<<=" => (Some(format!("{} >= {}", a.bits, b.bits)), b.bits.clone()),
                ">>" => (Some(format!("{} < {}", a.bits, b.bits)), a.bits.clone()),
                ">>=" => (Some(format!("{} <= {}", a.bits, b.bits)), a.bits.clone()),
                _ => (None, format!("least({}, {})", a.bits, b.bits)),
            };
            let shift = count(&format!("{} - {prefix}", a.max()));
            let mut parts = vec![format!("{} = {}", a.family, b.family)];
            parts.extend(order);
            parts.push(format!(
                "{} >> {shift} = {} >> {shift}",
                a.address, b.address
            ));
            format!("({})", parts.join(" AND "))
        })
    });
    typed(sql, PostgresType::Boolean)
}

/// `inet_merge`: the smallest network holding both addresses, as a cidr.
fn merged(x: &Emitted, y: &Emitted) -> Emitted {
    let sql = bind(x, "net_a", |a| {
        bind(y, "net_b", |b| {
            let common = format!(
                "least({}, {}, {} - length(ltrim(bin(xor({}, {})), '0')))",
                a.bits,
                b.bits,
                a.max(),
                a.address,
                b.address
            );
            let result = format!(
                "list_transform([{common}], lambda net_bits: {})[1]",
                built(
                    a,
                    "net_bits",
                    &format!("({} & {})", a.address, a.net_mask("net_bits"))
                )
            );
            same_family(
                a,
                b,
                "cannot merge addresses from different families",
                not_null(&[(x, a), (y, b)], result),
            )
        })
    });
    typed(sql, PostgresType::Network(Net::Cidr))
}

/// `set_masklen`: the mask length `n`, -1 for the family's whole address, raising outside 0 to its bits; a cidr's bits right of the new mask cleared.
fn set_masklen(x: &Emitted, n: &Emitted) -> Emitted {
    let net = match x.data_type {
        PostgresType::Network(net) => net,
        _ => Net::Inet,
    };
    let sql = bind(x, "net_a", |v| {
        let address = match net {
            Net::Cidr => format!("({} & {})", v.address, v.net_mask("net_bits")),
            _ => v.address.clone(),
        };
        let present = match v.known {
            Some(_) => String::new(),
            None => format!("{} IS NOT NULL AND ", v.family),
        };
        let checked = format!(
            "CASE WHEN {present}net_bits NOT BETWEEN 0 AND {max} THEN error({message} || net_bits) WHEN {present}net_bits IS NOT NULL THEN {result} END",
            max = v.max(),
            message = rejected("invalid mask length: "),
            result = built(v, "net_bits", &address)
        );
        let bits = match &n.literal {
            Some(Literal::Number(number)) if number == WHOLE_ADDRESS_MASK => v.max().to_string(),
            Some(Literal::Number(_)) => n.sql.clone(),
            _ => format!("if({} = -1, {}, {})", n.sql, v.max(), n.sql),
        };
        format!("list_transform([{bits}], lambda net_bits: {checked})[1]")
    });
    typed(sql, PostgresType::Network(net))
}

/// What follows an address's text: nothing, its mask length always, or as its type's output writes it.
#[derive(Clone, Copy)]
enum Suffix {
    None,
    Always,
    Output(Net),
}

/// `abbrev`: an inet as its output writes it, a cidr as inet_cidr_ntop abbreviates it.
fn abbreviated(x: &Emitted) -> Emitted {
    let text = match x.data_type {
        PostgresType::Network(Net::Cidr) => match &x.literal {
            Some(Literal::Address(a)) => quoted_text(&cidr_abbrev(a)),
            _ => bind(x, "net_a", |v| {
                let octets = (0..4)
                    .map(|at| format!("({} >> {}) & 255", v.address, 24 - 8 * at))
                    .collect::<Vec<String>>()
                    .join(", ");
                format!(
                    "CASE WHEN {family} = 4 THEN if({bits} = 0, '0', array_to_string([{octets}][1:({bits} + 7) // 8], '.')) || '/' || {bits} \
                     WHEN {bits} = 0 THEN '::/0' WHEN {family} IS NOT NULL THEN {ipv6} || '/' || {bits} END",
                    family = v.family,
                    bits = v.bits,
                    ipv6 = ipv6_cidr_abbrev(v)
                )
            }),
        },
        _ => address_text(x, Suffix::Output(Net::Inet)),
    };
    typed(text, PostgresType::Text)
}

/// `abbrev` of a cidr constant as inet_cidr_ntop writes it: IPv4 octets up to the mask, or IPv6 words up to the mask.
fn cidr_abbrev(address: &Address) -> String {
    if address.v6 {
        return ipv6_cidr_text(address.value.to_be_bytes(), address.bits);
    }
    let octets = (address.value as u32).to_be_bytes();
    let shown: Vec<String> = octets
        .iter()
        .take(address.bits.div_ceil(8) as usize)
        .map(u8::to_string)
        .collect();
    let body = match shown.is_empty() {
        true => "0".to_owned(),
        false => shown.join("."),
    };
    format!("{body}/{}", address.bits)
}

/// inet_cidr_ntop_ipv6: the words up to the mask, at least two, the zero run it finds written `::`, and the last words as IPv4 octets where the run is a mapped or compatible prefix. Its run search keeps counting a shorter run across the words that end it, which this keeps.
fn ipv6_cidr_text(bytes: [u8; IPV6_BYTES], bits: u32) -> String {
    if bits == 0 {
        return "::/0".to_owned();
    }
    let words = (bits.div_ceil(16) as usize).max(GROUP_BYTES);
    let word = |p: usize| u32::from(bytes[2 * p]) << 8 | u32::from(bytes[2 * p + 1]);
    let (mut zero_s, mut zero_l, mut tmp_s, mut tmp_l) = (0, 0, 0, 0);
    for p in 0..words {
        if word(p) == 0 {
            if tmp_l == 0 {
                tmp_s = p;
            }
            tmp_l += 1;
        } else if tmp_l > 0 && zero_l < tmp_l {
            (zero_s, zero_l, tmp_l) = (tmp_s, tmp_l, 0);
        }
    }
    if tmp_l > 0 && zero_l < tmp_l {
        (zero_s, zero_l) = (tmp_s, tmp_l);
    }
    let ipv4 = zero_l != words
        && zero_s == 0
        && (zero_l == IPV4_TAIL_WORD
            || (zero_l == IPV4_TAIL_WORD - 1 && u128::from(word(IPV4_TAIL_WORD - 1)) == V4_MAPPED)
            || (zero_l == IPV4_TAIL_WORD + 1
                && bytes[IPV6_BYTES - 2] != 0
                && bytes[IPV6_BYTES - 1] != 1));
    let mut text = String::new();
    for p in 0..words {
        if zero_l != 0 && (zero_s..zero_s + zero_l).contains(&p) {
            if p == zero_s {
                text.push(':');
            }
            if p == words - 1 {
                text.push(':');
            }
        } else if ipv4 && p >= IPV4_TAIL_WORD {
            text.push(if p == IPV4_TAIL_WORD { ':' } else { '.' });
            text.push_str(&bytes[2 * p].to_string());
            if p != IPV4_TAIL_WORD + 1 || bits > LAST_OCTET_FROM {
                text.push('.');
                text.push_str(&bytes[2 * p + 1].to_string());
            }
        } else {
            if p > 0 {
                text.push(':');
            }
            text.push_str(&format!("{:x}", word(p)));
        }
    }
    format!("{text}/{bits}")
}

/// `ipv6_cidr_text` of an IPv6 cidr operand with a mask, as DuckDB SQL without the `/bits`: the words found by a reduce that keeps the same run state.
fn ipv6_cidr_abbrev(v: &Fields) -> String {
    let words = format!("greatest(({} + 15) // 16, 2)", v.bits);
    let word = |p: &str| {
        format!(
            "CAST(({} >> CAST(112 - 16 * {p} AS UHUGEINT)) & 65535 AS BIGINT)",
            v.address
        )
    };
    let byte = |at: &str| {
        format!(
            "CAST(({} >> CAST(120 - 8 * ({at}) AS UHUGEINT)) & 255 AS BIGINT)",
            v.address
        )
    };
    let zero = "CAST(0 AS BIGINT)";
    let run = format!(
        "list_reduce(list_transform(range({words}), lambda net_p: {w}), lambda net_r, net_w, net_i: CASE \
         WHEN net_w = 0 THEN {{'zs': net_r['zs'], 'zl': net_r['zl'], 'ts': if(net_r['tl'] = 0, net_i - 1, net_r['ts']), 'tl': net_r['tl'] + 1}} \
         WHEN net_r['tl'] > 0 AND net_r['zl'] < net_r['tl'] THEN {{'zs': net_r['ts'], 'zl': net_r['tl'], 'ts': net_r['ts'], 'tl': {zero}}} \
         ELSE net_r END, {{'zs': {zero}, 'zl': {zero}, 'ts': {zero}, 'tl': {zero}}})",
        w = word("net_p")
    );
    let best = "if(net_z['tl'] > 0 AND net_z['zl'] < net_z['tl'], {'s': net_z['ts'], 'l': net_z['tl']}, {'s': net_z['zs'], 'l': net_z['zl']})";
    let ipv4 = format!(
        "net_b['l'] <> {words} AND net_b['s'] = 0 AND (net_b['l'] = 6 OR (net_b['l'] = 5 AND {} = 65535) OR (net_b['l'] = 7 AND {} <> 0 AND {} <> 1))",
        word("5"),
        byte("14"),
        byte("15")
    );
    let part = format!(
        "CASE WHEN net_b['l'] <> 0 AND net_p >= net_b['s'] AND net_p < net_b['s'] + net_b['l'] \
         THEN if(net_p = net_b['s'], ':', '') || if(net_p = {words} - 1, ':', '') \
         WHEN {ipv4} AND net_p > 5 THEN if(net_p = 6, ':', '.') || {} || if(net_p <> 7 OR {} > 120, '.' || {}, '') \
         ELSE if(net_p > 0, ':', '') || format('{{:x}}', {}) END",
        byte("2 * net_p"),
        v.bits,
        byte("2 * net_p + 1"),
        word("net_p")
    );
    format!(
        "list_transform([{run}], lambda net_z: list_transform([{best}], lambda net_b: \
         array_to_string(list_transform(range({words}), lambda net_p: {part}), ''))[1])[1]"
    )
}

/// The text of the address `x`: its address as inet_net_ntop writes it, then the suffix.
fn address_text(x: &Emitted, suffix: Suffix) -> String {
    if let Some(Literal::Address(a)) = &x.literal {
        return quoted_text(&written(a, suffix));
    }
    let body = |v: &str| {
        let fields = format!("{v}['address']");
        let tail = match suffix {
            Suffix::None => String::new(),
            Suffix::Always | Suffix::Output(Net::Cidr) => format!(" || '/' || {v}['bits']"),
            Suffix::Output(_) => format!(
                " || if({v}['bits'] = if({v}['family'] = 4, {IPV4_BITS}, {IPV6_BITS}), '', '/' || {v}['bits'])"
            ),
        };
        format!(
            "if({v}['family'] = 4, {}, {}){tail}",
            ipv4_sql(&fields),
            ipv6_sql(&fields)
        )
    };
    format!(
        "list_transform(list_filter([{}], lambda net: net IS NOT NULL), lambda net: {})[1]",
        x.sql,
        body("net")
    )
}

/// DuckDB SQL writing the low 32 bits of `a` as dotted decimal octets.
fn ipv4_sql(a: &str) -> String {
    format!(
        "printf('%d.%d.%d.%d', ({a} >> 24) & 255, ({a} >> 16) & 255, ({a} >> 8) & 255, {a} & 255)"
    )
}

/// DuckDB SQL writing `a` as inet_net_ntop writes an IPv6 address: hexadecimal groups, the first longest run of two or more zero groups as `::`, and an IPv4-compatible or IPv4-mapped address's last 32 bits as dotted octets.
fn ipv6_sql(a: &str) -> String {
    let groups = format!(
        "array_to_string(list_transform(range(8), lambda net_at: printf('%x', ({a} >> CAST(112 - 16 * net_at AS UHUGEINT)) & 65535)), ':')"
    );
    let longest = "coalesce(list_max(list_transform(regexp_extract_all(':' || net_groups, '(:0)+'), lambda net_run: length(net_run) // 2)), 0)";
    let compressed = format!(
        "list_transform([{groups}], lambda net_groups: list_transform([{longest}], lambda net_zeros: if(net_zeros >= 2, regexp_replace(net_groups, '(^|:)0' || repeat(':0', net_zeros - 1) || '(:|$)', '::'), net_groups))[1])[1]"
    );
    let v4 = ipv4_sql(a);
    format!(
        "CASE WHEN {a} >> 32 = 65535 THEN '::ffff:' || {v4} WHEN {a} >> 32 = 0 AND {a} >> 16 <> 0 THEN '::' || {v4} ELSE {compressed} END"
    )
}

/// The text of a constant address as PostgreSQL writes it with `suffix`.
fn written(address: &Address, suffix: Suffix) -> String {
    let body = match address.v6 {
        true => ipv6_text(address.value),
        false => ipv4_text(address.value as u32),
    };
    let tail = match suffix {
        Suffix::None => false,
        Suffix::Always | Suffix::Output(Net::Cidr) => true,
        Suffix::Output(_) => address.bits != max_bits(address),
    };
    match tail {
        true => format!("{body}/{}", address.bits),
        false => body,
    }
}

/// An IPv4 address as dotted decimal octets.
fn ipv4_text(value: u32) -> String {
    let [a, b, c, d] = value.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}

/// An IPv6 address as inet_net_ntop writes it.
fn ipv6_text(value: u128) -> String {
    let words: Vec<u32> = (0..8)
        .map(|at| ((value >> (112 - 16 * at)) & 0xFFFF) as u32)
        .collect();
    if value >> IPV4_BITS == V4_MAPPED {
        return format!("::ffff:{}", ipv4_text(value as u32));
    }
    if value >> 32 == 0 && value >> 16 != 0 {
        return format!("::{}", ipv4_text(value as u32));
    }
    let (mut best, mut run): ((usize, usize), Option<(usize, usize)>) = ((0, 0), None);
    for (at, word) in words.iter().enumerate() {
        run = match (*word, run) {
            (0, Some((start, length))) => Some((start, length + 1)),
            (0, None) => Some((at, 1)),
            _ => None,
        };
        if let Some((start, length)) = run
            && length > best.1
        {
            best = (start, length);
        }
    }
    let hex = |words: &[u32]| {
        words
            .iter()
            .map(|word| format!("{word:x}"))
            .collect::<Vec<String>>()
            .join(":")
    };
    match best.1 >= ZERO_RUN {
        true => format!(
            "{}::{}",
            hex(&words[..best.0]),
            hex(&words[best.0 + best.1..])
        ),
        false => hex(&words),
    }
}

/// The string literal `value` read as `net`: a folded constant, or the error PostgreSQL raises reading it.
pub(crate) fn network_literal(value: &str, net: Net) -> Emitted {
    let target = PostgresType::Network(net);
    let raise = |error: String| {
        typed(
            format!("CAST(error({error}) AS {})", target.duckdb_name()),
            target,
        )
    };
    let syntax = || {
        rejected(&format!(
            "invalid input syntax for type {}: \"{value}\"",
            net.sql_name()
        ))
    };
    match net {
        Net::Inet | Net::Cidr => match read_address(value.as_bytes(), net == Net::Cidr) {
            Read::Value(address) => Emitted {
                sql: format!(
                    "{{'family': {}, 'bits': {}, 'address': CAST({} AS UHUGEINT)}}",
                    family_of(&address),
                    address.bits,
                    address.value
                ),
                data_type: target,
                literal: Some(Literal::Address(address)),
            },
            Read::Rejected => raise(syntax()),
            Read::Unread => raise(quoted_text(UNREAD_NETWORK_ERROR)),
        },
        Net::Macaddr | Net::Macaddr8 => {
            let read = match net {
                Net::Macaddr => read_mac(value),
                _ => read_mac8(value.as_bytes()),
            };
            match read {
                Read::Value(bytes) => Emitted {
                    sql: format!("CAST({bytes} AS UBIGINT)"),
                    data_type: target,
                    literal: Some(Literal::Mac(bytes)),
                },
                Read::Rejected => raise(syntax()),
                Read::Unread => raise(quoted_text(UNREAD_NETWORK_ERROR)),
            }
        }
    }
}

/// `value` of a network type as the text PostgreSQL writes for it: folded for a constant.
pub(crate) fn network_text(value: &Emitted, net: Net) -> String {
    match net {
        Net::Inet | Net::Cidr => address_text(value, Suffix::Output(net)),
        Net::Macaddr | Net::Macaddr8 => {
            let digits = if net == Net::Macaddr { 12 } else { 16 };
            if let Some(Literal::Mac(bytes)) = &value.literal {
                return quoted_text(&mac_text(*bytes, digits));
            }
            format!(
                "rtrim(regexp_replace(printf('%0{digits}x', {}), '(..)', '\\1:', 'g'), ':')",
                value.sql
            )
        }
    }
}

/// A MAC address's `digits` hexadecimal digits, two to a byte, bytes separated by colons.
fn mac_text(bytes: u64, digits: usize) -> String {
    let hex = format!("{bytes:0digits$x}");
    hex.as_bytes()
        .chunks(2)
        .map(|pair| String::from_utf8_lossy(pair).into_owned())
        .collect::<Vec<String>>()
        .join(":")
}

/// The text column `x` read as `net`, as PostgreSQL's readers take it: dotted decimal IPv4 as inet_net_pton_ipv4 (inet: one to four octets, a trailing dot, all 32 bits without a mask, which fewer octets don't fill) and inet_cidr_pton_ipv4 (cidr: the first octet's class without a mask, widened to the octets written), a mask's leading zeros counting for nothing; IPv6 in its plain forms; macaddr in macaddr_in's formats, colon-separated groups other than six rejected; macaddr8 exactly as macaddr8_in. Text PostgreSQL rejects raises its error; cidr's hexadecimal form, a mask of ten or more digits, which C's int may wrap, and other text raise that no rule reads it.
pub(crate) fn read_network(x: &str, net: Net) -> Emitted {
    let target = PostgresType::Network(net);
    let syntax = rejected(&format!("invalid input syntax for type {}", net.sql_name()));
    let unread = quoted_text(UNREAD_NETWORK_ERROR);
    let body = match net {
        Net::Inet | Net::Cidr => {
            let v4_octets = r"0*[0-9]{1,3}(\.0*[0-9]{1,3}){0,3}";
            let v4_dot = match net {
                Net::Inet => r"\.?",
                _ => "",
            };
            let v4 = format!("{v4_octets}{v4_dot}(/0*[0-9]{{1,9}})?");
            let v4_unread = match net {
                Net::Cidr => {
                    format!("{v4_octets}/0*[1-9][0-9]{{9,}}|0[xX][0-9a-fA-F]{{1,8}}(/[0-9]+)?")
                }
                _ => format!("{v4_octets}{v4_dot}/0*[1-9][0-9]{{9,}}"),
            };
            let v6 = r"([0-9a-fA-F]{1,4}(:[0-9a-fA-F]{1,4})*)?(::([0-9a-fA-F]{1,4}(:[0-9a-fA-F]{1,4})*)?)?(/(0|[1-9][0-9]{0,2}))?";
            let octets = "list_transform(list_filter(string_split(split_part(net_text, '/', 1), '.'), lambda net_octet: net_octet <> ''), lambda net_octet: CAST(net_octet AS BIGINT))";
            let v4_default = match net {
                Net::Cidr => "CASE WHEN len(net_octets) = 1 AND net_octets[1] = 224 THEN 4 ELSE greatest(8 * len(net_octets), CASE WHEN net_octets[1] >= 240 THEN 32 WHEN net_octets[1] >= 224 THEN 8 WHEN net_octets[1] >= 192 THEN 24 WHEN net_octets[1] >= 128 THEN 16 ELSE 8 END) END".to_owned(),
                _ => IPV4_BITS.to_string(),
            };
            let v4_bits = format!(
                "if(strpos(net_text, '/') > 0, CAST(split_part(net_text, '/', 2) AS BIGINT), {v4_default})"
            );
            let v4_short = match net {
                Net::Inet => " OR net_bits // 8 > len(net_octets)",
                _ => "",
            };
            let v4_value = "CAST(list_reduce(net_octets, lambda net_high, net_low: net_high * 256 + net_low) << (8 * (4 - len(net_octets))) AS UHUGEINT)";
            let groups = |part: &str| {
                format!(
                    "list_filter(string_split(coalesce(string_split(split_part(net_text, '/', 1), '::')[{part}], ''), ':'), lambda net_group: net_group <> '')"
                )
            };
            let (head, tail) = (groups("1"), groups("2"));
            let hex = |list: &str| {
                format!(
                    "array_to_string(list_transform({list}, lambda net_group: lpad(net_group, 4, '0')), '')"
                )
            };
            let v6_bits = format!(
                "coalesce(CAST(nullif(split_part(net_text, '/', 2), '') AS INTEGER), {IPV6_BITS})"
            );
            let host_bits_set = |value: &str, bits: &str, max: u32| match net {
                Net::Cidr => format!(
                    " WHEN {value} & ({ALL_BITS} >> CAST({} - {max} + {bits} AS UHUGEINT)) <> 0 THEN error({})",
                    IPV6_BITS,
                    rejected("invalid cidr value")
                ),
                _ => String::new(),
            };
            let v4_built = format!(
                "list_transform([{octets}], lambda net_octets: list_transform([{v4_bits}], lambda net_bits: CASE WHEN list_max(net_octets) > {OCTET_MAX} OR net_bits > {IPV4_BITS}{v4_short} THEN error({syntax}){} ELSE {{'family': 4, 'bits': net_bits, 'address': {v4_value}}} END)[1])[1]",
                host_bits_set(v4_value, "net_bits", IPV4_BITS)
            );
            let v6_value = format!(
                "CAST('0x' || {} || repeat('0000', 8 - len({head}) - len({tail})) || {} AS UHUGEINT)",
                hex(&head),
                hex(&tail)
            );
            let v6_built = format!(
                "list_transform([{v6_bits}], lambda net_bits: CASE WHEN net_bits > {IPV6_BITS} OR len({head}) + len({tail}) > if(strpos(net_text, '::') > 0, 7, 8) OR (strpos(net_text, '::') = 0 AND len({head}) <> 8) THEN error({syntax}){} ELSE {{'family': 6, 'bits': net_bits, 'address': {v6_value}}} END)[1]",
                host_bits_set(&v6_value, "net_bits", IPV6_BITS)
            );
            format!(
                "CASE WHEN strpos(net_text, ':') = 0 AND regexp_full_match(net_text, '{v4}') THEN {v4_built} \
                 WHEN strpos(net_text, ':') = 0 AND regexp_full_match(net_text, '{v4_unread}') THEN error({unread}) \
                 WHEN strpos(net_text, ':') = 0 THEN error({syntax}) \
                 WHEN strpos(net_text, '.') > 0 THEN error({unread}) \
                 WHEN regexp_full_match(net_text, '{v6}') THEN {v6_built} ELSE error({syntax}) END"
            )
        }
        Net::Macaddr => {
            let hex2 = "(?:[0-9a-fA-F]{2})";
            let shapes = [
                format!("{hex2}(:{hex2}){{5}}"),
                format!("{hex2}(-{hex2}){{5}}"),
                format!("{hex2}{{3}}[:-]{hex2}{{3}}"),
                format!(r"{hex2}{{2}}\.{hex2}{{2}}\.{hex2}{{2}}"),
                format!("{hex2}{{2}}-{hex2}{{2}}-{hex2}{{2}}"),
                format!("{hex2}{{6}}"),
            ];
            let group = "[0-9a-fA-F]{1,2}";
            let colons = format!("{group}(:{group}){{0,4}}|{group}(:{group}){{6,}}");
            format!(
                "CASE WHEN regexp_full_match(net_text, '{}') THEN CAST('0x' || regexp_replace(net_text, '[^0-9a-fA-F]', '', 'g') AS UBIGINT) \
                 WHEN regexp_full_match(net_text, '{colons}') OR NOT regexp_matches(net_text, '[0-9a-fA-F]') THEN error({syntax}) ELSE error({unread}) END",
                shapes.join("|")
            )
        }
        Net::Macaddr8 => {
            let (hex2, space) = ("[0-9a-fA-F]{2}", r"[ \t\n\v\f\r]");
            let shapes: Vec<String> = [(":", r"\-."), ("-", ":."), (r"\.", r":\-")]
                .iter()
                .map(|(spacer, others)| {
                    format!(
                        "{space}*{hex2}({spacer}?{hex2}){{5}}(({spacer}?{hex2}){{2}})?({spacer}?{space}+|{spacer}.?|[^{others}])?"
                    )
                })
                .collect();
            let bytes = format!("regexp_extract_all(net_text, '{hex2}')");
            format!(
                "CASE WHEN regexp_full_match(net_text, '(?s){}') THEN list_transform([{bytes}], lambda net_bytes: CAST('0x' || array_to_string(if(len(net_bytes) = 6, net_bytes[1:3] || ['ff', 'fe'] || net_bytes[4:6], net_bytes), '') AS UBIGINT))[1] \
                 ELSE error({syntax}) END",
                shapes.join("|")
            )
        }
    };
    typed(
        format!(
            "list_transform(list_filter([{x}], lambda net_text: net_text IS NOT NULL), lambda net_text: CAST({body} AS {}))[1]",
            target.duckdb_name()
        ),
        target,
    )
}

/// The byte at `at`, or 0 past the end, as C reads a terminated string.
fn at(src: &[u8], at: usize) -> u8 {
    src.get(at).copied().unwrap_or(0)
}

/// A hexadecimal digit's value.
fn hex_value(ch: u8) -> u32 {
    char::from(ch).to_digit(16).unwrap_or(0)
}

/// network_in: `src` as an inet or, where `cidr`, a cidr, whose bits right of the mask must be clear.
fn read_address(src: &[u8], cidr: bool) -> Read<Address> {
    let v6 = src.contains(&b':');
    let read = match (v6, cidr) {
        (true, _) => ipv6_pton(src),
        (false, false) => ipv4_net_pton(src),
        (false, true) => ipv4_cidr_pton(src),
    };
    let (value, bits) = match read {
        Read::Value(read) => read,
        Read::Rejected => return Read::Rejected,
        Read::Unread => return Read::Unread,
    };
    let address = Address { v6, bits, value };
    if bits > max_bits(&address) {
        return Read::Rejected;
    }
    if cidr && value & ones(max_bits(&address) - bits) != 0 {
        return Read::Rejected;
    }
    Read::Value(address)
}

/// The mask length after `/` at `i`, digits to the end of the text, as the IPv4 readers take it: `None` where the text goes on, a length past `limit` raising too; more than 9 digits after its leading zeros are left unread, as C's int may wrap.
fn ipv4_bits(src: &[u8], mut i: usize, limit: u32) -> Read<u32> {
    let mut bits: u32 = 0;
    let mut digits = 0;
    let mut ch = at(src, i);
    i += 1;
    loop {
        if bits != 0 || ch != b'0' {
            digits += 1;
            if digits > MASK_DIGITS {
                return Read::Unread;
            }
        }
        bits = bits * 10 + u32::from(ch - b'0');
        ch = at(src, i);
        i += 1;
        if !ch.is_ascii_digit() {
            break;
        }
    }
    if ch != 0 || bits > limit {
        return Read::Rejected;
    }
    Read::Value(bits)
}

/// inet_net_pton_ipv4: dotted decimal octets, an optional trailing dot, then `/bits`; without bits all four octets.
fn ipv4_net_pton(src: &[u8]) -> Read<(u128, u32)> {
    let mut dst: Vec<u8> = Vec::new();
    let mut i = 0;
    let mut ch;
    loop {
        ch = at(src, i);
        i += 1;
        if !ch.is_ascii_digit() {
            break;
        }
        let mut tmp: u32 = 0;
        loop {
            tmp = tmp * 10 + u32::from(ch - b'0');
            if tmp > OCTET_MAX {
                return Read::Rejected;
            }
            ch = at(src, i);
            i += 1;
            if !ch.is_ascii_digit() {
                break;
            }
        }
        if dst.len() == IPV4_OCTETS {
            return Read::Rejected;
        }
        dst.push(tmp as u8);
        if ch == 0 || ch == b'/' {
            break;
        }
        if ch != b'.' {
            return Read::Rejected;
        }
    }
    let mut bits = None;
    if ch == b'/' && at(src, i).is_ascii_digit() && !dst.is_empty() {
        match ipv4_bits(src, i, IPV4_BITS) {
            Read::Value(read) => bits = Some(read),
            Read::Rejected => return Read::Rejected,
            Read::Unread => return Read::Unread,
        }
        ch = 0;
    }
    if ch != 0 || dst.is_empty() {
        return Read::Rejected;
    }
    let bits = match bits {
        Some(bits) => bits,
        None if dst.len() == IPV4_OCTETS => IPV4_BITS,
        None => return Read::Rejected,
    };
    if bits / 8 > dst.len() as u32 {
        return Read::Rejected;
    }
    Read::Value((octets_value(&dst), bits))
}

/// inet_cidr_pton_ipv4: hexadecimal after `0x` or dotted decimal octets, then `/bits`; without bits the address's class, widened to the octets written.
fn ipv4_cidr_pton(src: &[u8]) -> Read<(u128, u32)> {
    let mut dst: Vec<u8> = Vec::new();
    let mut ch = at(src, 0);
    let mut i = 1;
    if ch == b'0' && matches!(at(src, 1), b'x' | b'X') && at(src, 2).is_ascii_hexdigit() {
        i = 2;
        let (mut dirty, mut tmp) = (0, 0u32);
        loop {
            ch = at(src, i);
            i += 1;
            if !ch.is_ascii_hexdigit() {
                break;
            }
            let n = hex_value(ch);
            tmp = if dirty == 0 { n } else { (tmp << 4) | n };
            dirty += 1;
            if dirty == BYTE_DIGITS {
                if dst.len() == IPV4_OCTETS {
                    return Read::Rejected;
                }
                dst.push(tmp as u8);
                dirty = 0;
            }
        }
        if dirty != 0 {
            if dst.len() == IPV4_OCTETS {
                return Read::Rejected;
            }
            dst.push((tmp << 4) as u8);
        }
    } else if ch.is_ascii_digit() {
        loop {
            let mut tmp: u32 = 0;
            loop {
                tmp = tmp * 10 + u32::from(ch - b'0');
                if tmp > OCTET_MAX {
                    return Read::Rejected;
                }
                ch = at(src, i);
                i += 1;
                if !ch.is_ascii_digit() {
                    break;
                }
            }
            if dst.len() == IPV4_OCTETS {
                return Read::Rejected;
            }
            dst.push(tmp as u8);
            if ch == 0 || ch == b'/' {
                break;
            }
            if ch != b'.' {
                return Read::Rejected;
            }
            ch = at(src, i);
            i += 1;
            if !ch.is_ascii_digit() {
                return Read::Rejected;
            }
        }
    } else {
        return Read::Rejected;
    }
    let mut bits = None;
    if ch == b'/' && at(src, i).is_ascii_digit() && !dst.is_empty() {
        match ipv4_bits(src, i, IPV4_BITS) {
            Read::Value(read) => bits = Some(read),
            Read::Rejected => return Read::Rejected,
            Read::Unread => return Read::Unread,
        }
        ch = 0;
    }
    if ch != 0 || dst.is_empty() {
        return Read::Rejected;
    }
    let written = dst.len() as u32 * 8;
    let bits = bits.unwrap_or_else(|| {
        let class = match dst[0] {
            240.. => 32,
            224.. => 8,
            192.. => 24,
            128.. => 16,
            _ => 8,
        };
        match class.max(written) {
            8 if dst[0] == MULTICAST_OCTET => 4,
            bits => bits,
        }
    });
    Read::Value((octets_value(&dst), bits))
}

/// The IPv4 address whose leading octets are `octets`, the rest zero.
fn octets_value(octets: &[u8]) -> u128 {
    let mut bytes = [0u8; 4];
    bytes[..octets.len()].copy_from_slice(octets);
    u128::from(u32::from_be_bytes(bytes))
}

/// getbits: a mask length of 0 to 128 without leading zeros, to the end of the text.
fn ipv6_bits(src: &[u8]) -> Option<u32> {
    let mut value: u32 = 0;
    for (n, ch) in src.iter().take_while(|ch| **ch != 0).enumerate() {
        if !ch.is_ascii_digit() || (n != 0 && value == 0) {
            return None;
        }
        value = value * 10 + u32::from(ch - b'0');
        if value > IPV6_BITS {
            return None;
        }
    }
    (!src.is_empty()).then_some(value)
}

/// getv4: the dotted decimal IPv4 address ending an IPv6 one, octets without leading zeros, and any `/bits` after it.
fn ipv6_tail_v4(src: &[u8]) -> Option<([u8; IPV4_OCTETS], Option<u32>)> {
    let (mut value, mut digits, mut written) = (0u32, 0, 0);
    let mut octets: [u8; IPV4_OCTETS] = [0; IPV4_OCTETS];
    for (i, ch) in src.iter().enumerate() {
        match ch {
            b'0'..=b'9' => {
                if digits != 0 && value == 0 {
                    return None;
                }
                digits += 1;
                value = value * 10 + u32::from(ch - b'0');
                if value > OCTET_MAX {
                    return None;
                }
            }
            b'.' | b'/' => {
                if written >= IPV4_OCTETS {
                    return None;
                }
                octets[written] = value as u8;
                written += 1;
                if *ch == b'/' {
                    return ipv6_bits(&src[i + 1..]).map(|bits| (octets, Some(bits)));
                }
                (value, digits) = (0, 0);
            }
            _ => return None,
        }
    }
    if digits == 0 || written >= IPV4_OCTETS {
        return None;
    }
    octets[written] = value as u8;
    Some((octets, None))
}

/// inet_cidr_pton_ipv6: groups of up to four hexadecimal digits, at most one `::`, an optional dotted IPv4 tail, then `/bits`.
fn ipv6_pton(src: &[u8]) -> Read<(u128, u32)> {
    let mut tmp = [0u8; 16];
    let mut tp = 0usize;
    let mut colonp: Option<usize> = None;
    let mut i = 0;
    if at(src, 0) == b':' {
        if at(src, 1) != b':' {
            return Read::Rejected;
        }
        i = 1;
    }
    let mut curtok = i;
    let (mut saw_xdigit, mut val, mut digits) = (false, 0u32, 0);
    let mut bits: Option<u32> = None;
    loop {
        let ch = at(src, i);
        i += 1;
        if ch == 0 {
            break;
        }
        if ch.is_ascii_hexdigit() {
            val = (val << 4) | hex_value(ch);
            digits += 1;
            if digits > GROUP_DIGITS {
                return Read::Rejected;
            }
            saw_xdigit = true;
            continue;
        }
        if ch == b':' {
            curtok = i;
            if !saw_xdigit {
                if colonp.is_some() {
                    return Read::Rejected;
                }
                colonp = Some(tp);
                continue;
            }
            if at(src, i) == 0 || tp + GROUP_BYTES > IPV6_BYTES {
                return Read::Rejected;
            }
            tmp[tp] = (val >> 8) as u8;
            tmp[tp + 1] = val as u8;
            tp += 2;
            (saw_xdigit, digits, val) = (false, 0, 0);
            continue;
        }
        if ch == b'.'
            && tp + IPV4_OCTETS <= IPV6_BYTES
            && let Some((octets, read)) = ipv6_tail_v4(&src[curtok..])
        {
            tmp[tp..tp + IPV4_OCTETS].copy_from_slice(&octets);
            bits = read;
            tp += IPV4_OCTETS;
            saw_xdigit = false;
            break;
        }
        if ch == b'/'
            && let Some(read) = ipv6_bits(&src[i..])
        {
            bits = Some(read);
            break;
        }
        return Read::Rejected;
    }
    if saw_xdigit {
        if tp + GROUP_BYTES > IPV6_BYTES {
            return Read::Rejected;
        }
        tmp[tp] = (val >> 8) as u8;
        tmp[tp + 1] = val as u8;
        tp += 2;
    }
    if let Some(colon) = colonp {
        let n = tp - colon;
        if tp == IPV6_BYTES {
            return Read::Rejected;
        }
        for k in 1..=n {
            tmp[IPV6_BYTES - k] = tmp[colon + n - k];
            tmp[colon + n - k] = 0;
        }
        tp = IPV6_BYTES;
    }
    if tp != IPV6_BYTES {
        return Read::Rejected;
    }
    Read::Value((u128::from_be_bytes(tmp), bits.unwrap_or(IPV6_BITS)))
}

/// macaddr_in in its plainest forms: six bytes of two hexadecimal digits each, separated by colons or hyphens, as two groups of three, three of two, or none; other text with a hexadecimal digit is left unread, as sscanf reads more forms.
fn read_mac(value: &str) -> Read<u64> {
    let digits: String = value.chars().filter(char::is_ascii_hexdigit).collect();
    let shaped = |groups: &[usize], separators: &[char]| {
        let mut rest = value;
        for (at, width) in groups.iter().enumerate() {
            if at > 0 {
                let Some(stripped) = rest.strip_prefix(separators) else {
                    return false;
                };
                rest = stripped;
            }
            let (group, after) = rest.split_at(rest.len().min(*width));
            if group.len() != *width || !group.chars().all(|c| c.is_ascii_hexdigit()) {
                return false;
            }
            rest = after;
        }
        rest.is_empty()
    };
    let colons = value.contains(':');
    let plain = shaped(&[2; 6], &[if colons { ':' } else { '-' }])
        || shaped(&[6, 6], &[':', '-'])
        || shaped(&[4, 4, 4], &['.'])
        || shaped(&[4, 4, 4], &['-'])
        || shaped(&[12], &[]);
    match (plain, digits.is_empty()) {
        (true, _) => u64::from_str_radix(&digits, 16).map_or(Read::Unread, Read::Value),
        (false, _) if colon_groups_not_six(value) => Read::Rejected,
        (false, true) => Read::Rejected,
        (false, false) => Read::Unread,
    }
}

/// Whether `value` is colon-separated groups of one or two hexadecimal digits, other than six of them, which no format of macaddr_in reads to six values.
fn colon_groups_not_six(value: &str) -> bool {
    let groups: Vec<&str> = value.split(':').collect();
    groups.len() != MAC_BYTES && groups.iter().all(|group| hex_group(group))
}

/// Whether `group` is one or two hexadecimal digits.
fn hex_group(group: &str) -> bool {
    !group.is_empty()
        && group.len() <= BYTE_DIGITS as usize
        && group.bytes().all(|ch| ch.is_ascii_hexdigit())
}

/// macaddr8_in: leading spaces, then six or eight bytes of two hexadecimal digits, one separator kind after any of them, then spaces or one last character; six bytes take FF:FE between the third and fourth.
fn read_mac8(src: &[u8]) -> Read<u64> {
    let mut i = 0;
    while c_space(at(src, i)) {
        i += 1;
    }
    let (mut bytes, mut spacer): (Vec<u8>, u8) = (Vec::new(), 0);
    while at(src, i) != 0 && at(src, i + 1) != 0 {
        if bytes.len() == MAC8_BYTES {
            return Read::Rejected;
        }
        let (high, low) = (at(src, i), at(src, i + 1));
        if !high.is_ascii_hexdigit() || !low.is_ascii_hexdigit() {
            return Read::Rejected;
        }
        bytes.push((hex_value(high) * 16 + hex_value(low)) as u8);
        i += 2;
        if matches!(at(src, i), b':' | b'-' | b'.') {
            if spacer == 0 {
                spacer = at(src, i);
            } else if spacer != at(src, i) {
                return Read::Rejected;
            }
            i += 1;
        }
        if matches!(bytes.len(), 6 | 8) && c_space(at(src, i)) {
            while c_space(at(src, i)) {
                i += 1;
            }
            if at(src, i) != 0 {
                return Read::Rejected;
            }
        }
    }
    let bytes = match bytes.len() {
        6 => [
            bytes[0], bytes[1], bytes[2], 0xFF, 0xFE, bytes[3], bytes[4], bytes[5],
        ],
        8 => [
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ],
        _ => return Read::Rejected,
    };
    Read::Value(u64::from_be_bytes(bytes))
}

/// C's `isspace`: a space, tab, newline, vertical tab, form feed or carriage return.
fn c_space(ch: u8) -> bool {
    matches!(ch, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}
