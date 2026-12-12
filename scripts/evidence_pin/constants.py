"""Evidence pin settings."""

from __future__ import annotations

from pathlib import Path

from scripts.evidence_pin.models import RecordedRemoval, RecordedRewrite

PIN_FILE: str = "evidence.toml"
PIN_FILE_KEYS: frozenset[str] = frozenset({"repository", "pins"})
PIN_KEYS: frozenset[str] = frozenset({"commit", "content_sha256"})
SINGLE_PIN_KEYS: frozenset[str] = frozenset({"repository", "commit", "content_sha256"})
DIALECT_PATTERN: str = r"[a-z][a-z0-9_]*"
COMMIT_PATTERN: str = r"[0-9a-f]{40}"
CONTENT_SHA256_PATTERN: str = r"[0-9a-f]{64}"
PLACEHOLDER_COMMIT: str = "0" * 40
EVIDENCE_SCRIPT: Path = Path(__file__).resolve().parents[1] / "evidence.sh"
EVIDENCE_SCRIPT_PREFIX: str = "evidence: "
DEFAULT_CLONE_DIRECTORY: str = ".evidence/clone"
CLONE_ENVIRONMENT: str = "EVIDENCE_DIR"
ROOT_ENVIRONMENT: str = "SQLBABEL_ROOT"
UNPINNED_READ_ENVIRONMENT: str = "EVIDENCE"
EVIDENCE_MAIN_BRANCH: str = "refs/remotes/origin/main"
APPEND_ONLY_FOLDERS: frozenset[str] = frozenset({"receipts", "repeats", "results"})
APPEND_ONLY_NAMES: frozenset[str] = frozenset({"withdrawn.jsonl", "inputs.jsonl"})
ADDED_STATUS: str = "A"
DELETED_STATUS: str = "D"
MODIFIED_STATUS: str = "M"
SHORT_COMMIT: int = 7

QUERY_ID_MASK: RecordedRewrite = RecordedRewrite(
    reason=(
        "Six Snowflake syntax receipts named their own query id in phase_basis. This commit"
        " replaced each id with the SHA-256 the receipt already carried as query_id_sha256, so"
        " the evidence main's head publishes no id. A pin move whose span holds it may differ"
        " from its old pin in exactly these six lines, each from the first SHA-256 to the second"
        " at the same position; every other change to recorded evidence, these files included,"
        " stays append-only. The publisher hashes the query id since, and the coverage check"
        " refuses a published receipt naming one."
    ),
    parent="afd3dcc8c30a12c3b6a22adabf67d31b8ce85199",
    commit="20a0895e9eb7ceb0e47800a090f8290d083f38e4",
    lines={
        "syntax/snowflake/receipts/ddl.jsonl": frozenset(
            {
                (
                    "bd47823a76942396e0bb1cd1aff1ceaec66b85e9264e956c68455358ddc44ce7",
                    "0ba2c11a104be9ed0f8966fb45a157a7be650b62f08dbfe499a68631d86a24d6",
                ),
                (
                    "f3643ba45a1b3e3772a4a5a372b658482ce270755c0a19bd05aa0a21956fa19f",
                    "a02bf53c76dce089bacb662297b35b52d07304f529e0bf8d09b725842077695c",
                ),
            }
        ),
        "syntax/snowflake/receipts/dml.jsonl": frozenset(
            {
                (
                    "44b2f8694bb266083ceb65a9f7ea70206a1347ff3041a0b3a0a127364868f604",
                    "3ad674007bf313fe9cc005f57848fffe54b3ee26f1b78bbd1c7fe27700c950e6",
                ),
                (
                    "5c2a8525041f389f462e7197aa64abf354e9831fb56e864be8e831a7e7fbf193",
                    "c60582706623930404030087f9903ca8d9adfc2bfbef79e7965d6f63e141e4ad",
                ),
                (
                    "d7b949124722c55e39360b9e04ede7249af047076e98aec55f9507682341569e",
                    "d8263b79c19c2d49de6002c0a7d41050e06163560103d9097f33e410074caeb1",
                ),
            }
        ),
        "syntax/snowflake/receipts/security_admin.jsonl": frozenset(
            {
                (
                    "5f21ac576a035c6abe39051673ae077905932a3b477c25c1c9fa1dd3e3bc5f29",
                    "c253075e625f4460548e6394bd22b21b5c94cfa28fb7698c24c23a3b353262f5",
                ),
            }
        ),
    },
)
SHA256SUM_ESCAPES: tuple[tuple[bytes, bytes], ...] = (
    (b"\\", b"\\\\"),
    (b"\n", b"\\n"),
    (b"\r", b"\\r"),
)
SHA256SUM_ESCAPE_FLAG: bytes = b"\\"

INTERVAL_STAND_IN_REMOVAL: RecordedRemoval = RecordedRemoval(
    reason=(
        "This commit removed on purpose one hand-written PostgreSQL case, which multiplied an"
        " integer column by an interval literal to stand in for the literal's integer form,"
        " together with its recorded result and repeat. A pin move whose span holds it may lose"
        " exactly these four files; every other deletion of recorded evidence still fails."
    ),
    parent="60a7b3e976cd3ecfbb14a458e7843f3fb95d20b0",
    commit="504f605d6b14456c64308c9efc5023d985f48e83",
    paths=frozenset(
        {
            "convert/postgres/repeats/fc94b3e2e1896eb8d8bc1ba38023b74d9da4c3b5d38fd4d50fd78f619bf9e88f.arrow",
            "convert/postgres/repeats/fc94b3e2e1896eb8d8bc1ba38023b74d9da4c3b5d38fd4d50fd78f619bf9e88f.json",
            "convert/postgres/results/fc94b3e2e1896eb8d8bc1ba38023b74d9da4c3b5d38fd4d50fd78f619bf9e88f.arrow",
            "convert/postgres/results/fc94b3e2e1896eb8d8bc1ba38023b74d9da4c3b5d38fd4d50fd78f619bf9e88f.json",
        }
    ),
)
