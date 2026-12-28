"""Report each route from exact reader and writer inputs and immutable observations."""

import json
import re
import tomllib
from collections import Counter
from collections.abc import Iterator
from decimal import Decimal
from functools import cache
from pathlib import Path

import duckdb

from scripts.compatibility._helpers.inputs import (
    catalogue_proofs,
    metric_proofs,
    pinned_snapshot,
    proven_steps,
    step_blocks,
)
from scripts.compatibility._helpers.receipts import (
    backfill,
    control_receipt,
    digest,
    fingerprint,
    frozen_target,
    observations,
    observed_rows,
    payload,
    replay_controls,
    route_controls,
    source_context,
    supplements,
)
from scripts.compatibility._helpers.route_forms import (
    catalogue_step,
    metric_steps,
    route_forms,
    scripted,
    uncovered_cast,
)
from scripts.compatibility._helpers.route_history import form_diff, history_diff, obligation_diff
from scripts.compatibility._helpers.route_rows import (
    branches,
    call,
    cell_output_site,
    closed_sites,
    closing,
    compare_rows,
    effect_key,
    effect_receipts,
    masked,
    raised_message,
    replay_connection,
    replay_effect,
)
from scripts.compatibility._helpers.writers import (
    attach_supplements,
    metric_read,
    reader_follows_input,
    reader_rows,
    require_metric_variation,
    route_sample,
    setup_link,
    setup_programs,
    writer_link,
)
from scripts.compatibility.constants import (
    ADDRESS_ARMS,
    ADDRESS_BINDING,
    ADDRESS_CASE,
    ADDRESS_GROUPS,
    ADDRESS_HEAD,
    ADDRESS_ITEM,
    ADDRESS_PREFIX,
    ADDRESS_PRINTABLE,
    ADDRESS_RAISE,
    ADDRESS_ROW,
    ADDRESS_ROWS,
    ADDRESS_SIX,
    ADDRESS_TEXT,
    ALLOW,
    ALLOW_OPTION,
    ALLOWED,
    ARRAY,
    BIGQUERY,
    CANDIDATE,
    CASE_MAPPING,
    CHECK_JSON_SITE,
    CLICKHOUSE,
    CLOCK,
    CLOSED_SETUP,
    CLOSED_TEXT_ELSE,
    CURRENT_TIME,
    DATABRICKS,
    DIRECT_ONLY,
    EFFECT,
    EMPTY,
    FIRST_ITEM,
    FRACTIONAL_TYPE,
    FROZEN_JSON,
    FROZEN_NUMERIC_RANGE,
    FROZEN_PERCENTILE,
    FROZEN_SORT,
    INTEGER_MAP,
    IPV4,
    IPV6,
    JSON_INPUT,
    LAMBDA_ARITY,
    LIST_TRANSFORM,
    LOUD,
    MAP_BUILT,
    MAP_OUTPUT,
    MATCH,
    MATCHING_ERROR,
    NUMERIC_RESULT_PRECISION,
    PAIR_CONTROL,
    PAIR_NOTICES,
    POLICY_REPORT,
    PRECISION_ONLY,
    RAISED,
    REVIEWED_JSON,
    REVIEWED_NUMERIC_RANGE,
    REVIEWED_PERCENTILE,
    REVIEWED_SORT,
    ROUTE_PROFILES,
    ROWS,
    SHAPE_ONLY,
    SNOWFLAKE,
    SOURCE_CONTEXT,
    SQL_NULL,
    SQL_SELECT,
    STEP_CALL,
    STEP_GUARD,
    STEPPED_GUARDS,
    SUPPLEMENT,
    THROW_IF,
    UNPROVED,
    UTC,
    UTC_ASSUMPTION,
    UTC_PROFILE,
    WRAPPED_COLUMN,
    WRITER_BINARY,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from sqlbabel import _native


def _bound_read(*, row: Row, supplemental: Row | None) -> bool:
    if row["effect"] or row["baseline_statement"]["outcome"] != MATCH or not supplemental:
        return False
    result: Row = supplemental.get(SUPPLEMENT, {})
    return (
        result.get("target") == DATABRICKS
        and result.get("source") == row["hash"]
        and result.get(SOURCE_CONTEXT) == source_context(row)
    )


def _gap(
    *,
    row: Row,
    link: Row,
    previous: Row,
    supplemental: Row | None,
) -> str | None:
    if link["state"] != DIRECT_ONLY:
        return link["state"]
    if supplemental is not None:
        if supplemental["hash"] != row["hash"]:
            return "changed_source"
        if link["program"]["setup"]:
            return "context_review"
    elif link.get("supplements") or row["conversion"]["setup"]:
        return "supplement_review"
    elif (
        previous.get("sql") != link["program"]["sql"]
        or previous.get("setup") != link["program"]["setup"]
    ):
        return "historical_program_review"
    if (
        row["bindings"]
        or row["clock"]
        or (
            (
                (row["source_setup"] and not row["conversion"]["setup"])
                or (supplemental and SOURCE_CONTEXT in supplemental.get(SUPPLEMENT, {}))
            )
            and not _bound_read(row=row, supplemental=supplemental)
        )
        or link["program"]["setup"]
    ):
        return "context_review"
    return None


def _unchanged_rules(*, path: Path, frozen: bytes) -> Row:
    """Keep only unaffected uses of reviewed policy edits."""
    current: Row = tomllib.loads(path.read_text()).get("divergences", {})
    historical: Row = tomllib.loads(frozen.decode()).get("divergences", {})
    rules: Row = {k: rule for k, rule in current.items() if historical.get(k) == rule}
    for name, before, after, uses in (
        ("percentile_interpolation", FROZEN_PERCENTILE, REVIEWED_PERCENTILE, [["fn:MEDIAN"]]),
        ("array_sort_order", FROZEN_SORT, REVIEWED_SORT, [["fn:ARRAY_SORT"]]),
        (
            "numeric_range",
            FROZEN_NUMERIC_RANGE,
            REVIEWED_NUMERIC_RANGE,
            [
                ["fn:SUM"],
                ["fn:SUM", "node:div"],
                ["node:div"],
                ["node:div", "node:sub"],
                ["fn:VAR_SAMP"],
                ["fn:VARIANCE_POP"],
                ["fn:STDDEV_POP"],
                ["fn:STDDEV_SAMP"],
                ["fn:GREATEST_IGNORE_NULLS"],
                ["fn:LEAST_IGNORE_NULLS"],
                ["node:add"],
                ["node:gt", "node:gte", "node:lt", "node:lte", "node:neq"],
            ],
        ),
        (
            "json_fidelity",
            FROZEN_JSON,
            REVIEWED_JSON,
            [
                ["fn:PARSE_JSON"],
                ["node:cast"],
                ["fn:PARSE_JSON", "fn:TO_JSON"],
                ["fn:TO_VARIANT"],
                ["fn:TO_ARRAY"],
                ["fn:PARSE_JSON", "fn:TO_ARRAY"],
                ["fn:PARSE_JSON", "node:cast"],
                ["fn:ARRAY_APPEND", "fn:PARSE_JSON"],
                ["fn:ARRAY_UNION_AGG", "fn:PARSE_JSON"],
                ["fn:ARRAY_CONSTRUCT", "fn:PARSE_JSON"],
                ["fn:ARRAY_CONTAINS"],
                ["fn:ARRAY_CONTAINS", "node:cast"],
                ["fn:CHECK_JSON"],
            ],
        ),
    ):
        if (
            fingerprint(historical.get(name, {})) == before
            and fingerprint(current.get(name, {})) == after
        ):
            rules[name] = {**current[name], "verified_uses": uses}
    return rules


def _array_output_site(
    *, row: Row, program: Row, observed: str, raised: str | None = None
) -> str | None:
    """Replayed object-free output, or any whole-number map, never reaches the key-sort raise."""
    source: Row = row["conversion"]
    sql: str = source.get("sql", "")
    if observed == MATCHING_ERROR:
        return cell_output_site(sql) or _errored_site(row=row, program=program, raised=raised)
    if (
        observed != ROWS
        or not program.get("registered_setup")
        or program["registered_setup"] != source["setup"]
    ):
        return None
    return _wrapped_site(row)


def _shared_site(sql: str) -> tuple[str, list[str]] | None:
    """The one site every column of the output writer's REPLACE list carries, and the columns."""
    head: re.Match[str] | None = re.match(r"SELECT \* REPLACE \((.*?)\) FROM \(", sql)
    wrapped: list[tuple[str, str]] = re.findall(WRAPPED_COLUMN, head[1]) if head else []
    rebuilt: str = ", ".join(
        f'CAST(sqlbabel.variant_json_text_v2(\'#{site}\', "{name}") AS JSON) AS "{name}"'
        for site, name in wrapped
    )
    if not head or not wrapped or rebuilt != head[1]:
        return None
    site: str = wrapped[0][0]
    if any(other != site for other, _ in wrapped) or sql.count("#" + site) != len(wrapped):
        return None
    return site, [name for _, name in wrapped]


def _errored_site(*, row: Row, program: Row, raised: str | None) -> str | None:
    """A case that errors writes nothing, once Databricks raised the translation's own error."""
    sql: str = row["conversion"].get("sql", "")
    shared: tuple[str, list[str]] | None = _shared_site(sql)
    if (
        shared is None
        or raised is None
        or f"CAST('{raised}' AS INTEGER)" not in sql
        or not _raises(message=raised, program=program)
    ):
        return None
    return shared[0]


def _raises(*, message: str, program: Row) -> bool:
    """Whether a program raises `message` itself with the writer's error function."""
    sql: str = program.get("sql", "")
    if program.get("profile") == ROUTE_PROFILES[BIGQUERY]:
        literal: str = f"'{message}'"
        return sql.count(literal) == len(re.findall(rf"\bERROR\({re.escape(literal)}\)", sql)) > 0
    if program.get("profile") != ROUTE_PROFILES[CLICKHOUSE]:
        return f"RAISE_ERROR('{message}')" in sql
    text: str = message.replace("\\", "\\\\").replace("'", "\\'")
    return sql.count(f"'{text}'") == sql.count(f", '{text}')") > 0 and THROW_IF in sql


def _stepped_guards(*, row: Row, program: Row, target: str, proven: frozenset[str]) -> list[str]:
    """Guard tags a proven step's call passes and the program raises, covered by its proof."""
    sql: str = row["conversion"].get("step_sql", {}).get(target, "")
    tags: set[str] = set()
    for start in (match.start() for match in re.finditer(re.escape(STEP_CALL + "("), sql)):
        end: int = closing(text=sql, start=start + len(STEP_CALL))
        arguments: list[str] = call(expr=sql[start : end + 1], name=STEP_CALL) or []
        if not arguments or arguments[0].strip("'") not in proven:
            continue
        for argument in arguments[1:]:
            guard: re.Match[str] | None = re.fullmatch(STEP_GUARD, argument)
            if guard and _raises(message=argument[1:-1], program=program):
                tags.add(guard[1])
    return sorted(tags)


def _wrapped_site(row: Row) -> str | None:
    """The output writer's site, shared by every column it wraps, each an array or integer map."""
    sql: str = row["conversion"].get("sql", "")
    shared: tuple[str, list[str]] | None = _shared_site(sql)
    if shared is None:
        return None
    integer_map: bool = (
        MAP_BUILT in sql
        and sql.count(" AS MAP(") == sql.count(INTEGER_MAP)
        and not re.search(FRACTIONAL_TYPE, sql)
    )
    for name in shared[1]:
        columns: list[str] = [
            c["type_name"] for c in row["expected"]["columns"] if c["name"] == name
        ]
        if len(columns) != 1 or columns[0] not in (ARRAY, MAP_OUTPUT):
            return None
        if columns[0] == MAP_OUTPUT and not integer_map:
            return None
    return shared[0]


def address_sites(sql: str) -> set[str]:
    """IP prefix and address raises whose conditions are false for every row the formula reads."""
    proved: Counter[str] = Counter()
    rows: list[dict[str, str | int | None]] | None = _fixture(sql)
    for head in re.finditer(re.escape(ADDRESS_HEAD), sql):
        end: int = closing(text=sql, start=head.start() + len(LIST_TRANSFORM))
        proved.update(_formula_sites(expr=sql[head.start() : end + 1], rows=rows))
    return {tag for tag, count in proved.items() if sql.count("#" + tag) == count}


def checked_json_sites(*, sql: str, target: str) -> set[str]:
    """CHECK_JSON read raises the replay rules out on a column the writer maps text by text."""
    if not sql.startswith(JSON_INPUT) or CLOSED_TEXT_ELSE not in target:
        return set()
    proved: Counter[str] = Counter()
    for site in re.finditer(CHECK_JSON_SITE, sql):
        proved.update(tag for tag in site.groups() if tag)
    return {tag for tag, count in proved.items() if sql.count("#" + tag) == count}


def _formula_sites(*, expr: str, rows: list[dict[str, str | int | None]] | None) -> list[str]:
    outer: list[str] | None = call(expr=expr, name=LIST_TRANSFORM)
    if not outer or len(outer) != LAMBDA_ARITY or expr.count(ADDRESS_BINDING) != 1:
        return []
    bound: re.Match[str] | None = re.fullmatch(ADDRESS_ROW, outer[0])
    inner: str = outer[1].removeprefix(ADDRESS_BINDING)
    each: list[str] | None = call(expr=inner.removesuffix(FIRST_ITEM), name=LIST_TRANSFORM)
    if not bound or not inner.endswith(FIRST_ITEM) or not each or each[0] != ADDRESS_ITEM:
        return []
    case: str = each[1].removeprefix(ADDRESS_TEXT)
    head: re.Match[str] | None = re.match(ADDRESS_CASE, case)
    chosen: list[str] | None = branches(case)
    if not head or not chosen or len(chosen) != ADDRESS_ARMS or chosen[0] != SQL_NULL:
        return []
    six: re.Match[str] | None = re.fullmatch(ADDRESS_SIX, chosen[2], re.DOTALL)
    decided: list[str] | None = branches(six["case"]) if six else None
    families: list[tuple[int, int]] | None = (
        _families(bound=bound, rows=rows, patterns=(head[1], six[1], six[3], six[4]))
        if six
        else None
    )
    if not decided or len(decided) != LAMBDA_ARITY or families is None:
        return []
    proved: list[str] = _prefix_sites(text=chosen[1], family=IPV4, families=families)
    proved.extend(_prefix_sites(text=decided[0], family=IPV6, families=families))
    raised: re.Match[str] | None = re.fullmatch(ADDRESS_RAISE, decided[1])
    if raised and all(family for family, _ in families):
        proved.append(raised[1])
    return proved


def _prefix_sites(*, text: str, family: int, families: list[tuple[int, int]]) -> list[str]:
    """Prefix raises in one family's branch whose bound holds every prefix that reaches it."""
    widest: int = max([prefix for kind, prefix in families if kind == family], default=0)
    lowest: int = min([prefix for kind, prefix in families if kind == family], default=0)
    return [
        site[2]
        for site in re.finditer(ADDRESS_PREFIX, text)
        if lowest >= 0 and widest <= int(site[1])
    ]


def _families(
    *,
    bound: re.Match[str],
    rows: list[dict[str, str | int | None]] | None,
    patterns: tuple[str, ...],
) -> list[tuple[int, int]] | None:
    """The family and prefix of each row that passes the NULL check; 0 for invalid text."""
    literal, text_column, number, number_column = bound.groups()
    if rows is None and (text_column or number_column):
        return None
    out: list[tuple[int, int]] = []
    for row in rows if rows is not None else [{}]:
        if (text_column and text_column not in row) or (number_column and number_column not in row):
            return None
        text: str | int | None = row[text_column] if text_column else literal.replace("''", "'")
        prefix: str | int | None = row[number_column] if number_column else int(number)
        if text is None or prefix is None:
            continue
        if not isinstance(text, str) or not isinstance(prefix, int):
            return None
        if not re.fullmatch(ADDRESS_PRINTABLE, text):
            return None
        out.append((_family(text=text.lower(), patterns=patterns), prefix))
    return out


def _family(*, text: str, patterns: tuple[str, ...]) -> int:
    four, mapped, full, short = patterns
    if re.fullmatch(four, text):
        return IPV4
    spelled: str = re.sub(":" + mapped + r"\Z", ":0:0", text, count=1)
    if re.fullmatch(full, spelled) or (
        re.fullmatch(short, spelled) and len(re.findall("[0-9a-f]+", spelled)) < ADDRESS_GROUPS
    ):
        return IPV6
    return 0


def _fixture(sql: str) -> list[dict[str, str | int | None]] | None:
    """The literal cells of each `INPUT` row by column, or None when any cell is computed."""
    if not sql.startswith(JSON_INPUT):
        return None
    body: str = sql[len(JSON_INPUT) : closing(text=sql, start=len(JSON_INPUT) - 1)]
    blanked: str = masked(body)
    cuts: list[int] = [m.start() for m in re.finditer(ADDRESS_ROWS, blanked)]
    parts: list[str] = [
        body[a:b].removeprefix(ADDRESS_ROWS).removeprefix(SQL_SELECT + " ")
        for a, b in zip([0, *cuts], [*cuts, len(body)], strict=True)
    ]
    cells: list[list[str]] = [call(expr=f"({part})", name="") or [] for part in parts]
    named: list[re.Match[str] | None] = [re.fullmatch(r'(.*) AS "(\w+)"', c) for c in cells[0]]
    if not blanked or not all(named) or any(len(row) != len(named) for row in cells):
        return None
    names: list[str] = [name[2] for name in named if name]
    cells[0] = [name[1] for name in named if name]
    rows: list[dict[str, str | int | None]] = []
    for row in cells:
        values: list[tuple[bool, str | int | None]] = [_cell(cell) for cell in row]
        if not all(read for read, _ in values):
            return None
        rows.append(dict(zip(names, [value for _, value in values], strict=True)))
    return rows


def _cell(text: str) -> tuple[bool, str | int | None]:
    quoted: re.Match[str] | None = re.fullmatch(r"'((?:[^']|'')*)'", text)
    whole: re.Match[str] | None = re.fullmatch(r"CAST\((-?[0-9]+) AS DECIMAL\([0-9]+,0\)\)", text)
    if quoted:
        return True, quoted[1].replace("''", "'")
    if whole:
        return True, int(whole[1])
    return bool(re.fullmatch(r"CAST\(NULL AS (?:VARCHAR|DECIMAL\([0-9]+,0\))\)", text)), None


def _guard_gap(
    *,
    conversion: Row,
    program: Row,
    proof: Row,
    output_site: str | None = None,
    closed: set[str] | None = None,
) -> str | None:
    if not conversion["raises"]:
        return None
    for tag in conversion["raises"]:
        if tag == output_site or (closed and tag in closed):
            continue
        pattern: str = rf"CAST\('([^']*#{re.escape(tag)}:[^']*)' AS INTEGER\)"
        messages: list[str] = re.findall(pattern, conversion["sql"])
        if not messages or any(
            not _raises(message=message, program=program) for message in messages
        ):
            return "guard_transfer_unproved"
        if any(message not in proof for message in messages):
            return "guard_trigger_unproved"
    return None


def _observed_trigger(*, link: Row, observed: str, receipt: Row) -> Row:
    """A target that raised the reader's own error has triggered that guard on this input."""
    raised: str | None = (
        raised_message(json.loads(receipt["metadata"])) if observed == MATCHING_ERROR else None
    )
    if raised is None:
        return {**link, "receipt": receipt}
    key: str = link.get("key") or digest(link["program"]["sql"].encode())
    return {**link, "controls": {**link.get("controls", {}), raised: key}, RAISED: raised}


def _policies(*, root: Path, target: str, suffix: str) -> tuple[Row, Row]:
    """Each leg's rules beside their frozen versions; a later target's are its current ones."""
    writer: Path = Path(f"crates/sqlbabel-policy/policy-duckdb{suffix}.toml")
    return (
        _unchanged_rules(
            path=Path("crates/sqlbabel-policy/policy.toml"),
            frozen=payload(root=root, name="reader/policy.toml"),
        ),
        _unchanged_rules(
            path=writer,
            frozen=payload(root=root, name=f"{target}/policy.toml")
            if frozen_target(root=root, target=target)
            else writer.read_bytes(),
        ),
    )


@cache
def _pair_reviews() -> Row:
    return json.loads(Path("coverage/translation-duckdb/pair-policies.json").read_bytes())


def pair_policy_key(*, row: Row, program: Row, receipt: Row, rules: tuple[Row, Row]) -> str:
    """Bind a review to both programs, the effective notices and policies, and the target run."""
    reader, writer = rules
    first: Row = row["conversion"]["provenance"]["divergences"]
    second: Row = program["provenance"]["divergences"]
    return fingerprint(
        {
            "source": row["hash"],
            "expected": row["expected"],
            "engine": duckdb.__version__,
            "reader": row["conversion"],
            "writer": {k: v for k, v in program.items() if k != WRITER_BINARY},
            "reader_policy": {k: reader.get(k) for k in first},
            "writer_policy": {k: writer.get(k) for k in second},
            "receipt": receipt["sha256"],
        }
    )


def _pair_reviewed(*, row: Row, program: Row, receipt: Row, rules: tuple[Row, Row]) -> bool:
    """Only the reviewed loud guards of BigQuery's stepped pair statistics may compose."""
    if program.get("profile") != ROUTE_PROFILES[BIGQUERY] or not receipt.get("rechecked"):
        return False
    first: Row = row["conversion"]["provenance"]["divergences"]
    second: Row = program["provenance"]["divergences"]
    if (set(first), set(second)) not in PAIR_NOTICES:
        return False
    for notices, policies in zip((first, second), rules, strict=True):
        for name in notices:
            rule: Row = policies.get(name, {})
            if rule.get("failure") != LOUD or rule.get("default") != ALLOW:
                return False
    key: str = pair_policy_key(row=row, program=program, receipt=receipt, rules=rules)
    return key in _pair_reviews().get(row["ref"], [])


@cache
def _notice_retirements() -> Row:
    return json.loads(Path("coverage/translation-duckdb/notice-retirements.json").read_bytes())


def retirement_key(*, row: Row, link: Row, previous: Row, rules: tuple[Row, Row]) -> str:
    """Bind the old and new notices to the exact translation and its live observation."""
    reader, writer = rules
    first: Row = row["conversion"]["provenance"]["divergences"]
    return fingerprint(
        {
            "case": row["ref"],
            "mode": row["mode"],
            "source": row["hash"],
            "expected": row["expected"],
            "engine": duckdb.__version__,
            "reader": row["conversion"],
            "writer": {k: v for k, v in link["program"].items() if k != WRITER_BINARY},
            "previous": previous,
            "report": link[POLICY_REPORT],
            "reader_policy": {k: reader.get(k) for k in first},
            "writer_policy": {k: writer.get(k) for k in previous["warnings"]},
            "receipt": link["receipt"]["sha256"],
        }
    )


def _policy_gap(
    *,
    row: Row,
    link: Row,
    previous: Row | None,
    observed: str,
    rules: tuple[Row, Row],
) -> str | None:
    program: Row = link["program"]
    proof: Row = link.get("controls", {})
    reader_rules, writer_rules = rules
    conversion: Row = row["conversion"]
    guard: str | None = _guard_gap(
        conversion=conversion,
        program=program,
        proof=proof,
        output_site=_array_output_site(
            row=row, program=program, observed=observed, raised=link.get(RAISED)
        ),
        closed=closed_sites(row=row, program=program, observed=observed)
        | address_sites(conversion.get("sql", ""))
        | (
            checked_json_sites(sql=conversion.get("sql", ""), target=program.get("sql", ""))
            if observed == ROWS
            else set()
        )
        | set(link.get(STEPPED_GUARDS, ())),
    )
    if guard:
        return guard
    outcome: str = row["baseline_statement"]["outcome"]
    if outcome != MATCH and not (
        (outcome == SHAPE_ONLY and observed == ROWS)
        or (outcome == MATCHING_ERROR and observed == MATCHING_ERROR)
    ):
        return "reader_not_exact"
    first: Row = conversion["provenance"]["divergences"]
    report: Row = link.get(POLICY_REPORT, program)
    second: Row = report.get("divergences", {})
    if (
        row["overrides"]
        or row["expected_divergence"]
        or any(report.get(field) for field in ("warnings", "assumptions", "overrides"))
    ):
        return "combined_policy_unproved"
    if program.get("provenance", {}).get("divergences") and not second:
        return "combined_policy_unproved"
    if (
        first
        and second
        and not (
            POLICY_REPORT in link
            and observed == ROWS
            and _pair_reviewed(
                row=row, program=program, receipt=link.get("receipt", {}), rules=rules
            )
        )
    ):
        return "combined_policy_unproved"
    for notice in first:
        policy: Row = reader_rules.get(notice, {})
        if policy.get("default") != ALLOW or first[notice] not in policy.get(
            "verified_uses", [first[notice]]
        ):
            return "reader_notice_unproved"
        if policy["failure"] == LOUD:
            continue
        if (
            (notice == UTC_ASSUMPTION or (notice == CURRENT_TIME and CLOCK in proof))
            and row["profile"] == UTC_PROFILE
            and row["parameters"]["TIMEZONE"] == UTC
        ):
            continue
        return "reader_clock_unproved" if notice == CURRENT_TIME else "reader_notice_unproved"
    if first and second:
        expected_uses: set[tuple[str, str]] = set()
        for name, uses in second.items():
            expected_uses.update((name, use) for use in uses)
        if previous and (previous["warnings"] or previous["notes"] or previous["assumptions"]):
            return "changed_writer_notice"
        if (
            report["divergence_failures"] != {name: LOUD for name in second}
            or report["notes"] != [writer_rules[name]["reason"] for name in sorted(second)]
            or {(use["name"], use["construct"]) for use in report["known_differences"]}
            != expected_uses
        ):
            return "changed_writer_notice"
        return None
    program = report
    reviews: list[Row] | None = (
        _notice_retirements().get(row.get("ref"), {}).get(row.get("mode"))
        if program.get("profile") == ROUTE_PROFILES[BIGQUERY]
        else None
    )
    if reviews is not None:
        if (
            second
            or not previous
            or not previous.get("warnings")
            or previous["assumptions"]
            or observed != ROWS
            or POLICY_REPORT not in link
            or not link.get("receipt", {}).get("rechecked")
            or {
                "retired": previous["warnings"],
                "key": retirement_key(row=row, link=link, previous=previous, rules=rules),
            }
            not in reviews
        ):
            return "changed_writer_notice"
    elif previous is not None and (
        previous["warnings"] != second
        or previous["notes"] != program.get("notes", [])
        or previous["assumptions"]
    ):
        return "changed_writer_notice"
    if not second:
        return (
            "combined_policy_unproved"
            if any(program.get(k) for k in ("notes", "known_differences", "divergence_failures"))
            else None
        )
    if previous is None or len(second) != 1:
        return "combined_policy_unproved"
    name: str = next(iter(second))
    rule: Row = writer_rules.get(name, {})
    if (
        not rule
        or program["divergence_failures"] != {name: rule["failure"]}
        or rule["reason"] not in program["notes"]
    ):
        return "changed_writer_notice"
    if {(use["name"], use["construct"]) for use in program["known_differences"]} != {
        (name, use) for use in second[name]
    }:
        return "changed_writer_notice"
    if rule["failure"] == LOUD and rule["default"] == ALLOW:
        return None
    if (
        name == CASE_MAPPING
        and row["mode"] == ALLOWED
        and all(use["allowed_by"] == ALLOW_OPTION for use in program["known_differences"])
    ):
        return None
    return "combined_policy_unproved"


def _pair_control(
    *, connection: duckdb.DuckDBPyConnection, reader: str, program: Row, control: Row
) -> Row:
    """Replay the same two out-of-range pairs on both legs, changing only the input relation."""
    if program["profile"] != ROUTE_PROFILES[BIGQUERY] or not reader.startswith('WITH "INPUT" AS ('):
        raise InputMismatch("expected a BigQuery pair control")
    queries: list[str] = []
    for sql, number, double in (
        (reader, "DECIMAL(38,0)", "DOUBLE"),
        (program["sql"], "NUMERIC", "FLOAT64"),
    ):
        start: int = sql.index("(")
        end: int = closing(text=sql, start=start)
        if end < 0 or not sql[end + 1 :].startswith(" SELECT "):
            raise InputMismatch("expected one input relation for the pair control")
        y: str = double if control["float_y"] else number
        values: str = (
            f"SELECT -2 AS ORDINAL, 'p' AS G, CAST(1 AS {y}) AS Y, CAST(9000000 AS {number}) AS X "
            "UNION ALL SELECT -1, 'p', 2, 9000001"
        )
        queries.append(sql[: start + 1] + values + sql[end:])
    if [digest(q.encode()) for q in queries] != [control["reader"], control["writer"]]:
        raise InputMismatch("changed pair control")
    message: str = control["error"]["message"]
    try:
        with connection.cursor() as isolated:
            isolated.execute(queries[0]).fetchall()
    except duckdb.ConversionException as exc:
        if f"'{message}'" in str(exc).splitlines()[0] and _raises(message=message, program=program):
            return {message: control["writer"]}
    raise InputMismatch("pair control did not raise the same error on both legs")


def _replay_inputs(
    *,
    connection: duckdb.DuckDBPyConnection,
    row: Row,
    link: Row,
    controls: dict[tuple[str, str, str], list[Row]],
    observations_by_sql: dict[tuple[str, str, str], Row],
) -> tuple[Row, Row, Row | None]:
    if link["state"] not in (DIRECT_ONLY, UNPROVED):
        return row, link, None
    program: Row = link["program"]
    key: str = digest(program["sql"].encode())
    supplemental: Row | None = (
        observations_by_sql.get((row["mode"], row["ref"], key))
        if link["state"] == DIRECT_ONLY
        else None
    )
    setup: list[str] = row["conversion"]["setup"]
    setup_key: str = CLOSED_SETUP if CLOSED_SETUP in program else "registered_setup"
    if not controls or (setup and setup != program.get(setup_key)) or program["setup"]:
        return row, link, supplemental
    reader: str = ";\n".join([*setup, row["conversion"]["sql"]])
    pair: tuple[str, str, str] = program["profile"], digest(reader.encode()), key
    probes: list[Row] = controls.get(pair, [])
    bound: list[Row] = [
        p for p in probes if p["ordinary"] and p["ordinary"].get("source") == row["hash"]
    ]
    if setup:
        probes = bound + [p for p in probes if bound and p.get("source") == row["hash"]]
    elif link["state"] == DIRECT_ONLY and not bound:
        probes = [p for p in probes if not (p["ordinary"] or {}).get("source")]
    if not probes:
        return row, link, supplemental
    proof: Row = replay_controls(connection=connection, row=row, program=program, controls=probes)
    if ordinary := (bound or probes)[0]["ordinary"]:
        if bound and PAIR_CONTROL in ordinary:
            proof.update(
                _pair_control(
                    connection=connection,
                    reader=reader,
                    program=program,
                    control=ordinary[PAIR_CONTROL],
                )
            )
        supplemental = control_receipt(result=ordinary, source=ordinary.get("source", row["hash"]))
        if setup:
            supplemental[setup_key] = setup
        supplemental["rechecked"] = bool(ordinary.get("source"))
        link = {**link, "state": DIRECT_ONLY}
    if clock := proof.get("clock"):
        row = {**row, "conversion": {**row["conversion"], "sql": clock["sql"]}}
        supplemental = control_receipt(result=clock["result"], source=row["hash"])
        proof["clock"] = clock["key"]
    return row, {**link, "controls": proof}, supplemental


def _effect_link(
    *, row: Row, link: Row, program: Row, effects: dict[str, Row], results: Path
) -> tuple[Row, str | None]:
    if not effects or row["expected"]["outcome"] != EFFECT:
        return link, None
    key: str = effect_key(row=row, program=program, results=results)
    if key not in effects:
        return link, None
    bound: Row = setup_link(link=link, program=program)
    bound.update(key=key, metadata_sha256=fingerprint(effects[key]))
    return bound, replay_effect(row=row, program=program, receipt=effects[key], results=results)


def _previous_programs(*, root: Path, target: str) -> dict[tuple[str, str], Row]:
    programs: dict[tuple[str, str], Row] = {}
    if frozen_target(root=root, target=target):
        for record in payload(root=root, name=f"{target}/programs.jsonl").splitlines():
            old: Row = json.loads(record)
            programs[old["mode"], old["ref"]] = old.get("result") or {}
    return programs


def _select_routes(
    *, rows: Iterator[tuple[Row, Row]], setups: dict[tuple[str, str], Row]
) -> Iterator[tuple[str, Row, Row]]:
    """Select before scoring: even an unproved default program wins if both stages converted."""
    preferred: dict[str, tuple[Row, Row] | None] = {}
    for row, link in rows:
        requested: str = row["mode"]
        ref: str = row["ref"]
        if requested != ALLOWED:
            converted: bool = (requested, ref) in setups or link.get("program", {}).get(
                "converted", False
            )
            preferred[ref] = (row["conversion"], link) if converted else None
        elif ref not in preferred:
            raise InputMismatch(f"missing preceding default route: {ref}")
        elif pair := preferred.pop(ref):
            conversion, link = pair
            row: Row = {**row, "mode": "default", "conversion": conversion}
            if fingerprint(row) != link["reader_sha256"]:
                raise InputMismatch(f"different inputs across route modes: {ref}")
        yield requested, row, link


def _checked_policies(
    *, directory: Path, root: Path, target: str, index: Row
) -> tuple[Row, tuple[Row, Row]]:
    if index["policy_sha256"] != digest(Path("crates/sqlbabel-policy/policy.toml").read_bytes()):
        raise InputMismatch("stale reader policy")
    writer: Row = json.loads((directory / f"native-{target}.json").read_bytes())["writer"]
    suffix: str = "" if target == BIGQUERY else f"-{target}"
    if (
        writer["target"] != target
        or writer["policy_sha256"]
        != digest(Path(f"crates/sqlbabel-policy/policy-duckdb{suffix}.toml").read_bytes())
        or writer["module_sha256"] != digest(Path(_native.__file__).read_bytes())
    ):
        raise InputMismatch("stale writer")
    return writer, _policies(root=root, target=target, suffix=suffix)


def metric_witness(
    *,
    connection: duckdb.DuckDBPyConnection,
    row: Row,
    program: Row,
    receipt: Row,
    route: tuple[str, bool],
) -> Row | None:
    """Bind one fresh conversion to its own live answer, before checking its partner."""
    policy, open_input = route
    metric: Row = program.get("metric", {})
    source: Row = row["conversion"]
    observation: Row = receipt.get(SUPPLEMENT, {})
    target: str = observation.get("target", "")
    if not metric or target not in (BIGQUERY, DATABRICKS) or not receipt.get("rechecked"):
        return None
    form: str = "sf.functions.dmf-" + metric["operation"].lower().replace("_", "-")
    required: tuple[str, ...] = metric_steps(form)
    if (
        not required
        or form not in row["forms"]
        or not row["source_setup"]
        or not row["source_sql"]
        or row["effect"]
        or row["overrides"]
        or row["bindings"]
        or row["clock"]
        or source.get("python")
        or source.get("statements")
        or source.get("steps")
        or program["setup"]
        or metric["setup"] != source["setup"]
        or metric["setup"] != program[CLOSED_SETUP]
        or metric["read"] != source["sql"]
        or metric["writer"] != program["sql"]
        or metric["profile"] != program["profile"]
        or metric["profile"] != ROUTE_PROFILES[target]
        or not observation.get("statement_sha256")
        or observation.get("source") != row["hash"]
        or fingerprint(observation) != receipt["sha256"]
        or observation.get("reader")
        != digest(";\n".join([*source["setup"], source["sql"]]).encode())
        or observation.get("writer") != digest(program["sql"].encode())
    ):
        return None
    operation: str | None = metric_read(sql=program["sql"], target=target)
    sql: bytes = source["sql"].encode()
    start, end, _, destination = metric["cast"]
    left, right = metric["aggregate"]
    aggregate: bytes = sql[left:right]
    if (
        not operation
        or left != start + 5
        or sql[start:end] != b"CAST(" + aggregate + f" AS {destination})".encode()
        or uncovered_cast(
            connection=connection, sql=(sql[:start] + aggregate + sql[end:]).decode(), steps=set()
        )
    ):
        return None
    binding: Row = {
        "source_setup": row["source_setup"],
        "source_sql": row["source_sql"],
        "source": row["hash"],
        "ref": row["ref"],
        "policy": [row["policy_sha256"], policy],
        "mode": row["mode"],
        "scope": "open_input" if open_input else "fixture",
        "program": metric,
        "receipt": receipt["sha256"],
        "columns": row["expected"]["columns"],
    }
    [[value]] = observation["rows"]
    return {
        "id": fingerprint(binding),
        "steps": required,
        "operation": operation,
        "type": metric["input_type"],
        "value": None if value is None else Decimal(str(value)),
        "sql": program["sql"],
        "input": row["inputs"],
    }


def bind_metrics(
    *,
    cases: dict[tuple[str, str], Row],
    witnesses: dict[tuple[str, str], Row],
    proofs: dict[str, dict[str, set[str]]],
) -> dict[tuple[str, str], Row]:
    """All three proof files must name the same two matched, different inputs and answers."""
    live: dict[tuple[str, str], Row] = {
        (key[0], item["id"]): item
        for key, item in witnesses.items()
        if cases[key]["reason"] == ROWS
    }
    for key, item in witnesses.items():
        if cases[key]["reason"] != ROWS:
            continue
        partners: set[str] = set.intersection(
            *(proofs.get(step, {}).get(item["id"], set()) for step in item["steps"])
        )
        for partner in partners:
            other: Row | None = live.get((key[0], partner))
            if (
                other
                and all(item[k] == other[k] for k in ("type", "operation", "steps"))
                and all(item[k] != other[k] for k in ("sql", "input", "value"))
            ):
                cases[key]["metric_steps"] = item["steps"]
                break
    return cases


def _emissions(
    *, directory: Path, root: Path, writer: Row, receipts: dict[str, Row], open_input: bool
) -> Iterator[tuple[Row, Row]]:
    target: str = writer["target"]
    pin: Row = tomllib.loads(Path("evidence.toml").read_text())["pins"][SNOWFLAKE]
    extra: dict[tuple[str, str, str], list[Row]] = supplements(root=root, target=target)
    hashes: dict[str, str] = {key: r["metadata_sha256"] for key, r in receipts.items()}
    rows: Iterator[Row] = reader_rows(
        contracts=directory / "reader-contracts.jsonl", links=directory / "reader-links.json"
    )
    with (directory / f"writer-{target}.jsonl").open() as stream:
        for row, line in zip(rows, stream, strict=True):
            link: Row = writer_link(row=row, writer=writer, receipts=hashes, open_input=open_input)
            link = attach_supplements(link=link, extra=extra)
            if row["pin"] != pin or (not open_input and json.loads(line) != link):
                raise InputMismatch(f"stale route: {row['ref']}")
            yield row, link


def compose(*, directory: Path, root: Path, target: str, open_input: bool = False) -> Row:
    pins: Row = tomllib.loads(Path("evidence.toml").read_text())["pins"]
    results: Path = (
        pinned_snapshot(dialect=SNOWFLAKE, pin=pins[SNOWFLAKE]) / "convert/snowflake/results"
    )
    links: Path = directory / "reader-links.json"
    index: Row = json.loads(links.read_bytes())
    writer, rules = _checked_policies(directory=directory, root=root, target=target, index=index)
    receipts: dict[str, Row] = {r["key"]: r for r in observations(root=root, target=target)}
    programs: dict[tuple[str, str], Row] = _previous_programs(root=root, target=target)
    cases: dict[tuple[str, str], Row] = {}
    proven: frozenset[str] = proven_steps(pins=pins, target=target)
    catalogue: dict[str, set[str]] = catalogue_proofs(pins=pins, target=target)
    positive: frozenset[str] = (
        proven_steps(pins=pins, target=target, include_refusals=False) if catalogue else frozenset()
    )
    setups: dict[tuple[str, str], Row] = (
        setup_programs(
            contracts=directory / "reader-contracts.jsonl", target=target, open_input=open_input
        )
        if target in (DATABRICKS, CLICKHOUSE, BIGQUERY)
        else {}
    )
    observations_by_sql: dict[tuple[str, str, str], Row] = backfill(root=root, target=target)
    controls: dict[tuple[str, str, str], list[Row]] = route_controls(target)
    effects: dict[str, Row] = effect_receipts() if target == DATABRICKS else {}
    metrics: dict[tuple[str, str], list[tuple]] = {}
    pairs: dict[str, dict[str, set[str]]] = metric_proofs(pins=pins, target=target)
    witnesses: dict[tuple[str, str], Row] = {}

    emissions: Iterator[tuple[Row, Row]] = _emissions(
        directory=directory, root=root, writer=writer, receipts=receipts, open_input=open_input
    )
    with replay_connection() as connection:
        for requested, row, link in _select_routes(rows=emissions, setups=setups):
            identity: tuple[str, str] = row["mode"], row["ref"]
            if identity in setups and not row["effect"]:
                link: Row = {
                    **setup_link(link=link, program=setups[identity]),
                    STEPPED_GUARDS: _stepped_guards(
                        row=row, program=setups[identity], target=target, proven=proven
                    ),
                }
            replay, link, supplemental = _replay_inputs(
                connection=connection,
                row=row,
                link=link,
                controls=controls,
                observations_by_sql=observations_by_sql,
            )
            previous: Row = programs.get(identity, {})
            reason: str | None = _gap(
                row=row,
                link=link,
                supplemental=supplemental,
                previous=previous,
            )
            observed: str | None = None
            warning: str | None = None
            if row["effect"] and identity in setups:
                link, observed = _effect_link(
                    row=row, link=link, program=setups[identity], effects=effects, results=results
                )
                reason = observed or reason
            if reason is None:
                receipt: Row = supplemental or receipts[link["key"]]
                observed, middle = compare_rows(
                    connection=connection,
                    row=replay,
                    receipt=receipt,
                    results=results,
                )
                warning, observed = disclosed(
                    row=replay,
                    link=link,
                    receipt=receipt,
                    middle=middle,
                    observed=observed,
                )
                reason = (
                    _policy_gap(
                        row=row,
                        link=_observed_trigger(link=link, observed=observed, receipt=receipt),
                        previous=previous
                        if not supplemental or (previous and supplemental.get("rechecked"))
                        else None,
                        observed=observed,
                        rules=rules,
                    )
                    or observed
                )
                if (
                    open_input
                    and reason == ROWS
                    and not reader_follows_input(connection=connection, row=row)
                ):
                    reason = UNPROVED
                if open_input and row["source_setup"] and not row["effect"] and reason == ROWS:
                    metrics[requested, row["ref"]] = observed_rows(
                        receipt=receipt, target=json.loads(receipt["metadata"]), physical=False
                    )
                if pairs and reason == ROWS and supplemental and identity in setups:
                    if witness := metric_witness(
                        connection=connection,
                        row=row,
                        program=setups[identity],
                        receipt=supplemental,
                        route=(writer["policy_sha256"], open_input),
                    ):
                        witnesses[requested, row["ref"]] = witness
            closed: str | None = (
                catalogue_step(
                    row=row,
                    program=setups.get(identity, {}),
                    receipt=supplemental,
                    proofs=catalogue,
                    positive=positive,
                )
                if not open_input and reason == ROWS and supplemental
                else None
            )
            steps: set[str] = set(row["conversion"].get("steps", ())) | (
                {closed} if closed else set()
            )
            cases[requested, row["ref"]] = {
                "selected_mode": row["mode"],
                "observation": observed,
                "warning": warning,
                "controls": link.get("controls", {}),
                "public_input": not any(
                    (
                        row["bindings"],
                        row["source_setup"],
                        row["effect"],
                        row["clock"],
                        row["overrides"],
                        row["conversion"].get("setup"),
                        row["conversion"].get("python"),
                    )
                ),
                "reader_outcome": row["baseline_statement"]["outcome"],
                "guards": sorted(row["conversion"].get("raises", {})),
                "reader_notices": row["conversion"].get("provenance", {}).get("divergences", {}),
                "writer_notices": link.get("program", {}).get("divergences", {})
                or link.get("program", {}).get("provenance", {}).get("divergences", {}),
                "supplement_sha256": supplemental["sha256"] if supplemental else None,
                "reason": reason,
                "writer_state": link["state"],
                "effect": bool(row["effect"]),
                "hash": row["hash"],
                "key": link.get("key"),
                "contract": link.get("contract"),
                "invocation": link.get("invocation"),
                "reader_sha256": link["reader_sha256"],
                "metadata_sha256": link.get("metadata_sha256"),
                "refusals": link.get("program", {}).get("refusals", []),
                **({"steps": sorted(steps)} if steps else {}),
                **({"catalogue_step": closed} if closed else {}),
                "uncovered_cast": bool(steps)
                and not closed
                and uncovered_cast(
                    connection=connection,
                    sql=row["conversion"].get("step_sql", {}).get(target, row["conversion"]["sql"]),
                    steps=steps,
                ),
                "blocks": row["conversion"].get("provenance", {}).get("building_blocks", []),
                "scripted": scripted(row["conversion"]),
            }
    cases = require_metric_variation(cases=cases, programs=setups, values=metrics, target=target)
    cases = bind_metrics(cases=cases, witnesses=witnesses, proofs=pairs)
    report: Row = {
        "method": "composed",
        "engine": duckdb.__version__,
        "reader_links_sha256": digest(links.read_bytes()),
        "historical_writer_policy_sha256": digest(payload(root=root, name=f"{target}/policy.toml"))
        if frozen_target(root=root, target=target)
        else None,
        "writer": writer,
        "pin": pins[SNOWFLAKE],
        "required_obligations": obligation_diff(root=root, index=index),
        "history": history_diff(root=root, target=target, keys=set(receipts), cases=cases),
        **_mode_reports(root=root, target=target, index=index, cases=cases, programs=programs),
    }
    report["sample"] = (
        None
        if open_input
        else route_sample(
            report=report, index=index, directory=directory, source_results=results, setups=setups
        )
    )
    return report


def open_input_report(*, report: Row, opened: Row) -> Row:
    """Return the open-input run's summary, credited forms, mismatches and test-input-only forms."""
    modes: Row = {
        mode: {
            "candidates": opened[mode]["candidates"],
            "mismatches": opened[mode]["mismatches"],
            "test_input_only": sorted(
                set(report[mode]["candidates"]) - set(opened[mode]["candidates"])
            ),
        }
        for mode in ("default", ALLOWED)
    }
    return {"summary": opened["summary"], **modes}


def _mode_reports(
    *,
    root: Path,
    target: str,
    index: Row,
    cases: dict[tuple[str, str], Row],
    programs: dict[tuple[str, str], Row],
) -> Row:
    report: Row = {}
    pins: Row = tomllib.loads(Path("evidence.toml").read_text())["pins"]
    proven: frozenset[str] = proven_steps(pins=pins, target=target)
    blocks: dict[str, str] = step_blocks()
    candidates: dict[str, set[str]] = {}
    credit: dict[str, Counter[str]] = {}
    for mode in ("default", ALLOWED):
        current: dict[str, Row] = {ref: r for (m, ref), r in cases.items() if m == mode}
        forms: dict[str, Row] = route_forms(
            index=index, cases=current, proven=proven, blocks=blocks
        )
        candidates[mode] = {f for f, item in forms.items() if item["state"] == CANDIDATE}
        credit[mode] = Counter(forms[f]["credit"] for f in candidates[mode])
        report[mode] = {
            "counts": Counter(r["reason"] for r in current.values()),
            "known_differences": {
                ref: item["warning"] for ref, item in current.items() if item["warning"]
            },
            "mismatches": {
                ref: item["observation"]
                for ref, item in current.items()
                if not item["warning"] and (item["observation"] or "").endswith("_mismatch")
            },
            "distinct_contracts": len({r["contract"] for r in current.values() if r["contract"]}),
            "historical_only_cases": sorted(
                ref for m, ref in programs if m == mode and ref not in current
            ),
            "current_only_cases": sorted(ref for ref in current if (mode, ref) not in programs),
            "cases": current,
            "forms": forms,
            "diff": form_diff(root=root, target=target, mode=mode, forms=forms, cases=current),
            "candidates": sorted(candidates[mode]),
            "obligations": sum(forms[f]["obligations"] for f in candidates[mode]),
        }
    report["failed"] = any(report[mode]["mismatches"] for mode in candidates)
    report["allowed_only"] = sorted(candidates[ALLOWED] - candidates["default"])
    report["default_lost"] = sorted(candidates["default"] - candidates[ALLOWED])
    report["summary"] = {
        mode: {
            "forms": len(keys),
            "eligible": len(report[mode]["forms"]),
            "obligations": report[mode]["obligations"],
            "nonempty_cases": report[mode]["counts"][ROWS],
            "matching_errors": report[mode]["counts"][MATCHING_ERROR],
            "known_differences": len(report[mode]["known_differences"]),
            "mismatches": len(report[mode]["mismatches"]),
            "credit": dict(credit[mode]),
        }
        for mode, keys in candidates.items()
    }
    return report


def precision_warning(*, row: Row, link: Row, middle: str | None, observed: str) -> str | None:
    """BigQuery's dropped decimal parameters, allowed by policy for equal, replayed values."""
    if middle is None or observed != PRECISION_ONLY or link["writer"]["target"] != BIGQUERY:
        return None
    rule: Row = _rules("policy-duckdb.toml")[NUMERIC_RESULT_PRECISION]
    if row["mode"] != ALLOWED and rule["default"] != ALLOW:
        return None
    return rule["reason"]


def disclosed(
    *, row: Row, link: Row, receipt: Row, middle: str | None, observed: str
) -> tuple[str | None, str]:
    """A replay's warning and observation: BigQuery's dropped decimal parameters, or a review."""
    if precision := precision_warning(row=row, link=link, middle=middle, observed=observed):
        return precision, ROWS if row["expected"]["row_count"] else EMPTY
    return (
        reviewed_warning(row=row, link=link, receipt=receipt, middle=middle, observed=observed),
        observed,
    )


@cache
def _reviews() -> Row:
    return json.loads(Path("coverage/translation-duckdb/route-differences.json").read_bytes())


@cache
def _rules(name: str) -> Row:
    return tomllib.loads((Path("crates/sqlbabel-policy") / name).read_text())["divergences"]


def _writer_policy(link: Row) -> str:
    target: str = link["writer"]["target"]
    return "policy-duckdb.toml" if target == BIGQUERY else f"policy-duckdb-{target}.toml"


def difference_key(*, row: Row, link: Row, receipt: Row, middle: str, observed: str) -> str:
    """Bind the reviewed observations and notices, not unrelated changes to other rules."""
    reader: Row = row["conversion"]["provenance"]["divergences"]
    writer: Row = link.get(POLICY_REPORT, link["program"].get("provenance", link["program"]))[
        "divergences"
    ]
    return fingerprint(
        {
            "source": row["hash"],
            "expected": row["expected"],
            "order": row["order"],
            "reader": row["conversion"],
            "reader_policy": {k: _rules("policy.toml")[k] for k in reader},
            "engine": duckdb.__version__,
            "middle": middle,
            "writer": link["program"],
            **({POLICY_REPORT: link[POLICY_REPORT]} if POLICY_REPORT in link else {}),
            "writer_policy": {k: _rules(_writer_policy(link))[k] for k in writer},
            "receipt": receipt.get("sha256") or receipt["metadata_sha256"],
            "observation": observed,
        }
    )


def reviewed_warning(
    *, row: Row, link: Row, receipt: Row, middle: str | None, observed: str
) -> str | None:
    if middle is None or not (
        link["writer"]["target"] == BIGQUERY
        and row["mode"] == ALLOWED
        or link["writer"]["target"] == CLICKHOUSE
    ):
        return None
    key: str = difference_key(row=row, link=link, receipt=receipt, middle=middle, observed=observed)
    return next(
        (review["warning"] for review in _reviews().get(row["ref"], []) if review["sha256"] == key),
        None,
    )
