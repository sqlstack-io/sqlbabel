//! Hashes of byte strings: HMAC, CRC32, and Spark's Murmur3 and xxHash64 of a value's bytes, each written out in DuckDB integer arithmetic.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::arrays::captured;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    BIGINT_SIGN, CRC32_ALL_ONES, CRC32_POLYNOMIAL, HASH_SEED, HMAC_BLOCK, HMAC_EMPTY_KEY_ERROR,
    HMAC_PADS, INT_SIGN, LAMBDA_ACCUMULATORS, LAMBDA_ELEMENT, LAMBDA_HASHED, LAMBDA_INDEX,
    LAMBDA_TOTAL, MURMUR3_BLOCK, MURMUR3_FINISH, SIGN_EXTENSION, XXHASH64_PRIMES,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The rewrite of the hash function `name`, `None` when none handles it.
pub(crate) fn digest_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "HMAC" => hmac,
        "CRC32" => crc32,
        "HASH" => murmur3,
        "XXHASH64" => xxhash64,
        _ => return None,
    };
    Some(rewrite)
}

/// `HMAC(key, message)` of byte strings, a string read as its UTF-8 bytes: HMAC-SHA256, its key padded to the block and XORed byte by byte, raising for an empty key.
fn hmac(values: &[Emitted]) -> Option<Emitted> {
    let [key, message] = values else { return None };
    if held(&key.sql) {
        return None;
    }
    let (key, message) = (octets(key)?, octets(message)?);
    let (k, block, slot) = (&key, HMAC_BLOCK, LAMBDA_INDEX);
    let hex_width = 2 * u16::from(block);
    let padded = format!(
        "rpad(hex(CASE WHEN octet_length({k}) > {block} THEN unhex(sha256({k})) ELSE {k} END), {hex_width}, '0')"
    );
    let pad = |byte: u8| {
        format!(
            "unhex(array_to_string(list_transform(range({block}), lambda {slot}: printf('%02X', \
             xor(CAST('0x' || substr({padded}, CAST(2 * {slot} + 1 AS INTEGER), 2) AS INTEGER), {byte}))), ''))"
        )
    };
    let (inner, outer) = HMAC_PADS;
    let inner = format!("sha256({} || {message})", pad(inner));
    Some(typed(
        format!(
            "CASE WHEN octet_length({k}) = 0 THEN error('{ARGUMENT_REJECTED}: {HMAC_EMPTY_KEY_ERROR}') \
             ELSE unhex(sha256({} || unhex({inner}))) END",
            pad(outer)
        ),
        DatabricksType::Binary,
    ))
}

/// `CRC32` of a byte string, or of a string's UTF-8 bytes, as BIGINT: the reflected polynomial applied bit by bit, from and to all ones.
fn crc32(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    octets(value)?;
    let (total, element, hashed, slot) =
        (LAMBDA_TOTAL, LAMBDA_ELEMENT, LAMBDA_HASHED, LAMBDA_INDEX);
    let bits = format!(
        "list_reduce(range(8), lambda {hashed}, {slot}: xor({hashed} >> 1, ({hashed} & 1) * {CRC32_POLYNOMIAL}), \
         xor({total}, {element}))"
    );
    Some(typed(
        format!(
            "CAST(xor(list_reduce({}, lambda {total}, {element}: {bits}, CAST({CRC32_ALL_ONES} AS UBIGINT)), {CRC32_ALL_ONES}) AS BIGINT)",
            bytes(value)?
        ),
        DatabricksType::BigInt,
    ))
}

/// `HASH(...)` as INT: Spark's Murmur3_x86_32 of each argument's bytes, each hash the seed of the next and a NULL passing it on; Spark reads each byte past the last whole word as a signed word of its own.
fn murmur3(values: &[Emitted]) -> Option<Emitted> {
    let (c1, c2, mix, f1, f2) = (
        MURMUR3_BLOCK.0,
        MURMUR3_BLOCK.1,
        MURMUR3_BLOCK.2,
        MURMUR3_FINISH.0,
        MURMUR3_FINISH.1,
    );
    let (element, hashed, slot) = (LAMBDA_ELEMENT, LAMBDA_HASHED, LAMBDA_INDEX);
    let step = |word: &str| {
        let k = wrap32(&format!(
            "{} * {c2}",
            rotate32(&wrap32(&format!("({word}) * {c1}")), 15)
        ));
        wrap32(&format!(
            "{} * 5 + {mix}",
            rotate32(&format!("xor({hashed}, {k})"), 13)
        ))
    };
    let word = (0..4)
        .map(|byte| format!("({element}[4 * {slot} + {}] << {})", byte + 1, 8 * byte))
        .collect::<Vec<_>>()
        .join(" | ");
    let tail_byte = format!(
        "(CASE WHEN {element}[{slot} + 1] >= 128 THEN {element}[{slot} + 1] + {SIGN_EXTENSION} ELSE {element}[{slot} + 1] END)"
    );
    let blocks = format!(
        "list_reduce(range(len({element}) // 4), lambda {hashed}, {slot}: {}, {LAMBDA_TOTAL})",
        step(&word)
    );
    let tail = format!(
        "list_reduce(range(len({element}) // 4 * 4, len({element})), lambda {hashed}, {slot}: {}, {blocks})",
        step(&tail_byte)
    );
    let finished = format!(
        "list_reduce([0, 1, 2], lambda {hashed}, {slot}: CASE {slot} \
         WHEN 0 THEN {} WHEN 1 THEN {} ELSE xor({hashed}, {hashed} >> 16) END, \
         xor({tail}, CAST(len({element}) AS UBIGINT)))",
        wrap32(&format!("xor({hashed}, {hashed} >> 16) * {f1}")),
        wrap32(&format!("xor({hashed}, {hashed} >> 13) * {f2}")),
    );
    let folded = chained(values, &finished, &format!("CAST({HASH_SEED} AS UBIGINT)"))?;
    Some(typed(
        format!(
            "CAST(CAST(xor({folded}, CAST({INT_SIGN} AS UBIGINT)) AS BIGINT) - {INT_SIGN} AS INTEGER)"
        ),
        DatabricksType::Int,
    ))
}

