"""How writer code that matches or copies the reader's formulas is found."""

from __future__ import annotations

import pytest

from scripts.fensu_policy._helpers.formula_matching import formula_matching_lines
from scripts.fensu_policy.models import SourceLine
from tests.unit.scripts.fensu_policy._test_types import FormulaMatchingTestCase


@pytest.mark.parametrize(
    "test_case",
    [
        FormulaMatchingTestCase(
            "a formula match fails on its line",
            "fn f() {\n    if !matches_formula(node, &expected)? {\n        return None;\n    }\n}\n",
            (2,),
        ),
        FormulaMatchingTestCase(
            "the formula parser under an alias fails",
            "use super::moments::{formula as formula_tree};\nlet tree = formula_tree(text)?;\n",
            (2,),
        ),
        FormulaMatchingTestCase(
            "a name that only starts with formula passes",
            "let n = formula_cases(x);\nlet m = reformula(y);\n",
            (),
        ),
        FormulaMatchingTestCase(
            "a matcher named in a comment or a message passes",
            '// matches_formula(node, sql)\nlet m = "no matches_formula(node) here";\n',
            (),
        ),
        FormulaMatchingTestCase(
            "importing the binder's operands inside a group fails",
            "use crate::duckdb::conversion::_helpers::databricks::steps::{\n    operands, weekday,\n};\n",
            (1,),
        ),
        FormulaMatchingTestCase(
            "a writer still binding formulas with the shared binder fails",
            "use crate::duckdb::conversion::_helpers::support::recognition::parsed_expression as parse;\n",
            (1,),
        ),
        FormulaMatchingTestCase(
            "importing the shared binder under another name fails",
            "use sqlbabel_blocks::steps::main::bound_operands::bound_operands as bind;\n",
            (1,),
        ),
        FormulaMatchingTestCase(
            "importing another item of the steps module passes",
            "use crate::duckdb::conversion::_helpers::databricks::steps::weekday;\n",
            (),
        ),
        FormulaMatchingTestCase(
            "the binder's own definition fails",
            "fn bind<'a>(node: &'a Value) -> Option<Bound<'a>> {\n    None\n}\n",
            (1,),
        ),
        FormulaMatchingTestCase(
            "a copied DuckDB formula fails on the line its literal opens",
            'let a = 1;\nlet sql = format!(\n    "list_transform([{}], lambda b: b + 1)[1]",\n    x\n);\n',
            (3,),
        ),
        FormulaMatchingTestCase(
            "a raw string holding DuckDB text fails",
            "let sql = r#\"CASE WHEN regexp_full_match(s, 'x') THEN 1 END\"#;\n",
            (1,),
        ),
        FormulaMatchingTestCase(
            "native writer SQL with arrow lambdas passes",
            'let sql = "transform(xs, v -> v + 1)";\nlet ch = "arrayMap(v -> v, xs)";\n',
            (),
        ),
        FormulaMatchingTestCase(
            "a message quoting DuckDB text in backticks passes",
            'let m = "DuckDB reads only `lambda c: ...`";\n',
            (),
        ),
        FormulaMatchingTestCase(
            "a quoted column does not hide the surrounding formula",
            'let sql = "list_sort(`items`)";\n',
            (1,),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_writer_source_when_finding_formula_matching_then_each_matching_line_is_reported(
    test_case: FormulaMatchingTestCase,
) -> None:
    lines: tuple[SourceLine, ...] = formula_matching_lines(source=test_case.source)
    assert tuple(line.line for line in lines) == test_case.expected_lines, test_case.description
