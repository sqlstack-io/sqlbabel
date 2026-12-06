"""Syntax cases: run-database setups from their receipts, their marks, and expectations their
receipts disprove."""

from __future__ import annotations

import hashlib
import json
from dataclasses import replace
from pathlib import Path

import pytest

from scripts.grammar_obligations._helpers.cases import (
    canonical,
    digest,
    family_cases,
    receipt_phases,
    receipt_settlements,
    run_database_setups,
    settled_cases,
)
from scripts.grammar_obligations._helpers.dialect import shared_config, with_styles
from scripts.grammar_obligations._helpers.obligations import family_obligations
from scripts.grammar_obligations.constants import (
    CASE_CAPTURE_RUN_DATABASE,
    KIND_ALTERNATIVE,
    KIND_INTERACTION_ALL,
    KIND_OPTION_PRESENT,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, FormStyle, ReceiptView
from scripts.grammar_obligations.types import Row
from tests.unit.scripts.grammar_obligations._test_types import (
    DefinitionAlternativeTestCase,
    DisprovedExpectationTestCase,
    DisputedFormMarkTestCase,
    PackedRefusalTestCase,
    ProbeSettlementTestCase,
    RenderedCaseTestCase,
    RepeatedItemTestCase,
    SetupBindingTestCase,
)

RUN_SETUP: list[str] = [
    "CREATE DATABASE <run_database> COMMENT = 'sqlquack ddl run <run_nonce>'",
    "USE SCHEMA <run_database>.<case_schema>",
]


@pytest.mark.parametrize(
    "test_case",
    (
        SetupBindingTestCase(
            description="the report lists the setup under another statement's SQL",
            receipt_sql_sha256="case-sql",
            report_input_sql_sha256="other-sql",
            expected_setup=tuple(RUN_SETUP),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_receipted_setup_when_binding_then_the_case_keeps_the_setup_its_hash_names(
    tmp_path: Path, test_case: SetupBindingTestCase
) -> None:
    report: dict[str, object] = {
        "inputs": [{"sql_sha256": test_case.report_input_sql_sha256, "setup": RUN_SETUP}],
        "runs": [{"run_id": "run-1", "status": "imported"}],
    }
    (tmp_path / "import-1.report.json").write_text(json.dumps(report))
    receipt: dict[str, str] = {
        "case_id": "sf.functions.f.kcase",
        "sql_sha256": test_case.receipt_sql_sha256,
        "setup_sha256": digest(canonical(RUN_SETUP)),
        "capture_method": CASE_CAPTURE_RUN_DATABASE,
        "run_id": "run-1",
        "phase": "syntax_error",
        "recorded_at": "2026-11-04T03:53:19+00:00",
    }
    (tmp_path / "import-1.jsonl").write_text(json.dumps(receipt) + "\n")

    setups, flagged = run_database_setups(tmp_path)

    assert setups == {
        ("sf.functions.f.kcase", test_case.receipt_sql_sha256): list(test_case.expected_setup)
    }
    assert flagged == []


DISPUTED_FORM: str = "sf.ddl.alter-sequence.sequence"

DISPUTED_CATALOGUE: str = f"""
[[form]]
id = "{DISPUTED_FORM}"
family = "ddl"
source = "doc.sql.alter-sequence"
anchor = "Syntax"
kind = "statement"
grammar = ["ALTER SEQUENCE <name> [ SET ] [ COMMENT = '<string_literal>' ]"]
uses = []
status = "catalogued"
"""

MAPPED_SQL: str = "ALTER SEQUENCE IF EXISTS v1 ;"

DISPUTED_REASON: str = "the page documents this SQL, but Snowflake rejects it as a syntax error"

RESERVED_NOTE: str = (
    "reserved: a reserved keyword, unquoted (expected rejection) and double-quoted"
    " (expected acceptance)"
)

DISPUTED_LIMITS: str = f"""
[[suppress]]
form = "{DISPUTED_FORM}"
kind = "positive"
note = "the documented form with every required part and no optional part"
reason = "{DISPUTED_REASON}"

[[suppress]]
form = "{DISPUTED_FORM}"
kind = "operand_type_class"
target = "<name>"
reason = "{DISPUTED_REASON}"

[[suppress]]
form = "{DISPUTED_FORM}"
kind = "option_absent"
target = "[ SET ]"
reason = "{DISPUTED_REASON}"

[[suppress]]
form = "{DISPUTED_FORM}"
kind = "option_absent"
target = "[ COMMENT = '<string_literal>' ]"
reason = "{DISPUTED_REASON}"

[[suppress]]
form = "{DISPUTED_FORM}"
kind = "identifier_class"
target = "<name>"
note = "{RESERVED_NOTE}"
reason = "{DISPUTED_REASON}"

[[limit]]
form = "{DISPUTED_FORM}"
kind = "positive"
note = "the documented form, observed"
sql = "ALTER SEQUENCE v1 ;"
expect = "observe"
documented = true
context = "raw"

[[limit]]
form = "{DISPUTED_FORM}"
kind = "identifier_class"
target = "<name>"
note = "{RESERVED_NOTE}, observed"
sql = 'ALTER SEQUENCE "SELECT" ;'
expect = "observe"
documented = true
also_sql = "ALTER SEQUENCE SELECT ;"
also_expect = "observe"
context = "raw"
"""


@pytest.mark.parametrize(
    "test_case",
    (
        DisputedFormMarkTestCase(
            description="a positive the form renders, which its receipts settle and which stays documented",
            sql="ALTER SEQUENCE v1 SET ;",
            expected_mark="documented",
            expected_expect="reject",
        ),
        DisputedFormMarkTestCase(
            description="a mapped case citing the form's documented positive, settled by its receipts",
            sql=MAPPED_SQL,
            expected_mark="documented",
            expected_expect="reject",
        ),
        DisputedFormMarkTestCase(
            description="a rejection the form renders observed, which its receipt settles",
            sql="ALTER SEQUENCE v1 COMMENT = m1 ;",
            expected_mark="settled reject",
            expected_expect="reject",
        ),
        DisputedFormMarkTestCase(
            description="a hand-written intended rejection, which its receipt settles",
            sql="ALTER SEQUENCE SELECT ;",
            expected_mark="settled reject",
            expected_expect="reject",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_form_snowflake_refuses_when_marking_then_only_its_positives_are_documented(
    tmp_path: Path, test_case: DisputedFormMarkTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "ddl.toml").write_text(DISPUTED_CATALOGUE)
    (tmp_path / "limits.toml").write_text(DISPUTED_LIMITS)
    generated: list[Row] = family_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        setups={},
        held=frozenset(),
    )[0]
    positive: Row = {case["sql"]: case for case in generated}["ALTER SEQUENCE v1 ;"]
    mapped: Row = {
        **positive,
        "case_id": f"{DISPUTED_FORM}.kmapped",
        "sql": MAPPED_SQL,
        "sql_sha256": digest(MAPPED_SQL),
    }
    (tmp_path / "mapped-cases").mkdir()
    (tmp_path / "mapped-cases" / "ddl.jsonl").write_text(canonical(mapped) + "\n")
    generated.append(mapped)
    refused: ReceiptView = ReceiptView(
        phases={(case["case_id"], case["sql_sha256"]): "syntax_error" for case in generated},
        settlements={
            (
                case["case_id"],
                case["sql_sha256"],
                case["setup_sha256"],
                case["session_sha256"],
            ): ("reject", "")
            for case in generated
        },
    )

    settled, _, marked = settled_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        receipts=refused,
        setups={},
        held=frozenset(),
    )

    case: Row = {case["sql"]: case for case in settled}[test_case.sql]
    marks: dict[str, str] = {row["case_id"]: row["mark"] for row in marked}
    assert marks.get(case["case_id"]) == test_case.expected_mark
    assert case["expect"] == test_case.expected_expect


DROP_TAG_CATALOGUE: str = """
[[form]]
id = "sf.ddl.drop-tag"
family = "ddl"
kind = "statement"
grammar = ["DROP TAG <name>"]
uses = []
status = "catalogued"
"""


@pytest.mark.parametrize(
    "test_case",
    (
        DisprovedExpectationTestCase(
            description="an accept refused with a syntax error is decided by its receipts",
            sql="DROP TAG v1 ;",
            settlement="reject",
            phase="syntax_error",
            expected_expect="reject",
            expected_mark="settled reject",
        ),
        DisprovedExpectationTestCase(
            description="an accept refused after parsing keeps its expectation",
            sql="DROP TAG v1 ;",
            settlement="reject",
            phase="semantic_error",
            expected_expect="accept",
            expected_mark=None,
        ),
        DisprovedExpectationTestCase(
            description="a reject Snowflake parses is decided by its receipts",
            sql="DROP TAG ;",
            settlement="accept",
            phase="executed",
            expected_expect="accept",
            expected_mark="settled accept",
        ),
        DisprovedExpectationTestCase(
            description="a reject its receipts confirm keeps its expectation",
            sql="DROP TAG ;",
            settlement="reject",
            phase="syntax_error",
            expected_expect="reject",
            expected_mark=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_receipts_against_a_generated_expectation_when_settling_then_receipts_decide(
    tmp_path: Path, test_case: DisprovedExpectationTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "ddl.toml").write_text(DROP_TAG_CATALOGUE)
    (tmp_path / "limits.toml").write_text("")
    generated: list[Row] = family_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        setups={},
        held=frozenset(),
    )[0]
    case: Row = {case["sql"]: case for case in generated}[test_case.sql]
    receipts: ReceiptView = ReceiptView(
        phases={(case["case_id"], case["sql_sha256"]): test_case.phase},
        settlements={
            (
                case["case_id"],
                case["sql_sha256"],
                case["setup_sha256"],
                case["session_sha256"],
            ): (test_case.settlement, "")
        },
    )

    settled, _, marked = settled_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        receipts=receipts,
        setups={},
        held=frozenset(),
    )

    found: Row = {row["sql"]: row for row in settled}[test_case.sql]
    marks: dict[str, str] = {row["case_id"]: row["mark"] for row in marked}
    assert (found["expect"], marks.get(found["case_id"])) == (
        test_case.expected_expect,
        test_case.expected_mark,
    )


PROBE_SETUP: str = digest(canonical([]))

PROBE_PARSED: Row = {"phase": "semantic_error", "errno": 2105, "no_effect": "probe_role"}


@pytest.mark.parametrize(
    "test_case",
    (
        ProbeSettlementTestCase(
            description="a probe-role refusal after parsing settles a reject under any setup",
            receipts=({**PROBE_PARSED, "setup_sha256": PROBE_SETUP},),
            expected_expect="accept",
            expected_mark="settled accept",
        ),
        ProbeSettlementTestCase(
            description="the same refusal from another setup without the probe role settles nothing",
            receipts=({"phase": "semantic_error", "errno": 2105, "setup_sha256": PROBE_SETUP},),
            expected_expect="reject",
            expected_mark=None,
        ),
        ProbeSettlementTestCase(
            description="a probe-role refusal against a syntax error under the case's setup settles nothing",
            receipts=(
                {**PROBE_PARSED, "setup_sha256": PROBE_SETUP},
                {"phase": "syntax_error", "errno": 1003, "setup_sha256": None},
            ),
            expected_expect="reject",
            expected_mark=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_probe_role_receipts_when_settling_then_they_bind_any_setup(
    tmp_path: Path, test_case: ProbeSettlementTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "ddl.toml").write_text(DROP_TAG_CATALOGUE)
    (tmp_path / "limits.toml").write_text("")
    generated: list[Row] = family_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        setups={},
        held=frozenset(),
    )[0]
    case: Row = {case["sql"]: case for case in generated}["DROP TAG ;"]
    assert case["setup_sha256"] != PROBE_SETUP
    receipts: Path = tmp_path / "receipts"
    receipts.mkdir()
    (receipts / "ddl.jsonl").write_text(
        "".join(
            canonical(
                {
                    "case_id": case["case_id"],
                    "sql_sha256": case["sql_sha256"],
                    "session_sha256": case["session_sha256"],
                    **receipt,
                    "setup_sha256": receipt["setup_sha256"] or case["setup_sha256"],
                }
            )
            + "\n"
            for receipt in test_case.receipts
        )
    )

    settled, _, marked = settled_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        receipts=ReceiptView(
            phases=receipt_phases(receipts), settlements=receipt_settlements(receipts)
        ),
        setups={},
        held=frozenset(),
    )

    found: Row = {row["sql"]: row for row in settled}["DROP TAG ;"]
    marks: dict[str, str] = {row["case_id"]: row["mark"] for row in marked}
    assert (found["expect"], marks.get(found["case_id"])) == (
        test_case.expected_expect,
        test_case.expected_mark,
    )


ALTER_WIDGET_CATALOGUE: str = """
[[form]]
id = "sf.ddl.alter-widget.set"
family = "ddl"
kind = "statement"
grammar = ["ALTER WIDGET <name> SET [ COMMENT = '<string_literal>' ] [ MAX_ROWS = <integer> ]"]
uses = []
status = "catalogued"
"""
ALL_OPTIONS_SQL: str = "ALTER WIDGET v1 SET COMMENT = 'm' MAX_ROWS = 1 ;"


@pytest.mark.parametrize(
    "test_case",
    (
        PackedRefusalTestCase(
            description="a syntax error on the case with every option gives each option its own case",
            refused_sql=ALL_OPTIONS_SQL,
            phase="syntax_error",
            expected_option_sql=(
                "ALTER WIDGET v1 SET COMMENT = 'm' ;",
                "ALTER WIDGET v1 SET MAX_ROWS = 1 ;",
            ),
        ),
        PackedRefusalTestCase(
            description="an error after parsing on the case with every option keeps the options together",
            refused_sql=ALL_OPTIONS_SQL,
            phase="semantic_error",
            expected_option_sql=(ALL_OPTIONS_SQL, ALL_OPTIONS_SQL),
        ),
        PackedRefusalTestCase(
            description="a syntax error on a case that covers no option alone keeps the options together",
            refused_sql="ALTER WIDGET v1 SET COMMENT = 'm' ;",
            phase="syntax_error",
            expected_option_sql=(ALL_OPTIONS_SQL, ALL_OPTIONS_SQL),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_refused_case_with_every_option_when_building_cases_then_each_option_gets_its_own(
    tmp_path: Path, test_case: PackedRefusalTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "ddl.toml").write_text(ALTER_WIDGET_CATALOGUE)
    (tmp_path / "limits.toml").write_text("")
    packed: list[Row] = family_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        setups={},
        held=frozenset(),
    )[0]
    refused: Row = {case["sql"]: case for case in packed}[test_case.refused_sql]

    cases: list[Row] = family_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        setups={},
        held=frozenset(),
        phases={(refused["case_id"], refused["sql_sha256"]): test_case.phase},
    )[0]

    by_obligation: dict[str, str] = {}
    for case in cases:
        by_obligation |= dict.fromkeys(case["obligations"], str(case["sql"]))
    all_options: Row = {case["sql"]: case for case in cases}[ALL_OPTIONS_SQL]
    numbered: list[tuple[str, Draft]] = family_obligations(
        config=shared_config(), root=tmp_path, family="ddl"
    )[0]
    by_kind: dict[str, list[str]] = {}
    for found, draft in numbered:
        by_kind.setdefault(draft.kind, []).append(found)
    assert (
        by_obligation[by_kind[KIND_OPTION_PRESENT][0]],
        by_obligation[by_kind[KIND_OPTION_PRESENT][1]],
        by_kind[KIND_INTERACTION_ALL][0] in all_options["obligations"],
    ) == (*test_case.expected_option_sql, True), test_case.description


GADGET_CATALOGUE: str = """
[[form]]
id = "sf.ddl.create-gadget.gadget"
family = "ddl"
kind = "statement"
grammar = ["CREATE GADGET <name> ( [ <arg_name> <arg_data_type> ] [ , ... ] ) [ COMMENT = '<string_literal>' ]"]
uses = []
status = "catalogued"
"""


ROUTING_CATALOGUE: str = """
[[form]]
id = "sf.ddl.create-event-routing-table"
family = "ddl"
kind = "statement"
grammar = ["CREATE EVENT ROUTING TABLE <name> WITH RULES <rule_name> = ( REGION_GROUP = <region_group> )"]
uses = []
status = "catalogued"
"""


@pytest.mark.parametrize(
    "test_case",
    (
        RenderedCaseTestCase(
            description="an optional first item with a bare continuation continues the list",
            catalogue=GADGET_CATALOGUE,
            unpacked=frozenset({"sf.ddl.create-gadget.gadget"}),
            sql="CREATE GADGET v1 ( v1 INT , v1 INT ) ;",
            expected_expect="accept",
            expected_note="the list continued at least once",
        ),
        RenderedCaseTestCase(
            description="an event routing rule's valid case quotes its region group",
            catalogue=ROUTING_CATALOGUE,
            unpacked=frozenset(),
            sql="CREATE EVENT ROUTING TABLE v1 WITH RULES v1 = ( REGION_GROUP = 'g1' ) ;",
            expected_expect="accept",
            expected_note="the documented form with every required part and no optional part",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_catalogued_form_when_building_cases_then_the_case_renders_as_expected(
    tmp_path: Path, test_case: RenderedCaseTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "ddl.toml").write_text(test_case.catalogue)
    (tmp_path / "limits.toml").write_text("")

    cases: list[Row] = family_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        setups={},
        held=frozenset(),
        unpacked=test_case.unpacked,
    )[0]
    numbered: list[tuple[str, Draft]] = family_obligations(
        config=shared_config(), root=tmp_path, family="ddl", unpacked=test_case.unpacked
    )[0]

    notes: dict[str, str] = {identifier: draft.note for identifier, draft in numbered}
    by_sql: dict[str, Row] = {str(case["sql"]): case for case in cases}
    case: Row = by_sql[test_case.sql]
    assert (
        case["expect"],
        test_case.expected_note in {notes[found] for found in case["obligations"]},
    ) == (test_case.expected_expect, True), test_case.description


GADGET_KINDS_CATALOGUE: str = """
[[form]]
id = "sf.ddl.show-gadgets"
family = "ddl"
source = "doc.gadgets"
kind = "statement"
grammar = ["SHOW [ <gadget_kind> ] GADGETS"]
uses = ["gadget_kind"]
status = "catalogued"

[[definition]]
id = "doc.gadgets::gadget_kind"
source = "doc.gadgets"
name = "gadget_kind"
grammar = "<gadget_kind> ::= { USER | SYSTEM | ALL <gadget_scope> }"

[[definition]]
id = "doc.gadgets::gadget_scope"
source = "doc.gadgets"
name = "gadget_scope"
grammar = "<gadget_scope> ::= { LOCAL | GLOBAL }"
"""


BARE_KIND_DEFINITION: str = "gadget_kind ::= { USER | SYSTEM }"

BARE_HEAD_CATALOGUE: str = GADGET_KINDS_CATALOGUE.replace(
    '"<gadget_kind> ::= { USER | SYSTEM | ALL <gadget_scope> }"', f'"{BARE_KIND_DEFINITION}"'
)

ELIDED_KIND_CATALOGUE: str = GADGET_KINDS_CATALOGUE.replace(
    '"<gadget_kind> ::= { USER | SYSTEM | ALL <gadget_scope> }"',
    '"gadget_kind ::= ... { USER | SYSTEM } ..."',
)

KIND_READING: str = f"""
[[definition_reading]]
definition = "doc.gadgets::gadget_kind"
grammar_sha256 = "{hashlib.sha256(BARE_KIND_DEFINITION.encode()).hexdigest()}"
grammar = "<gadget_kind> ::= {{ SYSTEM | ALL }}"
reason = "only SYSTEM and ALL are taken"
"""


@pytest.mark.parametrize(
    "test_case",
    (
        DefinitionAlternativeTestCase(
            description="a definition written with a bare head expands without its head",
            catalogue=BARE_HEAD_CATALOGUE,
            expected_sql={
                "<gadget_kind> in [ <gadget_kind> ] → USER": "SHOW USER GADGETS ;",
                "<gadget_kind> in [ <gadget_kind> ] → SYSTEM": "SHOW SYSTEM GADGETS ;",
            },
        ),
        DefinitionAlternativeTestCase(
            description="an elided fragment of another clause is not expanded",
            catalogue=ELIDED_KIND_CATALOGUE,
            expected_sql={},
        ),
        DefinitionAlternativeTestCase(
            description="a definition reading replaces the definition's branches",
            catalogue=BARE_HEAD_CATALOGUE,
            limits=KIND_READING,
            expected_sql={
                "<gadget_kind> in [ <gadget_kind> ] → SYSTEM": "SHOW SYSTEM GADGETS ;",
                "<gadget_kind> in [ <gadget_kind> ] → ALL": "SHOW ALL GADGETS ;",
            },
        ),
        DefinitionAlternativeTestCase(
            description="each keyword of a named definition, and of one it names, gets its own case",
            catalogue=GADGET_KINDS_CATALOGUE,
            expected_sql={
                "<gadget_kind> in [ <gadget_kind> ] → USER": "SHOW USER GADGETS ;",
                "<gadget_kind> in [ <gadget_kind> ] → SYSTEM": "SHOW SYSTEM GADGETS ;",
                "<gadget_kind> in [ <gadget_kind> ] → ALL": "SHOW ALL LOCAL GADGETS ;",
                "<gadget_kind> in [ <gadget_kind> ] → <gadget_scope> LOCAL": "SHOW ALL LOCAL GADGETS ;",
                "<gadget_kind> in [ <gadget_kind> ] → <gadget_scope> GLOBAL": "SHOW ALL GLOBAL GADGETS ;",
            },
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_operand_named_by_a_definition_when_building_cases_then_each_keyword_branch_renders(
    tmp_path: Path, test_case: DefinitionAlternativeTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "ddl.toml").write_text(test_case.catalogue)
    (tmp_path / "limits.toml").write_text(test_case.limits)

    cases: list[Row] = family_cases(
        config=shared_config(),
        root=tmp_path,
        evidence=tmp_path,
        family="ddl",
        setups={},
        held=frozenset(),
        unpacked=frozenset(),
    )[0]
    numbered: list[tuple[str, Draft]] = family_obligations(
        config=shared_config(), root=tmp_path, family="ddl"
    )[0]

    target_of: dict[str, str] = {identifier: draft.target for identifier, draft in numbered}
    sql_of: dict[str, str] = {}
    for case in cases:
        targets: list[str] = [target_of[identifier] for identifier in case["obligations"]]
        sql_of |= dict.fromkeys(targets, str(case["sql"]))
    kinds: list[str] = [draft.kind for _, draft in numbered]
    assert (
        {target: sql_of[target] for target in test_case.expected_sql},
        kinds.count(KIND_ALTERNATIVE),
    ) == (test_case.expected_sql, len(test_case.expected_sql)), test_case.description


TAG_GADGET_CATALOGUE: str = """
[[form]]
id = "sf.ddl.tag-gadget"
family = "ddl"
kind = "statement"
grammar = ["ALTER GADGET g1 SET TAGS ( <value> [ , ... ] )"]
uses = []
status = "catalogued"
"""

GRANT_GADGET_CATALOGUE: str = """
[[form]]
id = "sf.ddl.grant-gadget"
family = "ddl"
kind = "statement"
grammar = ["GRANT GADGET TO <role_name> [ , ... ]"]
uses = []
status = "catalogued"
"""


@pytest.mark.parametrize(
    "test_case",
    (
        RepeatedItemTestCase(
            description="a role list whose fill has no number to move on repeats its role",
            form="sf.ddl.grant-gadget",
            catalogue=GRANT_GADGET_CATALOGUE,
            fills={"role_name": "PUBLIC"},
            expected_message="accept cases that repeat a named list item",
        ),
        RepeatedItemTestCase(
            description="a list of a typed string value it copies as it is repeats the value",
            form="sf.ddl.tag-gadget",
            catalogue=TAG_GADGET_CATALOGUE,
            fills={"value": "'2026-01-01'"},
            expected_message="accept cases that repeat a named list item",
        ),
        RepeatedItemTestCase(
            description="a list of a decimal value it copies as it is repeats the value",
            form="sf.ddl.tag-gadget",
            catalogue=TAG_GADGET_CATALOGUE,
            fills={"value": "1.5"},
            expected_message="accept cases that repeat a named list item",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_distinct_list_items_when_an_accept_case_repeats_a_named_item_then_the_build_refuses(
    tmp_path: Path, test_case: RepeatedItemTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "ddl.toml").write_text(test_case.catalogue)
    (tmp_path / "limits.toml").write_text("")
    style: FormStyle = FormStyle(
        prefix="", suffix="", fills=test_case.fills, terminate=False, distinct_list_items=True
    )
    shared: DialectConfig = shared_config()
    config: DialectConfig = replace(
        shared, family_styles=with_styles(config=shared, styles={"ddl": {test_case.form: style}})
    )

    with pytest.raises(ObligationError, match=test_case.expected_message):
        family_cases(
            config=config,
            root=tmp_path,
            evidence=tmp_path,
            family="ddl",
            setups={},
            held=frozenset(),
        )
