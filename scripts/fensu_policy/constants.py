"""The dialects, roles and front doors the layout rules check names against, and their options."""

from __future__ import annotations

import re

from fensu import RuleOption

CRATE_PREFIX: str = "sqlbabel"
CRATE_SEPARATOR: str = "-"
SCRIPT_SEPARATOR: str = "_"
PYTHON_SUFFIX: str = ".py"
PRODUCT_ROOT: str = "crates"
TOOLS_ROOT: str = "tools"
TOOL_SUFFIX: str = "check"
SHARED_SYNTAX_CRATE: str = "sqlbabel-syntax"
SYNTAX_ROLE: str = "syntax"
DIALECT_ENUM: str = "Dialect"
CATALOG_WORD: str = "catalog"
RUNTIME_DEPENDENCY_KINDS: frozenset[str] = frozenset({"normal", "build"})
VARIANT_SEPARATOR: str = "="
MIN_CRATE_NAME_PARTS: int = 2
MAX_NAMED_DIALECTS: int = 1
NESTED_PATH_PARTS: int = 2
ENUM_BODY: str = r"\benum\s+{name}\b[^{{]*\{{(?P<body>[^}}]*)\}}"
VARIANT: re.Pattern[str] = re.compile(r"^\s*(?:#\[[^\]]*\]\s*)*([A-Z][A-Za-z0-9]*)\b", re.MULTILINE)
LEXEME_START: re.Pattern[str] = re.compile(r"""//|/\*|b?r#*"|b?"|b?'""")
BLOCK_COMMENT_MARK: re.Pattern[str] = re.compile(r"/\*|\*/")
RAW_STRING_START: re.Pattern[str] = re.compile(r'b?r(#*)"')
QUOTED_STRING: re.Pattern[str] = re.compile(r'b?"(?:\\.|[^"\\])*"', re.DOTALL)
CHAR_LITERAL: re.Pattern[str] = re.compile(
    r"b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^\\'\n])'"
)
IDENTIFIER_CHARACTER: re.Pattern[str] = re.compile(r"\w")
BLOCK_COMMENT_OPEN: str = "/*"
LINE_COMMENT_OPEN: str = "//"
SOURCE_ROOT: str = "src"
RUST_SUFFIX: str = ".rs"
RUST_NAME_SEPARATOR: str = "_"
FEATURES_TABLE: str = "features"
DEPENDENCIES_TABLE: str = "dependencies"
OPTIONAL_KEY: str = "optional"
DEFAULT_FEATURE: str = "default"
DEPENDENCY_FEATURE_PREFIX: str = "dep:"
FEATURE_SEPARATOR: str = "/"
WEAK_FEATURE_MARK: str = "?"
CFG_WORD: str = "cfg"
CFG_FEATURE: re.Pattern[str] = re.compile(r'\bfeature\s*=\s*"([^"]+)"')
ATTRIBUTE_LINE: re.Pattern[str] = re.compile(r"^\s*#!?\[.*\]\s*$")
DIALECT_VARIANT_PATH: str = r"\b[A-Za-z]*{enum}::({variant})\b"
DIALECT_MODULE_PATH: str = r"(::\s*{dialect}\b|\b{dialect}\s*::)"
QUALIFIED_MODULE_PATH: str = r"::\s*{dialect}\b"
LOCAL_MODULE: str = r"\bmod\s+{dialect}\b"
USE_STATEMENT: re.Pattern[str] = re.compile(r"\buse\b([^;]*);")
BOUND_NAME: str = r"\b{dialect}\b(?!\s*::)"
EXTERNAL_CRATE_USE: str = r"(?:::)?\s*{dialect}\s*"
MODULE_DECLARATION: str = r"(?:^|\])\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+{dialect}\s*;\s*$"
PROFILE_NAME_CALLS: tuple[re.Pattern[str], ...] = (
    re.compile(r"\w*profile(?:\s*\(\s*\))?\s*\.\s*name\s*\(\s*\)"),
    re.compile(r"\bDialectProfile\s*::\s*name\s*\("),
)
DIALECT_PROFILE_CONSTANT: str = r"\b(?:{dialects})_PROFILE\b"
CONVERSION_FIELDS: tuple[str, ...] = (
    "holding",
    "typed_leaves",
    "decimal_leaves",
    "untainted",
    "sourced",
    "utc_offset",
    "declared_offsets",
    "widened",
    "suffixed",
)
CONVERSION_FIELD_READ: re.Pattern[str] = re.compile(
    r"\.\s*(?:{fields})\b(?!\s*\()".format(fields="|".join(CONVERSION_FIELDS))
)
COLUMN_SPEC_BRACE: re.Pattern[str] = re.compile(r"\bColumnSpec\s*(?:::\s*<[^{}]*>\s*)?\{")
TYPE_DECLARATION_WORDS: frozenset[str] = frozenset({"impl", "struct", "enum", "trait", "for"})
REST_PATTERN_END: re.Pattern[str] = re.compile(r"(?:^|,)\s*\.\.\s*$")
PATTERN_FOLLOWER: re.Pattern[str] = re.compile(r"\s*(?:=>|=(?!=)|:(?!:)|\||if\b)")
CONVERSION_FIELD_BINDING: re.Pattern[str] = re.compile(
    r"\s*(?:ref\s+)?(?:mut\s+)?(?:{fields})\s*(?::(?!:)|$)".format(
        fields="|".join(CONVERSION_FIELDS)
    )
)
OPENING_BRACKETS: str = "([{"
CLOSING_BRACKETS: str = ")]}"
FIELD_SEPARATOR: str = ","

