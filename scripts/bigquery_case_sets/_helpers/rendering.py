"""Rendering the case sets as the Rust file the UPPER and LOWER guards read."""

from __future__ import annotations

from pathlib import Path

from scripts.bigquery_case_sets._helpers.unicode import (
    case_sets,
    casefold_special,
    compatibility_special,
    folded_into_ascii,
    normalized_since,
    quick_check_unstable,
    ranges,
)
from scripts.bigquery_case_sets.constants import (
    DUCKDB_UNICODE,
    HEADER,
    LATEST_UNICODE,
    QUICK_CHECK_HEADER,
)


def rust_ranges(*, name: str, doc: str, points: set[int]) -> str:
    """A Rust constant of inclusive code point ranges."""
    lines: list[str] = [f"/// {doc}", f"pub(crate) const {name}: &[(u32, u32)] = &["]
    lines += [f"    (0x{low:04X}, 0x{high:04X})," for low, high in ranges(points)]
    return "\n".join([*lines, "];", ""])


def sets_text(ucd: Path) -> str:
    """The generated Rust file of the case-mapping sets."""
    upper, lower = case_sets(ucd=ucd, base=DUCKDB_UNICODE, latest=LATEST_UNICODE)
    return "\n".join(
        [
            HEADER.format(base=DUCKDB_UNICODE, latest=LATEST_UNICODE),
            rust_ranges(
                name="UPPER_SPECIAL",
                doc="Characters whose BigQuery UPPER differs from DuckDB's upper.",
                points=upper,
            ),
            rust_ranges(
                name="LOWER_SPECIAL",
                doc="Characters whose BigQuery LOWER differs from DuckDB's lower.",
                points=lower,
            ),
            rust_ranges(
                name="NFC_ADDED",
                doc=(
                    "Characters added since DuckDB's Unicode that BigQuery's NFC may reorder, "
                    "compose or decompose."
                ),
                points=normalized_since(ucd=ucd, base=DUCKDB_UNICODE, latest=LATEST_UNICODE),
            ),
            rust_ranges(
                name="FOLDED_INTO_ASCII",
                doc=(
                    "Characters whose NFKC case folding holds ASCII or nothing, or that may "
                    "compose with the character before them."
                ),
                points=folded_into_ascii(ucd=ucd, latest=LATEST_UNICODE),
            ),
            rust_ranges(
                name="NFKC_SPECIAL",
                doc=(
                    "Characters NFKC maps unlike NFC: their compatibility decomposition differs "
                    "from their canonical one."
                ),
                points=compatibility_special(ucd=ucd, latest=LATEST_UNICODE),
            ),
            rust_ranges(
                name="CASEFOLD_SPECIAL",
                doc="Characters whose BigQuery case folding differs from DuckDB's lower.",
                points=casefold_special(ucd=ucd, base=DUCKDB_UNICODE, latest=LATEST_UNICODE),
            ),
        ]
    )


def quick_check_text(ucd: Path) -> str:
    """The generated Rust file of the characters each normalization form may change."""
    return "\n".join(
        [
            QUICK_CHECK_HEADER.format(latest=LATEST_UNICODE),
            *(
                rust_ranges(
                    name=f"{form}_UNSTABLE",
                    doc=(
                        f"Characters {form} may change, reorder or compose: {form}_QC No or "
                        "Maybe, or a combining class."
                    ),
                    points=quick_check_unstable(ucd=ucd, latest=LATEST_UNICODE, form=form),
                )
                for form in ("NFC", "NFKC", "NFD", "NFKD")
            ),
        ]
    )