/// `XXHASH64(...)` as BIGINT: xxHash64 of each argument's bytes, each hash the seed of the next and a NULL passing it on.
fn xxhash64(values: &[Emitted]) -> Option<Emitted> {
    let [p1, p2, p3, p4, p5] = XXHASH64_PRIMES;
    let (total, element, hashed, slot, accumulators) = (
        LAMBDA_TOTAL,
        LAMBDA_ELEMENT,
        LAMBDA_HASHED,
        LAMBDA_INDEX,
        LAMBDA_ACCUMULATORS,
    );
    let round = |accumulated: &str, input_word: &str| {
        wrap64(&format!(
            "{} * {p1}",
            rotate64(
                &wrap64(&format!(
                    "{} + {}",
                    wide(accumulated),
                    wrap64(&format!("{} * {p2}", wide(input_word)))
                )),
                31
            )
        ))
    };
    let input_word = |offset: &str| {
        (0..8)
            .map(|byte| {
                format!(
                    "({} << {})",
                    wide(&format!("{element}[{offset} + {}]", byte + 1)),
                    8 * byte
                )
            })
            .collect::<Vec<_>>()
            .join(" | ")
    };
    let word = |offset: &str| {
        (0..4)
            .map(|byte| {
                format!(
                    "({} << {})",
                    wide(&format!("{element}[{offset} + {}]", byte + 1)),
                    8 * byte
                )
            })
            .collect::<Vec<_>>()
            .join(" | ")
    };
    let seed = wide(total);
    let start_accumulators = format!(
        "[{}, {}, {seed}, {}]",
        wrap64(&format!("{seed} + {p1} + {p2}")),
        wrap64(&format!("{seed} + {p2}")),
        wrap64(&format!("{seed} + {}", (1u128 << 64) - u128::from(p1))),
    );
    let stripes = format!(
        "list_reduce(range(len({element}) // 32), lambda {accumulators}, {slot}: list_transform(range(4), lambda {hashed}: {}), {start_accumulators})",
        round(
            &format!("{accumulators}[{hashed} + 1]"),
            &input_word(&format!("32 * {slot} + 8 * {hashed}"))
        )
    );
    let converged = wrap64(
        &[1, 7, 12, 18]
            .iter()
            .enumerate()
            .map(|(index, bits)| rotate64(&format!("{accumulators}[{}]", index + 1), *bits))
            .collect::<Vec<_>>()
            .join(" + "),
    );
    let merged = format!(
        "list_reduce({accumulators}, lambda {hashed}, {slot}: {}, {converged})",
        wrap64(&format!(
            "{} + {p4}",
            wrap64(&format!("{} * {p1}", xor64(hashed, &round("0", slot))))
        ))
    );
    let start = format!(
        "CASE WHEN len({element}) >= 32 THEN list_transform([{stripes}], lambda {accumulators}: {merged})[1] ELSE {} END",
        wrap64(&format!("{seed} + {p5}"))
    );
    let start = wrap64(&format!(
        "{} + {}",
        wide(&start),
        wide(&format!("len({element})"))
    ));
    let words = format!(
        "list_reduce(range(len({element}) // 32 * 4, len({element}) // 8), lambda {hashed}, {slot}: {}, {start})",
        wrap64(&format!(
            "{} + {p4}",
            wrap64(&format!(
                "{} * {p1}",
                rotate64(
                    &xor64(hashed, &round("0", &input_word(&format!("8 * {slot}")))),
                    27
                )
            ))
        ))
    );
    let half = format!(
        "list_reduce(range(len({element}) // 8 * 2, len({element}) // 4), lambda {hashed}, {slot}: {}, {words})",
        wrap64(&format!(
            "{} + {p3}",
            wrap64(&format!(
                "{} * {p2}",
                rotate64(
                    &xor64(
                        hashed,
                        &wrap64(&format!("({}) * {p1}", word(&format!("4 * {slot}"))))
                    ),
                    23
                )
            ))
        ))
    );
    let tail = format!(
        "list_reduce(range(len({element}) // 4 * 4, len({element})), lambda {hashed}, {slot}: {}, {half})",
        wrap64(&format!(
            "{} * {p1}",
            rotate64(
                &xor64(
                    hashed,
                    &wrap64(&format!(
                        "{} * {p5}",
                        wide(&format!("{element}[{slot} + 1]"))
                    ))
                ),
                11
            )
        ))
    );
    let finished = format!(
        "list_reduce([33, 29, 32], lambda {hashed}, {slot}: CASE {slot} WHEN 33 THEN {} WHEN 29 THEN {} ELSE {} END, {tail})",
        wrap64(&format!(
            "{} * {p2}",
            xor64(hashed, &format!("{hashed} >> 33"))
        )),
        wrap64(&format!(
            "{} * {p3}",
            xor64(hashed, &format!("{hashed} >> 29"))
        )),
        xor64(hashed, &format!("{hashed} >> 32")),
    );
    let folded = chained(values, &finished, &wide(&HASH_SEED.to_string()))?;
    Some(typed(
        format!(
            "CAST(CAST(xor({folded}, {}) AS HUGEINT) - {BIGINT_SIGN} AS BIGINT)",
            wide(&BIGINT_SIGN.to_string())
        ),
        DatabricksType::BigInt,
    ))
}

