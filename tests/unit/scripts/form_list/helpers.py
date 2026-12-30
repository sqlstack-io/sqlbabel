"""A small repository tree with a valid form list, and one edit applied to it."""

from __future__ import annotations

from pathlib import Path

from scripts.form_list.constants import CATALOGUES
from scripts.form_list.main.check import run_form_list_check

FORMS: str = "coverage/forms/forms.toml"
FEATURES: str = "coverage/forms/features/duckdb.toml"
CATALOGUE: str = "coverage/syntax-duckdb/catalogue/functions.toml"
_FORMS_TEXT: str = """types_entry = "Types"
[totals]
forms = 2
snowflake = { listed = 0, refused = 0 }
databricks = { listed = 0, refused = 0 }
bigquery = { listed = 0, refused = 0 }
postgres = { listed = 0, refused = 0 }
clickhouse = { listed = 0, refused = 0 }
duckdb = { listed = 2, refused = 1 }
[refusals]
admin = "Runs the server"
[[group]]
id = "numbers"
forms = 2
[[form]]
name = "Add"
group = "numbers"
origin = "snowflake"
tested_on = "duckdb"
[[form]]
name = "Divide"
group = "numbers"
origin = "snowflake"
tested_on = "duckdb"
"""
_FEATURES_TEXT: str = """[listed]
"dd.add" = ["Add"]
"dd.integer" = ["Types"]
[refused]
"dd.checkpoint" = "admin"
"""
_CATALOGUE_TEXT: str = """[[form]]
id = "dd.add"
status = "catalogued"
[[form]]
id = "dd.integer"
status = "catalogued"
[[form]]
id = "dd.checkpoint"
status = "catalogued"
[[form]]
id = "dd.old-add"
status = "absent_from_source"
"""


def check_after(*, root: Path, path: str, old: str, new: str) -> int:
    """Write the valid tree under `root`, replace `old` with `new` in `path`, and run the check."""
    files: dict[str, str] = {
        f"coverage/forms/features/{warehouse}.toml": "[listed]\n[refused]\n"
        for warehouse in CATALOGUES
    } | {
        FORMS: _FORMS_TEXT,
        FEATURES: _FEATURES_TEXT,
        CATALOGUE: _CATALOGUE_TEXT,
        "coverage/forms/spellings.toml": '[[spelling]]\nform = "Divide"\n',
    }
    assert old in files[path], f"{old!r} is not in {path}"
    files[path] = files[path].replace(old, new, 1)
    for name, text in files.items():
        file: Path = root / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")
    return run_form_list_check(["--root", str(root)])
