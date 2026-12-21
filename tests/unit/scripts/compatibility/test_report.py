"""A citation changes form evidence, never how many queries matched."""

import json
from pathlib import Path

import pytest

from scripts.compatibility._helpers.counts import (
    assessed_states,
    query_counts,
    read_cases,
    witnesses,
)
from scripts.compatibility._helpers.inputs import exclusions
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import (
    AssessmentTestCase,
    OutcomeTestCase,
    ReviewTestCase,
    StaleTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        AssessmentTestCase("session read", "matching", "matching"),
        AssessmentTestCase("standalone only", "unmeasured", "refused"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_standalone_refusal_when_assessing_then_a_session_match_still_counts(
    test_case: AssessmentTestCase,
) -> None:
    forms: dict[str, str] = {"command": test_case.outcome}
    receipts: dict[str, Row] = {"command": {"outcome": "refused"}}
    assert assessed_states(forms=forms, receipts=receipts) == {test_case.expected_state: 1}
    assert forms["command"] == test_case.outcome


@pytest.mark.parametrize(
    "test_case",
    (
        OutcomeTestCase(
            description="new equivalent rows",
            outcome="matching",
            expected_count=4,
            expected_percent=66.67,
        ),
        OutcomeTestCase(
            description="only within tolerance",
            outcome="matching_within_ulps",
            expected_count=3,
            expected_percent=50,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_fixed_cases_when_changing_outcomes_then_only_equivalent_rows_count(
    test_case: OutcomeTestCase, tmp_path: Path
) -> None:
    hashes: list[Row] = []
    outcomes: dict[str, str] = {}
    for ref, key, source, rows, outcome in [
        ("first", "same", "rows", 2, "matching"),
        ("second", "same", "rows", 2, "matching"),
        ("empty", "empty", "rows", 0, "matching"),
        ("bounded", "float", "rows", 1, "matching_within_ulps"),
        ("guard", "guard", "rows", 1, "declared_divergence"),
        ("split", "split", "rows", 3, "refused"),
        ("bad", "bad", "error", None, "matching_error"),
        ("write", "write", "effect", None, "matching"),
    ]:
        hashes.append({"case_reference": ref, "case_hash": key})
        outcomes[ref] = outcome
        (tmp_path / f"{key}.json").write_text(
            json.dumps({"case_hash": key, "outcome": source, "row_count": rows})
        )
    hashes.append({"case_reference": "pending", "case_hash": "pending"})
    outcomes["pending"] = "unrecorded_refused"
    hashes.append({"case_reference": "first~canonical", "case_hash": "same"})
    cases: dict[str, Row] = read_cases(results=tmp_path, hashes=hashes, outcomes=outcomes)
    before: Row = query_counts(cases)
    assert before["matching"] == {"count": 3, "total": 6, "percent": 50}
    assert before["empty_matches"] == 1
    assert before["distinct_row_hashes"] == 5
    assert before["sources"] == {"rows": 6, "missing": 1, "effect": 1, "error": 1}
    baseline: Row = {
        "obligations": {"one": "met", "two": "unmet"},
        "not_translatable": {},
        "forms": {"a": "refused", "b": "unmet_obligations"},
    }
    obligations: list[Row] = [
        {
            "form": "a",
            "id": "one",
            "required": True,
            "cases": ["cases/empty", "cases/bounded", "cases/write"],
        },
        {"form": "b", "id": "two", "required": True, "cases": ["cases/first"]},
    ]
    assert not witnesses(baseline=baseline, obligations=obligations, cases=cases)
    obligations[0]["cases"].append("cases/first")
    assert set(witnesses(baseline=baseline, obligations=obligations, cases=cases)) == {"a"}
    assert query_counts(cases) == before
    outcomes["split"] = test_case.outcome
    after: Row = query_counts(read_cases(results=tmp_path, hashes=hashes, outcomes=outcomes))
    assert after["matching"] == {
        "count": test_case.expected_count,
        "total": 6,
        "percent": test_case.expected_percent,
    }


@pytest.mark.parametrize(
    "test_case",
    (
        StaleTestCase(
            description="missing success",
            outcome="matching",
            expected_message="receipt mismatch: query",
        ),
        StaleTestCase(
            description="missing refusal",
            outcome="refused",
            expected_message="receipt mismatch: query",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_stale_receipts_when_counting_then_the_report_stops(
    test_case: StaleTestCase, tmp_path: Path
) -> None:
    hashes: list[Row] = [{"case_reference": "query", "case_hash": "expected"}]
    with pytest.raises(InputMismatch) as error:
        read_cases(results=tmp_path, hashes=hashes, outcomes={"query": test_case.outcome})
    assert str(error.value) == test_case.expected_message
    (tmp_path / "expected.json").write_text('{"case_hash":"other","outcome":"rows","row_count":1}')
    with pytest.raises(InputMismatch, match="receipt mismatch"):
        read_cases(results=tmp_path, hashes=hashes, outcomes={"query": "matching"})
    with pytest.raises(InputMismatch, match="stale references"):
        read_cases(results=tmp_path, hashes=[], outcomes={"old": "matching"})
    assert query_counts({})["matching"]["percent"] is None


@pytest.mark.parametrize(
    "test_case",
    (
        ReviewTestCase(
            description="edited reason",
            original="excluded",
            replacement="new reason",
            expected_message="stale exclusion review: group",
        ),
        ReviewTestCase(
            description="reordered forms",
            original='"form.a", "form.b"',
            replacement='"form.b", "form.a"',
            expected_message="stale exclusion review: group",
        ),
        ReviewTestCase(
            description="changed absent name",
            original="example",
            replacement="other",
            expected_message="stale exclusion review: group",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_signed_exclusions_when_content_changes_then_the_report_stops(
    test_case: ReviewTestCase, tmp_path: Path
) -> None:
    groups: Path = tmp_path / "not-translatable.toml"
    original: str = """[[group]]
id = "group"
reason = "excluded"
forms = ["form.a", "form.b"]
duckdb_absent = ["example"]
"""
    groups.write_text(original)
    (tmp_path / "reviews").mkdir()
    (tmp_path / "reviews/results.toml").write_text("""[[signoff]]
subject = "not-translatable:group"
sha256 = "5dce7705ef9c30cdc60ada30a6f14ffea85a0eb3dc4003d33933a4a97a2b9163"
""")
    baseline: Row = {
        "forms": {"form.a": "not_translatable", "form.b": "not_translatable"},
        "not_translatable": {"form.a": "group", "form.b": "group"},
    }
    assert len(exclusions(root=tmp_path, baseline=baseline)) == 1
    groups.write_text(original.replace(test_case.original, test_case.replacement))
    with pytest.raises(InputMismatch) as error:
        exclusions(root=tmp_path, baseline=baseline)
    assert str(error.value) == test_case.expected_message
