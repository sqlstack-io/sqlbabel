"""Constants of the BigQuery case-mapping set builder."""

from __future__ import annotations

from pathlib import Path

DUCKDB_UNICODE: str = "15.1.0"
LATEST_UNICODE: str = "18.0.0"
UCD_URL: str = "https://www.unicode.org/Public/{version}/ucd/{name}"
UNICODE_DATA: str = "UnicodeData.txt"
SPECIAL_CASING: str = "SpecialCasing.txt"
NORMALIZATION_PROPS: str = "DerivedNormalizationProps.txt"
CASE_FOLDING: str = "CaseFolding.txt"
ASCII_END: int = 0x80
PINNED_SHA256: dict[tuple[str, str], str] = {
    (DUCKDB_UNICODE, UNICODE_DATA): (
        "2fc713e6a31a87c4850a37fe2caffa4218180fadb5de86b43a143ddb4581fb86"
    ),
    (LATEST_UNICODE, UNICODE_DATA): (
        "0736451de439ae7baf1425136617da495e09ee5afbe6e394374db7009ea08950"
    ),
    (LATEST_UNICODE, SPECIAL_CASING): (
        "8538dea57c184f1ef3783885ea79677b10f6efa06423717157e63712f14d1ad2"
    ),
    (LATEST_UNICODE, NORMALIZATION_PROPS): (
        "98ac7f67d985fe781e317f6182e885e94cabb0c314769e6dd73e48b226931ccd"
    ),
    (LATEST_UNICODE, CASE_FOLDING): (
        "a004797658a457bec4dc11683e39f69249ea3b595b752dbea6721c4c9f587b0d"
    ),
}
CAPITAL_SIGMA: int = 0x03A3
COMBINING_FIELD: int = 3
DECOMPOSITION_FIELD: int = 5
UPPER_FIELD: int = 12
LOWER_FIELD: int = 13
HEX_BASE: int = 16
MAPPING_FIELD: int = 2
NO_COMBINING_CLASS: str = "0"
NFKC_QUICK_CHECK: str = "NFKC_QC"
NFKC_CASE_FOLD: str = "NFKC_CF"
QUICK_CHECK_MAYBE: str = "M"
QUICK_CHECK_UNSTABLE: frozenset[str] = frozenset({"N", "M"})
FULL_CASE_FOLDS: frozenset[str] = frozenset({"C", "F"})
TARGET: Path = Path(
    "crates/sqlbabel-convert/src/bigquery/conversion/_helpers/functions/case_sets.rs"
)
QUICK_CHECK_TARGET: Path = Path(
    "crates/sqlbabel-convert/src/bigquery/conversion/_helpers/functions/quick_check_sets.rs"
)
QUICK_CHECK_HEADER: str = (
    "//! Characters each Unicode normalization form may change, reorder or compose, from "
    "scripts/build_bigquery_case_sets.py (Unicode {latest} quick check properties and combining "
    "classes).\n"
)
HEADER: str = (
    "//! Characters BigQuery cases or normalizes unlike DuckDB, from "
    "scripts/build_bigquery_case_sets.py (Unicode {latest} SpecialCasing and normalization "
    "properties, simple mappings changed and characters NFC reads added since {base}).\n"
)