DEFAULT_DIALECTS: tuple[str, ...] = (
    "snowflake",
    "duckdb",
    "postgres",
    "sqlite",
    "bigquery",
    "databricks",
    "clickhouse",
    "sqlserver",
)

DIALECTS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="dialects",
    default=DEFAULT_DIALECTS,
    description="Every SQL dialect SQLBabel names, as it appears in crate and script names.",
)

DEFAULT_ROLES: tuple[str, ...] = (
    "syntax",
    "tokenize",
    "parse",
    "semantics",
    "types",
    "blocks",
    "rules",
    "convert",
    "format",
    "lint",
    "fingerprint",
    "compare",
    "diagnostics",
    "evidence",
    "policy",
    "python",
    "core",
    "derive",
    "tree",
    "read",
    "write",
)

ROLES: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="roles",
    default=DEFAULT_ROLES,
    description="The roles a product crate name may start with, after sqlbabel-.",
)

DEFAULT_FRONT_DOORS: tuple[str, ...] = (
    "sqlbabel",
    "sqlbabel-python",
    "sqlbabel-parse",
    "sqlbabel-write",
)

FRONT_DOORS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="front_doors",
    default=DEFAULT_FRONT_DOORS,
    description=(
        "Crates that dispatch over every dialect, so they may depend on dialect-named crates "
        "without naming a dialect. Development checks under tools/ always may."
    ),
)

DEFAULT_DIALECT_VARIANTS: tuple[str, ...] = (
    "snowflake=Snowflake",
    "duckdb=DuckDB",
    "postgres=PostgreSQL",
    "sqlite=SQLite",
    "bigquery=BigQuery",
    "databricks=Databricks",
    "clickhouse=ClickHouse",
    "sqlserver=SqlServer",
)

DIALECT_VARIANTS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="dialect_variants",
    default=DEFAULT_DIALECT_VARIANTS,
    description="The Dialect enum variant that stands for each dialect, as dialect=Variant.",
)

NAMED_DIRECTORIES: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="named_directories",
    default=("scripts", "tests/unit/scripts"),
    description="Directories whose entries must name every dialect they are specific to.",
)

