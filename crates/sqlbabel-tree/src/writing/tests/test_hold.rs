use crate::operations::main::sql::with_names::with_names;
use crate::operations::models::{FloatWidth, Operation, Replaces, WorkedOut};
use crate::tree::models::Node;
use crate::writing::constants::MAX_ADDED_CHARACTERS;
use crate::writing::main::write_sql::write_sql;
use crate::writing::models::Piece::{Name, Operand, Sql};
use crate::writing::models::{Recipes, Warehouse};
use crate::writing::tests::helpers::{column, divide, nested};
use crate::writing::tests::test_types::HoldTestCase;

#[test]
fn given_a_recipe_that_repeats_an_operand_when_it_is_a_calculation_or_a_long_name_then_it_is_written_once()
 {
    let long = || column("a_column_with_a_long_name");
    let replaced = Node::Operation {
        operation: Operation::FloatReplace {
            width: FloatWidth::Double,
            replaces: Replaces::Nan,
            worked_out: WorkedOut::WhenNeeded,
        },
        operands: vec![divide(long(), column("b")), column("b")],
    };
    let past_limit = "a".repeat(MAX_ADDED_CHARACTERS);
    let test_cases = [
        HoldTestCase {
            description: "a column is repeated",
            node: divide(long(), column("b")),
            expected_sql: r#""a_column_with_a_long_name"/"b"+"a_column_with_a_long_name""#.to_owned(),
        },
        HoldTestCase {
            description: "a column whose name makes the recipe too long is held",
            node: divide(column(&past_limit), column("b")),
            expected_sql: format!(r#"work_each_out_once("{past_limit}","b":l/r+l)"#),
        },
        HoldTestCase {
            description: "a calculation is held",
            node: divide(divide(long(), column("b")), column("b")),
            expected_sql: r#"work_each_out_once(("a_column_with_a_long_name"/"b"+"a_column_with_a_long_name"),"b":l/r+l)"#.to_owned(),
        },
        HoldTestCase {
            description: "a calculation is repeated where holding it is longer",
            node: nested(2),
            expected_sql: r#"("a"/"b"+"a")/"b"+("a"/"b"+"a")"#.to_owned(),
        },
        HoldTestCase {
            description: "a replacement works its second operand out only where needed",
            node: replaced,
            expected_sql: r#"("a_column_with_a_long_name"/"b"+"a_column_with_a_long_name")/"b"+("a_column_with_a_long_name"/"b"+"a_column_with_a_long_name")"#.to_owned(),
        },
    ];
    let recipes = Recipes {
        operation: |_| Some(vec![Operand(0), Sql("/"), Operand(1), Sql("+"), Operand(0)]),
        both_sides: None,
        hold: Some(|_, recipe| {
            let mut pieces = vec![
                Sql("work_each_out_once("),
                Operand(0),
                Sql(","),
                Operand(1),
                Sql(":"),
            ];
            pieces.extend(with_names(recipe, ["l", "r"].map(Sql)));
            pieces.push(Sql(")"));
            pieces
        }),
    };

    for test_case in test_cases {
        assert_eq!(
            write_sql(&test_case.node, Warehouse::DuckDb, recipes),
            Ok(test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_an_operand_that_uses_a_recipes_own_name_when_held_then_the_recipe_takes_another() {
    let over = |left: Node, right: &str| divide(divide(left, column("b")), column(right));
    let test_cases = [
        HoldTestCase {
            description: "no operand uses the names",
            node: over(column("a"), "b"),
            expected_sql: r#"{("a"/"b"+"a"*"a")=l$,"b"=r$}l$/r$+l$*l$"#.to_owned(),
        },
        HoldTestCase {
            description: "a column is called the same in capitals",
            node: over(column("a"), "L$"),
            expected_sql: r#"{("a"/"b"+"a"*"a")=l$1,"L$"=r$1}l$1/r$1+l$1*l$1"#.to_owned(),
        },
        HoldTestCase {
            description: "the next name is used too",
            node: over(column("R$"), "l$1"),
            expected_sql: r#"{("R$"/"b"+"R$"*"R$")=l$2,"l$1"=r$2}l$2/r$2+l$2*l$2"#.to_owned(),
        },
        HoldTestCase {
            description: "the left operand is held as well",
            node: divide(over(column("a"), "b"), column("c")),
            expected_sql:
                r#"{({("a"/"b"+"a"*"a")=l$,"b"=r$}l$/r$+l$*l$)=l$1,"c"=r$1}l$1/r$1+l$1*l$1"#
                    .to_owned(),
        },
    ];
    let recipes = Recipes {
        operation: |_| {
            Some(vec![
                Operand(0),
                Sql("/"),
                Operand(1),
                Sql("+"),
                Operand(0),
                Sql("*"),
                Operand(0),
            ])
        },
        both_sides: None,
        hold: Some(|_, recipe| {
            let mut pieces = vec![
                Sql("{"),
                Operand(0),
                Sql("="),
                Name("l$"),
                Sql(","),
                Operand(1),
                Sql("="),
                Name("r$"),
                Sql("}"),
            ];
            pieces.extend(with_names(recipe, ["l$", "r$"].map(Name)));
            pieces
        }),
    };

    for test_case in test_cases {
        assert_eq!(
            write_sql(&test_case.node, Warehouse::Snowflake, recipes),
            Ok(test_case.expected_sql),
            "{}",
            test_case.description
        );
    }
}
