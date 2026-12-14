"""The build cites each live form's measured cases, and --check fails when a file differs."""

from __future__ import annotations

import tomllib
from pathlib import Path

import pytest

from scripts.translation_obligations_databricks.main.build import run_build
from tests.unit.scripts.translation_obligations_databricks._test_types import (
    BuildTestCase,
    DeclaredTestCase,
    GrammarTestCase,
    LoudIdTestCase,
    RowsCitationTestCase,
    StableIdTestCase,
    UnfittedTestCase,
)
from tests.unit.scripts.translation_obligations_databricks.helpers import (
    DECLARED_SHA256,
    GRAMMAR_SHA256,
    add_early_case,
    declared_root,
    grammar_list,
    loud_pair,
    loud_root,
    retired_list,
    small_root,
    unfitted_list,
)


@pytest.mark.parametrize(
    "test_case",
    (
        BuildTestCase(
            description="committed files as the build writes them",
            edit="required = true",
            expected_code=0,
            expected_cited=(
                ("cases/translation/functions/abs.toml#t001",),
                ("cases/translation/functions/abs.toml#t003",),
            ),
        ),
        BuildTestCase(
            description="a committed obligation edited",
            edit="required = false",
            expected_code=1,
            expected_cited=(
                ("cases/translation/functions/abs.toml#t001",),
                ("cases/translation/functions/abs.toml#t003",),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_cases_when_building_obligations_then_only_live_measured_cases_are_cited(
    tmp_path: Path, test_case: BuildTestCase
) -> None:
    catalogue, cases, out = small_root(root=tmp_path)
    paths: list[str] = ["--cases", str(cases), "--catalogue", str(catalogue), "--out", str(out)]
    paths += ["--grammar", str(tmp_path / "absent.toml")]
    run_build(paths)
    written: Path = out / "functions.toml"
    written.write_text(written.read_text().replace("required = true", test_case.edit, 1))

    code: int = run_build([*paths, "--check"])

    obligations: list[dict[str, list[str]]] = tomllib.loads(written.read_text())["obligation"]
    cited: tuple[tuple[str, ...], ...] = tuple(tuple(row["cases"]) for row in obligations)
    assert (code, cited) == (test_case.expected_code, test_case.expected_cited), (
        test_case.description
    )


TAGGED: tuple[tuple[object, ...], ...] = (
    ("db.functions.abs.t001", ("cases/translation/functions/abs.toml#t001",), None),
    ("db.functions.abs.t002", ("cases/translation/functions/abs.toml#t003",), None),
)


@pytest.mark.parametrize(
    "test_case",
    (
        GrammarTestCase(
            description="a signed list adds its obligations, citing tagged cases or held",
            digest=GRAMMAR_SHA256,
            expected_code=0,
            expected_rows=(
                *TAGGED,
                ("db.functions.abs.t003", ("cases/translation/functions/abs.toml#p001",), None),
                ("db.functions.abs.t004", (), "no recorded case is tagged for it yet"),
            ),
        ),
        GrammarTestCase(
            description="a list signed at another SHA-256 fails and writes nothing",
            digest="0" * 64,
            expected_code=1,
            expected_rows=TAGGED,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_grammar_list_when_building_then_only_a_signed_list_adds_tagged_obligations(
    tmp_path: Path, test_case: GrammarTestCase
) -> None:
    catalogue, cases, out = small_root(root=tmp_path)
    paths: list[str] = ["--cases", str(cases), "--catalogue", str(catalogue), "--out", str(out)]
    run_build([*paths, "--grammar", str(tmp_path / "absent.toml")])

    code: int = run_build([*paths, *grammar_list(root=tmp_path, digest=test_case.digest)])

    rows: list[dict[str, str | list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], tuple(row["cases"]), row.get("held")) for row in rows
    )
    assert (code, written) == (test_case.expected_code, test_case.expected_rows), (
        test_case.description
    )


OWN: tuple[str, ...] = ("cases/translation/functions/abs.toml#t001",)
SAME: tuple[str, str] = ("STRING", "SELECT RLIKE ( x1 , x1 ) AS r FROM input")


@pytest.mark.parametrize(
    "test_case",
    (
        DeclaredTestCase(
            description="a loud divergence: the case running the same query and types stands in",
            other=SAME,
            failure="loud",
            digest=DECLARED_SHA256,
            expected_cases=("cases/translation/functions/abs.toml#t003",),
            expected_reason=False,
        ),
        DeclaredTestCase(
            description="only boundary, NULL and error-parity cases of the same types: none stands in",
            other=("INT", SAME[1]),
            failure="loud",
            digest=DECLARED_SHA256,
            expected_cases=OWN,
            expected_reason=False,
        ),
        DeclaredTestCase(
            description="the infix operator for the function call: it never stands in",
            other=("STRING", "SELECT x1 RLIKE x1 AS r FROM input"),
            failure="loud",
            digest=DECLARED_SHA256,
            expected_cases=OWN,
            expected_reason=False,
        ),
        DeclaredTestCase(
            description="the same types running another query: it never stands in",
            other=("STRING", "SELECT UPPER ( x1 ) AS r FROM input"),
            failure="loud",
            digest=DECLARED_SHA256,
            expected_cases=OWN,
            expected_reason=False,
        ),
        DeclaredTestCase(
            description="a silent divergence: the own case stays, its reason names the met one",
            other=SAME,
            failure="value",
            digest=DECLARED_SHA256,
            expected_cases=OWN,
            expected_reason=True,
        ),
        DeclaredTestCase(
            description="a group no reviewer signed sets nothing aside",
            other=SAME,
            failure="loud",
            digest="0" * 64,
            expected_cases=OWN,
            expected_reason=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_declared_type_combination_when_building_then_only_loud_same_typed_cases_stand_in(
    tmp_path: Path, test_case: DeclaredTestCase
) -> None:
    arguments: list[str] = declared_root(
        root=tmp_path, other=test_case.other, failure=test_case.failure, digest=test_case.digest
    )
    code: int = run_build(arguments)

    rows: list[dict[str, str | list[str]]] = tomllib.loads(
        (tmp_path / "out" / "functions.toml").read_text()
    )["obligation"]
    first: dict[str, str | list[str]] = rows[0]
    reason: bool = "its type combination is met by t002." in str(first["note"])
    assert (code, first["id"], tuple(first["cases"]), reason) == (
        0,
        "db.functions.abs.t001",
        test_case.expected_cases,
        test_case.expected_reason,
    ), test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        DeclaredTestCase(
            description="a loud divergence whose same-typed case recorded rows: it stands in",
            other=SAME,
            failure="loud",
            digest=DECLARED_SHA256,
            expected_cases=("cases/translation/functions/abs.toml#t003",),
            expected_reason=False,
            other_outcome="rows",
        ),
        DeclaredTestCase(
            description="a loud divergence whose stand-in recorded an error: its own case, same id",
            other=SAME,
            failure="loud",
            digest=DECLARED_SHA256,
            expected_cases=OWN,
            expected_reason=False,
            other_outcome="error",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_declared_type_combination_when_building_with_receipts_then_only_a_stand_in_that_recorded_rows_stands_in(
    tmp_path: Path, test_case: DeclaredTestCase
) -> None:
    arguments: list[str] = declared_root(
        root=tmp_path, other=test_case.other, failure=test_case.failure, digest=test_case.digest
    )
    run_build(arguments)
    hashes: Path = tmp_path / "hashes.json"
    hashes.write_text(f'[{{"case_hash": "h3", "case_reference": "{ABS_REFERENCE}#t003"}}]')
    (tmp_path / "receipts").mkdir()
    (tmp_path / "receipts" / "h3.json").write_text(f'{{"outcome": "{test_case.other_outcome}"}}')

    code: int = run_build(
        [*arguments, "--hashes", str(hashes), "--receipts", str(tmp_path / "receipts")]
    )

    rows: list[dict[str, str | list[str]]] = tomllib.loads(
        (tmp_path / "out" / "functions.toml").read_text()
    )["obligation"]
    first: dict[str, str | list[str]] = rows[0]
    assert (code, first["id"], tuple(first["cases"])) == (
        0,
        "db.functions.abs.t001",
        test_case.expected_cases,
    ), test_case.description


EARLY: str = "cases/translation/functions/abs.early.hand.toml#e001"
NULL_TAGS: str = '["null", "hand-written"]'
FIRST: tuple[str, tuple[str, ...]] = (
    "db.functions.abs.t001",
    ("cases/translation/functions/abs.toml#t001",),
)
NULL: tuple[str, tuple[str, ...]] = (
    "db.functions.abs.t002",
    ("cases/translation/functions/abs.toml#t003",),
)


@pytest.mark.parametrize(
    "test_case",
    (
        StableIdTestCase(
            description="a case sorting before the committed ones takes the next number",
            retired=(),
            null_tags=NULL_TAGS,
            expected_rows=(("db.functions.abs.t003", (EARLY,)), FIRST, NULL),
        ),
        StableIdTestCase(
            description="a retired id is never issued again",
            retired=("db.functions.abs.t003",),
            null_tags=NULL_TAGS,
            expected_rows=(("db.functions.abs.t004", (EARLY,)), FIRST, NULL),
        ),
        StableIdTestCase(
            description="a dropped case's id is not given to the new one",
            retired=(),
            null_tags='["boundary"]',
            expected_rows=(("db.functions.abs.t003", (EARLY,)), FIRST),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_committed_obligations_when_cases_change_then_every_kept_obligation_keeps_its_id(
    tmp_path: Path, test_case: StableIdTestCase
) -> None:
    catalogue, cases, out = small_root(root=tmp_path)
    paths: list[str] = ["--cases", str(cases), "--catalogue", str(catalogue), "--out", str(out)]
    paths += ["--grammar", str(tmp_path / "absent.toml")]
    run_build(paths)
    add_early_case(cases=cases, null_tags=test_case.null_tags)
    paths += retired_list(root=tmp_path, ids=test_case.retired)

    code: int = run_build(paths)

    rows: list[dict[str, str | list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], tuple(row["cases"])) for row in rows
    )
    assert (code, written, run_build([*paths, "--check"])) == (
        0,
        test_case.expected_rows,
        0,
    ), test_case.description


EARLY_FILE: str = "cases/translation/functions/abs.early.hand.toml"
GENERATED_FILE: str = "cases/translation/functions/abs.toml"


@pytest.mark.parametrize(
    "test_case",
    (
        LoudIdTestCase(
            description="a loud case of another type sorting first takes the next number",
            early_type="BIGINT",
            expected_rows=(
                ("db.functions.abs.t005", "BIGINT", (f"{EARLY_FILE}#e002",)),
                ("db.functions.abs.t006", "BIGINT", (f"{EARLY_FILE}#e002",)),
                ("db.functions.abs.t001", "STRING", (f"{GENERATED_FILE}#t002",)),
                ("db.functions.abs.t002", "STRING", (f"{GENERATED_FILE}#t002",)),
                ("db.functions.abs.t003", "INT", (f"{GENERATED_FILE}#t004",)),
                ("db.functions.abs.t004", "INT", (f"{GENERATED_FILE}#t004",)),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_loud_obligations_sharing_a_note_when_one_sorting_first_is_added_then_each_keeps_its_id(
    tmp_path: Path, test_case: LoudIdTestCase
) -> None:
    functions: Path = tmp_path / "cases" / "translation" / "functions"
    functions.mkdir(parents=True)
    (functions / "abs.toml").write_text(
        'construct = "db.functions.abs"\n'
        + loud_pair(declared="t001", stand_in="t002", type_name="STRING")
        + loud_pair(declared="t003", stand_in="t004", type_name="INT")
    )
    first: tuple[str, ...] = (
        "translation/functions/abs.toml#t001",
        "translation/functions/abs.toml#t003",
    )
    run_build(loud_root(root=tmp_path, statements=first))
    (functions / "abs.early.hand.toml").write_text(
        'construct = "db.functions.abs"\n'
        + loud_pair(declared="e001", stand_in="e002", type_name=test_case.early_type)
    )
    arguments: list[str] = loud_root(
        root=tmp_path, statements=(*first, "translation/functions/abs.early.hand.toml#e001")
    )

    code: int = run_build(arguments)

    rows: list[dict[str, str | list[str]]] = tomllib.loads(
        (tmp_path / "out" / "functions.toml").read_text()
    )["obligation"]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], row["target"], tuple(row["cases"])) for row in rows
    )
    assert (code, written, run_build([*arguments, "--check"])) == (
        0,
        test_case.expected_rows,
        0,
    ), test_case.description


ABS_FILE: str = "cases/translation/functions/abs.toml"


@pytest.mark.parametrize(
    "test_case",
    (
        UnfittedTestCase(
            description="an empty list leaves every measured case cited",
            unfitted=(),
            expected_rows=(
                ("db.functions.abs.t001", (f"{ABS_FILE}#t001",)),
                ("db.functions.abs.t002", (f"{ABS_FILE}#t003",)),
            ),
        ),
        UnfittedTestCase(
            description="an unfitted case cites nothing, and the other keeps its id",
            unfitted=(f"{ABS_FILE}#t001",),
            expected_rows=(("db.functions.abs.t002", (f"{ABS_FILE}#t003",)),),
        ),
        UnfittedTestCase(
            description="a case of another form listed for this one changes nothing",
            unfitted=("cases/translation/functions/gone.toml#t001",),
            expected_rows=(
                ("db.functions.abs.t001", (f"{ABS_FILE}#t001",)),
                ("db.functions.abs.t002", (f"{ABS_FILE}#t003",)),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_unfitted_case_when_building_then_it_cites_nothing_and_no_id_moves(
    tmp_path: Path, test_case: UnfittedTestCase
) -> None:
    catalogue, cases, out = small_root(root=tmp_path)
    paths: list[str] = ["--cases", str(cases), "--catalogue", str(catalogue), "--out", str(out)]
    paths += ["--grammar", str(tmp_path / "absent.toml")]
    paths += unfitted_list(root=tmp_path, cases=())
    run_build(paths)
    paths += unfitted_list(root=tmp_path, cases=test_case.unfitted)
    paths += retired_list(root=tmp_path, ids=())

    code: int = run_build(paths)

    rows: list[dict[str, str | list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], tuple(row["cases"])) for row in rows
    )
    assert (code, written, run_build([*paths, "--check"])) == (
        0,
        test_case.expected_rows,
        0,
    ), test_case.description


ROWS_FILE: str = """
construct = "db.functions.abs"

[[case]]
id = "p001"
description = "abs on values it accepts, for the INT type obligation"
columns = [{ name = "x1", type = "INT" }]
tags = ["type-combination"]

[[case]]
id = "p002"
description = "abs on a type no generated case covers"
columns = [{ name = "x1", type = "STRING" }]
tags = ["type-combination"]
"""
ROWS_REFERENCE: str = "cases/translation/functions/abs.rows.np.hand.toml"
ABS_REFERENCE: str = "translation/functions/abs.toml"


@pytest.mark.parametrize(
    "test_case",
    (
        RowsCitationTestCase(
            description="a successful call also supplies rows for its matching error",
            outcome="rows",
            expected_rows=(
                ("db.functions.abs.t001", (*OWN, f"{ABS_FILE}#t003")),
                ("db.functions.abs.t002", (f"{ABS_FILE}#t003",)),
            ),
        ),
        RowsCitationTestCase(
            description="a second error cannot supply rows",
            outcome="error",
            expected_rows=(
                ("db.functions.abs.t001", OWN),
                ("db.functions.abs.t002", (f"{ABS_FILE}#t003",)),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_error_when_the_same_call_returns_rows_then_both_obligations_keep_their_cases(
    tmp_path: Path, test_case: RowsCitationTestCase
) -> None:
    arguments: list[str] = declared_root(root=tmp_path, other=SAME, failure="loud", digest="0" * 64)
    hashes: Path = tmp_path / "hashes.json"
    hashes.write_text(
        f'[{{"case_hash":"h1","case_reference":"{ABS_REFERENCE}#t001"}},'
        f'{{"case_hash":"h3","case_reference":"{ABS_REFERENCE}#t003"}}]'
    )
    receipts: Path = tmp_path / "receipts"
    receipts.mkdir()
    (receipts / "h1.json").write_text('{"outcome":"error"}')
    (receipts / "h3.json").write_text(f'{{"outcome":"{test_case.outcome}"}}')
    arguments += ["--hashes", str(hashes), "--receipts", str(receipts)]

    code: int = run_build(arguments)

    rows: list[dict[str, str | list[str]]] = tomllib.loads(
        (tmp_path / "out" / "functions.toml").read_text()
    )["obligation"]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], tuple(row["cases"])) for row in rows[:2]
    )
    assert (code, written, run_build([*arguments, "--check"])) == (
        0,
        test_case.expected_rows,
        0,
    ), test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        RowsCitationTestCase(
            description="t001 returns no rows: the INT rows case cites beside it and no id moves",
            outcome="error",
            expected_rows=(
                ("db.functions.abs.t003", (f"{ROWS_REFERENCE}#p002",)),
                ("db.functions.abs.t001", (f"{ABS_FILE}#t001", f"{ROWS_REFERENCE}#p001")),
                ("db.functions.abs.t002", (f"{ABS_FILE}#t003",)),
            ),
        ),
        RowsCitationTestCase(
            description="t001 returns rows: the rows case stands alone, and keeps its obligation after",
            outcome="rows",
            expected_rows=(
                ("db.functions.abs.t003", (f"{ROWS_REFERENCE}#p001",)),
                ("db.functions.abs.t004", (f"{ROWS_REFERENCE}#p002",)),
                ("db.functions.abs.t001", (f"{ABS_FILE}#t001",)),
                ("db.functions.abs.t002", (f"{ABS_FILE}#t003",)),
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_rows_cases_when_building_then_each_cites_beside_a_types_case_returning_no_rows(
    tmp_path: Path, test_case: RowsCitationTestCase
) -> None:
    catalogue, cases, out = small_root(root=tmp_path)
    paths: list[str] = ["--cases", str(cases), "--catalogue", str(catalogue), "--out", str(out)]
    paths += ["--grammar", str(tmp_path / "absent.toml")]
    run_build(paths)
    (cases / "translation" / "functions" / "abs.rows.np.hand.toml").write_text(ROWS_FILE)
    hashes: Path = tmp_path / "hashes.json"
    hashes.write_text(f'[{{"case_hash": "h1", "case_reference": "{ABS_REFERENCE}#t001"}}]')
    (tmp_path / "receipts").mkdir()
    (tmp_path / "receipts" / "h1.json").write_text(f'{{"outcome": "{test_case.outcome}"}}')
    run_build([*paths, "--hashes", str(hashes), "--receipts", str(tmp_path / "receipts")])

    code: int = run_build(paths)

    rows: list[dict[str, str | list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    written: tuple[tuple[object, ...], ...] = tuple(
        (row["id"], tuple(row["cases"])) for row in rows
    )
    assert (code, written, run_build([*paths, "--check"])) == (
        0,
        test_case.expected_rows,
        0,
    ), test_case.description
