"""Which steps a writer has proven, read from the pinned step evidence."""

import json
from pathlib import Path

import pytest

from scripts.compatibility._helpers import inputs
from tests.unit.scripts.compatibility._test_types import ProofRevisionTestCase, ProvenStepsTestCase

PIN: dict[str, dict[str, str]] = {"steps": {"commit": "c", "content_sha256": "h"}}


@pytest.mark.parametrize(
    "test_case",
    (
        ProvenStepsTestCase("no steps pin", {}, ("s.divide/receipt.json",), frozenset()),
        ProvenStepsTestCase(
            "only directories holding a receipt",
            PIN,
            ("s.divide/receipt.json", "s.add/inputs.jsonl"),
            frozenset({"s.divide"}),
        ),
        ProvenStepsTestCase("no proofs for the writer", PIN, (), frozenset()),
        ProvenStepsTestCase(
            "typed sites only in a class with a proof directory",
            PIN,
            (
                "s.divide/0123/8_2-10_0/receipt.json",
                's.divide/sites.jsonl:{"types":"number(8,2),number(10,0)","class":"0123"}\n'
                '{"types":"number(38,0),number(38,0)","class":"4567"}\n',
            ),
            frozenset({"s.divide(number(8,2),number(10,0))"}),
        ),
        ProvenStepsTestCase(
            "a step the writer refuses by name",
            PIN,
            ("s.divide/receipt.json",),
            frozenset({"s.divide", "s.text"}),
            '[[refusal]]\nstep = "s.text"\nreason = "written as the reader lowers it"\n',
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_pinned_step_evidence_when_reading_proofs_then_lists_steps_needing_no_proof(
    test_case: ProvenStepsTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    for proof in test_case.proofs:
        name, _, text = proof.partition(":")
        path: Path = tmp_path / "steps" / "databricks" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text or "{}")
    writer: Path = tmp_path / "steps" / "databricks"
    writer.mkdir(parents=True, exist_ok=True)
    (writer / "refusals.toml").write_text(test_case.refusals)
    monkeypatch.setattr(inputs, "pinned_snapshot", lambda **_: tmp_path)
    steps: frozenset[str] = inputs.proven_steps(pins=test_case.pins, target="databricks")
    assert steps == test_case.expected_steps, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        ProofRevisionTestCase("unsealed replacement", 1, "receipt.json"),
        ProofRevisionTestCase("missing first revision", 2, "receipts/1"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_broken_revision_when_scoring_then_no_original_binding_survives(
    test_case: ProofRevisionTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    step: str = "snowflake.catalogue_sequence"
    root: Path = tmp_path / "steps" / "databricks" / step
    revision: Path = root / "receipts" / str(test_case.revision)
    revision.mkdir(parents=True)
    (root / "inputs.jsonl").write_text('["old binding"]\n')
    previous: str = inputs.digest(root / "inputs.jsonl")
    (root / "receipt.json").write_text(
        json.dumps({"step": step, "writer": "databricks", "inputs_sha256": previous})
    )
    (revision / "revision.json").write_text(
        json.dumps({"supersedes": previous, "reason": "Read the current sequence position"})
    )
    monkeypatch.setattr(inputs, "pinned_snapshot", lambda **_: tmp_path)
    with pytest.raises(ValueError, match=test_case.expected_error):
        inputs.catalogue_proofs(pins=PIN, target="databricks")
    with pytest.raises(ValueError, match=test_case.expected_error):
        inputs.proven_steps(pins=PIN, target="databricks")
    typed: Path = tmp_path / "steps" / "databricks" / "s.divide"
    member: Path = typed / "0123" / "8_2-10_0"
    member.parent.mkdir(parents=True)
    root.rename(member)
    (typed / "sites.jsonl").write_text('{"types":"number(8,2),number(10,0)","class":"0123"}\n')
    with pytest.raises(ValueError, match=test_case.expected_error):
        inputs.proven_steps(pins=PIN, target="databricks")