/// `finished`, one argument's hash of `element` seeded with `total`, folded over every argument's bytes from `seed`.
fn chained(values: &[Emitted], finished: &str, seed: &str) -> Option<String> {
    if values.is_empty() {
        return None;
    }
    let lists = values
        .iter()
        .map(bytes)
        .collect::<Option<Vec<_>>>()?
        .join(", ");
    Some(format!(
        "list_reduce([{lists}], lambda {LAMBDA_TOTAL}, {LAMBDA_ELEMENT}: CASE WHEN {LAMBDA_ELEMENT} IS NULL \
         THEN {LAMBDA_TOTAL} ELSE {finished} END, {seed})"
    ))
}

/// The bytes Spark hashes for `value` as a list of UBIGINT, NULL for NULL: an INT's four and a BIGINT's eight little-endian bytes, a string's UTF-8 bytes or a byte string's own.
fn bytes(value: &Emitted) -> Option<String> {
    if held(&value.sql) {
        return None;
    }
    let (sql, slot) = (&value.sql, LAMBDA_INDEX);
    let integer = |width: u8, wide_type: &str, mask: u128| {
        format!(
            "CASE WHEN {sql} IS NOT NULL THEN list_transform(range({width}), lambda {slot}: \
             CAST(((CAST({sql} AS {wide_type}) & {mask}) >> (8 * {slot})) & 255 AS UBIGINT)) END"
        )
    };
    let hexed = |blob: String| {
        format!(
            "list_transform(regexp_extract_all(hex({blob}), '..'), lambda {slot}: CAST(CAST('0x' || {slot} AS INTEGER) AS UBIGINT))"
        )
    };
    Some(match value.data_type {
        DatabricksType::Int => integer(4, "BIGINT", u128::from(u32::MAX)),
        DatabricksType::BigInt => integer(8, "HUGEINT", u128::from(u64::MAX)),
        DatabricksType::String => hexed(format!("encode({sql})")),
        DatabricksType::Binary => hexed(sql.clone()),
        _ => return None,
    })
}

/// A byte string, or a string as the UTF-8 bytes Databricks casts it to; `None` for any other type.
fn octets(value: &Emitted) -> Option<String> {
    match value.data_type {
        DatabricksType::Binary => Some(value.sql.clone()),
        DatabricksType::String => Some(format!("encode({})", value.sql)),
        _ => None,
    }
}

/// Whether `sql` may name a parameter of the lambdas these hashes wrap it in.
fn held(sql: &str) -> bool {
    let lowered = sql.to_lowercase();
    captured(sql)
        || [LAMBDA_HASHED, LAMBDA_ACCUMULATORS]
            .iter()
            .any(|name| lowered.contains(name))
}

/// `sql` modulo 2^32.
fn wrap32(sql: &str) -> String {
    format!("(({sql}) % 4294967296)")
}

/// `sql`, below 2^32, rotated left by `bits` within 32 bits.
fn rotate32(sql: &str, bits: u8) -> String {
    format!(
        "((({sql}) << {bits}) % 4294967296 | (({sql}) >> {}))",
        32 - bits
    )
}

/// `sql` as UHUGEINT, wide enough for the product of two 64-bit words.
fn wide(sql: &str) -> String {
    format!("CAST({sql} AS UHUGEINT)")
}

/// `sql` modulo 2^64.
fn wrap64(sql: &str) -> String {
    format!("(({sql}) % 18446744073709551616)")
}

/// `sql`, below 2^64, rotated left by `bits` within 64 bits.
fn rotate64(sql: &str, bits: u8) -> String {
    let value = wide(sql);
    format!(
        "(({value} << {bits}) % 18446744073709551616 | ({value} >> {}))",
        64 - bits
    )
}

/// The XOR of two values below 2^64, both as UHUGEINT.
fn xor64(left: &str, right: &str) -> String {
    format!("xor({}, {})", wide(left), wide(right))
}