SHARED_SYNTAX_MODULES: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="shared_syntax_modules",
    default=("lib", "expressions", "functions", "guard", "lossless", "tokens", "traversal"),
    description=(
        "The only top-level modules and test folders the shared sqlbabel-syntax crate may hold: "
        "the tree, tokens, spans and diagnostics every dialect parser builds on."
    ),
)

DIALECT_REGISTRIES: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="dialect_registries",
    default=("crates/sqlbabel-semantics/src/dialects",),
    description=(
        "Folders that map each dialect to its folder's code. Their lines may name a dialect "
        'when a #[cfg(feature = "<dialect>")] attribute gates the line or sits directly above it.'
    ),
)

BLOCKS_CRATE: str = "sqlbabel_blocks"
BLOCKS_CRATE_PATH: str = "crates/sqlbabel-blocks/src"
MAIN_MODULE_PARTS: int = 2
BLOCKS_MAIN_FOLDER: str = "main"
BUILDING_BLOCK_CALL: str = "building_block("

DEFAULT_WRITER_ROOTS: tuple[str, ...] = ("crates/sqlbabel-convert/src/duckdb",)
WRITER_FIXTURES: str = "crates/sqlbabel-convert/src/duckdb/conversion/tests/"

WRITER_ROOTS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="writer_roots",
    default=DEFAULT_WRITER_ROOTS,
    description=(
        "Folders of writer code, which lowers named steps and DuckDB nodes and never expands a "
        "reader's building block itself."
    ),
)

STEP_SHIMS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="step_shims",
    default=(),
    description=(
        "Writer files still allowed to import building-block expansions until their family's "
        "reader emits step nodes. The list only shrinks: a file that no longer imports one fails."
    ),
)

FORMULA_MATCHERS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="formula_matchers",
    default=(),
    description=(
        "Writer files still allowed to match the reader's DuckDB formulas or hold copies of their "
        "text, until each family moves to named steps. The list only shrinks: a file that no "
        "longer matches one fails."
    ),
)

FORMULA_CALL: re.Pattern[str] = re.compile(
    r"\b(?:matches_formula|formula_tree|formula|bound_operands)\s*\("
)
BINDER_DEFINITION: re.Pattern[str] = re.compile(r"\bfn\s+(?:operands|bind)\s*<'")
BINDER_IMPORT: re.Pattern[str] = re.compile(
    r"(?:^|::)(?:steps|recognition|bound_operands)::(?:\{[^}]*?\b)?(?:operands|site_message|parsed_expression|bound_operands)(?:as\w+)?\b"
)
DUCKDB_IDIOM: re.Pattern[str] = re.compile(
    r"\blambda\s+\w+\s*:|\b(?:list_\w+|regexp_full_match)\s*\("
)
QUOTED_SPAN: re.Pattern[str] = re.compile(r"`[^`\n]*`")

UNREGISTERED_BLOCKS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="unregistered_blocks",
    default=(),
    description=(
        "Building-block constants the reader records that are no registered step's block yet. "
        "A new block must be a step's; the list only shrinks as blocks become steps or go."
    ),
)

HELPER_MACRO_VERSIONS: RuleOption[tuple[str, ...]] = RuleOption.string_list(
    name="helper_macro_versions",
    default=(),
    description=(
        "Helper-macro version constants the reader registers, none of them a step yet. A new "
        "version is new reader emulation; the list only shrinks as macros become steps or go."
    ),
)

BLOCK_RECORD: re.Pattern[str] = re.compile(r"\bbuilding_block\(\s*([A-Z][A-Z0-9_]*)\s*\)")
STEP_BLOCK: re.Pattern[str] = re.compile(r"\bblock:\s*([A-Z][A-Z0-9_]*)\b")
HELPER_MACRO_NAME: re.Pattern[str] = re.compile(r"\bname:\s*([A-Z][A-Z0-9_]*_V\d+)\b")
STEP_DEFINITIONS: str = "crates/sqlbabel-blocks/src/steps/_helpers/"
HELPER_MACRO_REGISTRY: str = "crates/sqlbabel-blocks/src/macros/_helpers/registry.rs"
