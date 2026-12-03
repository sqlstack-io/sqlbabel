"""Test types for evidence publishing."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class PublishedBasisTestCase:
    description: str
    phase_basis: str
    account_basis: str
    expected_phase_basis: str
    expected_account_basis: str
