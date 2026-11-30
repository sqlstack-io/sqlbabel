"""Pinned ClickHouse sources and the rules that turn them into catalogue forms."""

from __future__ import annotations

import re

CLICKHOUSE_RELEASE: str = "26.1.12.23"
CLICKHOUSE_REPO: str = "ClickHouse/ClickHouse"
CLICKHOUSE_TAG: str = f"v{CLICKHOUSE_RELEASE}-stable"
CLICKHOUSE_COMMIT: str = "e5aa07a1b9a49d30966e78eb92221c0e9225c50e"
DOCS_REPO: str = "ClickHouse/clickhouse-docs"
DOCS_COMMIT: str = "959a114449501f755223196bd7296c0f36abe858"
ENGINE_IMAGE: str = f"clickhouse/clickhouse-server:{CLICKHOUSE_RELEASE}"
ENGINE_DIGEST: str = "sha256:97507649d69317701a18907a9679b0bc717e66f72de63bee3f7abb6fc1d9f588"
ENGINE_LABEL: str = f"ClickHouse {CLICKHOUSE_RELEASE} (open-source server, {ENGINE_IMAGE})"

API_TREE: str = "https://api.github.com/repos/{repo}/git/trees/{commit}:{path}?recursive=1"
RAW_FILE: str = "https://raw.githubusercontent.com/{repo}/{commit}/{path}"
USER_AGENT: str = "sqlbabel-syntax-catalogue/1"
FETCH_TIMEOUT_SECONDS: int = 120
FETCH_WORKERS: int = 4
FETCH_ATTEMPTS: int = 4
FETCH_PAUSE_SECONDS: float = 0.2
UTC_FORMAT: str = "%Y-%m-%dT%H:%M:%SZ"
FETCH_RECORD: str = "fetch.json"
CLICKHOUSE_DIR: str = "clickhouse"
DOCS_SITE_DIR: str = "docs-site"
FUNCTIONS_FILE: str = "functions.jsonl"
GIT_BLOB_HEADER: str = "blob {size}\0"
GIT_BLOB: str = "blob"

REFERENCE_DIR: str = "docs/en/sql-reference"
REFERENCE_SUFFIXES: tuple[str, ...] = (".md", ".mdx")
SITE: str = "https://clickhouse.com/docs"
STATEMENT_PAGES: tuple[str, ...] = (
    "statements/",
    "dictionaries/",
    "distributed-ddl",
    "operators/distributed-ddl",
    "transactions",
    "operators/",
)
SOURCE_TREES: tuple[tuple[str, re.Pattern[str]], ...] = (
    (REFERENCE_DIR, re.compile(r".*\.mdx?$")),
    (
        "src/Parsers",
        re.compile(
            r"(?:Access/)?Parser\w*\.cpp|CommonParsers\.h|Lexer\.h|ExpressionListParsers\.cpp"
            r"|ExpressionElementParsers\.cpp|ASTSystemQuery\.h"
        ),
    ),
    ("src/Access/Common", re.compile(r"AccessType\.h")),
    ("src/DataTypes", re.compile(r"[^/]+\.cpp")),
)
DOCS_SITE_FILES: tuple[str, ...] = (
    "package.json",
    "scripts/copy-clickhouse-repo-docs.sh",
    "scripts/settings/autogenerate-settings.sh",
    "scripts/settings/generate-functions.sql",
    "scripts/settings/generate-aggregate-functions.sql",
)
GENERATOR_SCRIPT: str = "scripts/settings/autogenerate-settings.sh"
FUNCTION_COLUMNS: tuple[str, ...] = (
    "name",
    "is_aggregate",
    "case_insensitive",
    "alias_to",
    "categories",
    "syntax",
    "introduced_in",
    "description",
)
FUNCTIONS_QUERY: str = (
    "SELECT " + ", ".join(FUNCTION_COLUMNS) + " FROM system.functions ORDER BY name "
    "FORMAT JSONEachRow"
)
VERSION_QUERY: str = "SELECT version()"
DOCKER_RUN: tuple[str, ...] = (
    "run",
    "--rm",
    "--network",
    "none",
    "--entrypoint",
    "clickhouse",
)
LOCAL_COMMAND: tuple[str, ...] = ("local", "--query")

FORM_PREFIX: str = "ch"
FAMILIES: tuple[str, ...] = (
    "query",
    "dml",
    "ddl",
    "transaction_session",
    "security_admin",
    "utility",
    "functions",
    "expressions",
)
QUERY: str = "query"
DML: str = "dml"
DDL: str = "ddl"
SESSION: str = "transaction_session"
SECURITY: str = "security_admin"
UTILITY: str = "utility"
FUNCTIONS: str = "functions"
EXPRESSIONS: str = "expressions"
STATEMENT_FAMILIES: frozenset[str] = frozenset({QUERY, DML, DDL, SESSION, SECURITY, UTILITY})
SOURCE_PREFIX: str = "doc."
PATH_SEPARATOR: str = "/"
FAMILY_BY_PREFIX: dict[str, str] = {
    "statements/": UTILITY,
    "statements/select": QUERY,
    "statements/insert-into": DML,
    "statements/delete": DML,
    "statements/update": DML,
    "statements/alter/update": DML,
    "statements/alter/delete": DML,
    "statements/alter/apply-deleted-mask": DML,
    "statements/create": DDL,
    "statements/alter": DDL,
    "statements/drop": DDL,
    "statements/rename": DDL,
    "statements/exchange": DDL,
    "statements/attach": DDL,
    "statements/detach": DDL,
    "statements/undrop": DDL,
    "statements/truncate": DDL,
    "statements/set": SESSION,
    "statements/use": SESSION,
    "statements/grant": SECURITY,
    "statements/revoke": SECURITY,
    "statements/check-grant": SECURITY,
    "statements/set-role": SECURITY,
    "statements/execute_as": SECURITY,
    "statements/move": SECURITY,
    "statements/create/user": SECURITY,
    "statements/create/role": SECURITY,
    "statements/create/row-policy": SECURITY,
    "statements/create/quota": SECURITY,
    "statements/create/settings-profile": SECURITY,
    "statements/create/masking-policy": SECURITY,
    "statements/alter/user": SECURITY,
    "statements/alter/role": SECURITY,
    "statements/alter/row-policy": SECURITY,
    "statements/alter/quota": SECURITY,
    "statements/alter/settings-profile": SECURITY,
    "statements/alter/masking-policy": SECURITY,
    "transactions": SESSION,
    "distributed-ddl": DDL,
    "dictionaries": DDL,
    "functions/": FUNCTIONS,
    "aggregate-functions/": FUNCTIONS,
    "table-functions/": FUNCTIONS,
    "window-functions/": FUNCTIONS,
    "data-types/": EXPRESSIONS,
    "operators/": EXPRESSIONS,
    "operators/distributed-ddl": DDL,
    "syntax": EXPRESSIONS,
    "formats": EXPRESSIONS,
    "datalakes": UTILITY,
    "index": UTILITY,
}
SLUG_PREFIXES: dict[str, str] = {
    "statements/": "",
    "aggregate-functions/reference/": "aggregate/",
    "aggregate-functions/": "aggregate/",
    "table-functions/": "table/",
    "window-functions/": "window/",
    "data-types/": "type/",
    "functions/": "",
    "operators/": "operator/",
}
SLUG_SUFFIX: str = "-functions"

FRONT_MATTER: re.Pattern[str] = re.compile(r"\A---\n(.*?)\n---\n", re.S)
FRONT_TITLE: re.Pattern[str] = re.compile(r"^title:\s*(.*?)\s*$", re.M)
FRONT_SLUG: re.Pattern[str] = re.compile(r"^slug:\s*(.*?)\s*$", re.M)
HEADING: re.Pattern[str] = re.compile(r"^(#{1,6})\s+(.*?)\s*$")
HEADING_ANCHOR: re.Pattern[str] = re.compile(r"\s*\{#[^}]*\}\s*$")
FENCE: re.Pattern[str] = re.compile(r"^(\s*)(```+|~~~+)\s*([\w+-]*)(.*)$")
FENCE_TITLE: re.Pattern[str] = re.compile(r"title=[\"']([^\"']*)[\"']")
SYNTAX_LABEL: re.Pattern[str] = re.compile(
    r"(?i)^\s*(?:\*\*)?\s*syntax\s*(?:\*\*)?\s*:?\s*(?:\*\*)?\s*$"
)
SYNTAX_WORD: re.Pattern[str] = re.compile(r"(?i)\bsyntax\b")
SYNTAX_LEAD: re.Pattern[str] = re.compile(r"(?i)\bsyntax\b[^.]*:\s*$")
BARE_CALL: re.Pattern[str] = re.compile(r"^\s*[A-Za-z_]\w*\(.*\)\s*;?\s*$")
INLINE_SYNTAX: re.Pattern[str] = re.compile(
    r"^\s*(?:[-*]\s+)?`(?P<code>[^`]+)`\s*(?:(?P<described>[\u2013-]\s+\S.*)|[.:]?)$"
)
INLINE_LANG: str = "inline"
INLINE_STATEMENT: re.Pattern[str] = re.compile(r"^(?:[A-Z]{2,}\b|\[)")
OPERATOR_PAGES: str = "operators/"
QUERY_LEAD: re.Pattern[str] = re.compile(r"(?i)^\s*(?:select|with|insert|create|set)\b")
EXAMPLE_HEADING: re.Pattern[str] = re.compile(r"(?i)\bexamples?\b|\busage\b")
EXAMPLE_LABEL: re.Pattern[str] = re.compile(
    r"(?i)^\s*(?:\*\*)?\s*(?:examples?|query|result|response|output|for example)\b"
)
SYNTAX_FENCE_LANGS: frozenset[str] = frozenset({"", "sql", "text"})
EXAMPLE_FENCE_TITLES: re.Pattern[str] = re.compile(r"(?i)query|response|result|example|output")
AUTOGENERATED_START: str = "<!--AUTOGENERATED_START-->"
AUTOGENERATED_END: str = "<!--AUTOGENERATED_END-->"
CLOUD_ONLY_BADGE: re.Pattern[str] = re.compile(r"<CloudOnlyBadge\s*/>")
CLOUD_PREVIEW_BADGE: re.Pattern[str] = re.compile(r"<PrivatePreviewBadge\s*/>")
CLOUD_NOT_SUPPORTED_BADGE: re.Pattern[str] = re.compile(r"<CloudNotSupportedBadge\s*/>")
EXPERIMENTAL_BADGE: re.Pattern[str] = re.compile(r"<(?:ExperimentalBadge|BetaBadge)\s*/>")
SYNTAX_NOTATION: re.Pattern[str] = re.compile(
    r"\[[^\[\]\n]*[A-Za-z_][^\[\]\n]*\]|\{[^{}\n]*\|[^{}\n]*\}|\.\.\."
)
RESULT_TABLE: re.Pattern[str] = re.compile(r"[┌│└]")
PROMPT: re.Pattern[str] = re.compile(r"^\s*(?::\)|[a-z0-9-]+ :\)|clickhouse-client|\$ )", re.M)
QUOTED_TEXT: re.Pattern[str] = re.compile(r"'[^'\n]*'|\"[^\"\n]*\"")
BLOCK_DIGEST_WIDTH: int = 12

CATEGORY_ARRAY: re.Pattern[str] = re.compile(r"FUNCTION_CATEGORIES=\((.*?)\)", re.S)
SOURCE_ARRAY: re.Pattern[str] = re.compile(r"insert_src_files=\((.*?)\)", re.S)
DEST_ARRAY: re.Pattern[str] = re.compile(r"insert_dest_files=\((.*?)\)", re.S)
QUOTED_ITEM: re.Pattern[str] = re.compile(r"\"([^\"]+)\"")
DEST_PREFIX: str = "docs/sql-reference/"
AGGREGATE_PAGES: str = "aggregate-functions/reference/"
TABLE_FUNCTION_PAGES: str = "table-functions/"
INDEX_PAGE: str = "index"

UNICODE_ELLIPSIS: str = "\u2026"
ELISION: str = "..."
OPENING: frozenset[str] = frozenset({"[", "{", "("})
CLOSING: frozenset[str] = frozenset({"]", "}", ")"})
DOC_TOKEN: re.Pattern[str] = re.compile(
    r"'(?:[^'\\]|\\.)*'|\"[^\"]*\"|`[^`]*`|<[A-Za-z_][A-Za-z0-9_ ./-]*>|\.\.\.|::|->|<=>|<=|>=|<>|"
    r"!=|==|\|\||[A-Za-z_][A-Za-z0-9_]*|\d+(?:\.\d+)?|\S"
)
WORD: re.Pattern[str] = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
KEYWORD_WORD: re.Pattern[str] = re.compile(r"[A-Z][A-Z0-9_]*")
NAME_WORD: re.Pattern[str] = re.compile(r"[A-Z][A-Za-z0-9_]*[a-z][A-Za-z0-9_]*")
LINE_COMMENT: re.Pattern[str] = re.compile(r"(^|\s)--(?:\s.*)?$|(^|\s)#\s.*$")
STATEMENT_WORD: re.Pattern[str] = re.compile(r"^\s*([A-Z][A-Z_]+)\b")
CHOICE_BAR: str = "|"
OPTIONAL_OPEN: str = "["
CALL_OPEN: str = "("
LINE_STARTERS: tuple[str, ...] = ("(", ",", "{", "|", "[")
KEYWORD_TYPOS: frozenset[str] = frozenset(
    {"and", "as", "by", "from", "in", "into", "not", "on", "or", "to", "where", "with"}
)
QUALIFIER_SLIP: re.Pattern[str] = re.compile(r"\[ (<[^<>]+>) \] \.")
QUALIFIER_READ: str = r"[ \1 . ]"
QUALIFIER_DOT: str = "."
TIGHT_CHOICE_OWNERS: frozenset[str] = frozenset({"", CALL_OPEN})
ANGLE_PLACEHOLDER: re.Pattern[str] = re.compile(r"<(.+)>", re.S)
DEFINITION_HEAD: re.Pattern[str] = re.compile(r"^\s*<?([a-z][A-Za-z0-9_]*)>?\s*::=\s*(.*)$")
CALL_LINE: re.Pattern[str] = re.compile(
    r"^\s*(?!(?:OVER|FILTER|WITHIN|FROM|WINDOW)\b)[A-Za-z_]\w*\("
)
PAIRS: dict[str, str] = {"[": "]", "{": "}", "(": ")"}
NUMBERED_LETTER: re.Pattern[str] = re.compile(r"[A-Z]\d*")

HAND_FILE: str = "hand.toml"
HAND_FORM_KEYS: frozenset[str] = frozenset(
    {"page", "anchor", "kind", "label", "grammar", "basis", "page_sha256"}
)
HAND_PAGE_KEYS: frozenset[str] = frozenset({"page", "status", "reason", "page_sha256"})
HAND_READING_KEYS: frozenset[str] = frozenset({"page", "written", "read", "reason"})
HAND_BLOCK_KEYS: frozenset[str] = frozenset({"block", "read", "reason"})
HAND_CLOUD_KEYS: frozenset[str] = frozenset({"form", "basis", "reason"})
HAND_BASES: frozenset[str] = frozenset({"prose", "table", "list", "example", "heading"})
HAND_KINDS: frozenset[str] = frozenset({"statement", "call", "special"})
READ_SYNTAX: str = "syntax"
BLOCK_READS: frozenset[str] = frozenset({READ_SYNTAX, "not_syntax"})
STATUS_FORMS: str = "forms"
STATUS_NO_SYNTAX: str = "no_syntax_block"
STATUS_OUT_OF_SCOPE: str = "out_of_scope"
PAGE_DISPOSITIONS: frozenset[str] = frozenset({STATUS_NO_SYNTAX, STATUS_OUT_OF_SCOPE})
KIND_STATEMENT: str = "statement"
KIND_SPECIAL: str = "special"
KIND_CALL: str = "call"
DECISION_SYNTAX: str = "the page's Syntax blocks transcribed into the catalogue notation"
DECISION_GENERATED: str = (
    "the page's generated function sections, from system.functions of the pinned server, "
    "transcribed into the catalogue notation"
)
DECISION_HAND: str = "catalogued by hand from {basis}"
DECISION_READING: str = "a syntax line read by hand (hand.toml [[reading]])"
DECISION_BLOCK: str = "a code block read by hand as syntax or as no syntax (hand.toml [[block]])"
DECISION_CLOUD_ONLY: str = (
    "documented for ClickHouse Cloud only; the pinned engine is the open-source server"
)
DECISION_CLOUD_PREVIEW: str = (
    "documented as a private preview of ClickHouse Cloud; the pinned engine is the open-source "
    "server"
)
DECISION_NOT_IN_CLOUD: str = "the page marks syntax that ClickHouse Cloud does not support"
DECISION_EXPERIMENTAL: str = "the page marks syntax as experimental or beta"
DECISION_ALIASES: str = "a documented function alias catalogued as a call of its own name"
FORMS_HEADER: str = (
    "# Documented ClickHouse SQL syntax forms, family {family}; generated by "
    "scripts/build_syntax_catalogue_clickhouse.py."
)
SOURCES_FILE: str = "sources.toml"
INDEXES_FILE: str = "indexes.toml"
CLOUD_FILE: str = "cloud.toml"
CATALOGUE_DIR: str = "catalogue"
DEFINITION_SEPARATOR: str = " ::= "
SYNTAX_ANCHOR: str = "Syntax"
CLOUD_BASIS_PAGE: str = "page badge <CloudOnlyBadge/>"
CLOUD_BASIS_SECTION: str = "section badge <CloudOnlyBadge/> under {heading}"
CLOUD_BASIS_PREVIEW: str = "page badge <PrivatePreviewBadge/> (a ClickHouse Cloud private preview)"

AUDIT_FILE: str = "audit.toml"
KEYWORD_LIST: re.Pattern[str] = re.compile(r"MR_MACROS\((\w+),\s*\"([^\"]+)\"\)")
SYSTEM_TYPES: re.Pattern[str] = re.compile(r"enum class Type\s*:\s*UInt64\s*\{(.*?)\};", re.S)
SYSTEM_ALIAS: re.Pattern[str] = re.compile(r"\{\"([A-Z][A-Z ]+)\",\s*Type::\w+\}")
SYSTEM_SKIPPED: frozenset[str] = frozenset({"UNKNOWN", "END"})
OPERATOR_TABLE: re.Pattern[str] = re.compile(
    r"\{\s*(?:\"([^\"]+)\"|toStringView\(Keyword::(\w+)\))\s*,\s*Operator\(\s*"
    r"(?:\"(\w*)\"|toString\(toStringView\(Keyword::(\w+)\)\))"
)
ACCESS_TYPE: re.Pattern[str] = re.compile(r"^\s*M\((\w+),\s*\"([^\"]*)\"\s*,\s*(\w+)", re.M)
DATA_TYPE_NAME: re.Pattern[str] = re.compile(
    r"register(?:DataType|SimpleDataType|DataTypeCustom|Alias)\(\s*\"([^\"]+)\""
)
GRANT_PAGE: str = "statements/grant"
OPEN_GROUPS: frozenset[str] = frozenset({"[", "{"})
CLOSE_GROUPS: frozenset[str] = frozenset({"]", "}"})
BAR: str = "|"
SYSTEM_WORD: str = "SYSTEM"
KEYWORDS_FILE: str = "src/Parsers/CommonParsers.h"
SYSTEM_FILE: str = "src/Parsers/ASTSystemQuery.h"
SYSTEM_PARSER_FILE: str = "src/Parsers/ParserSystemQuery.cpp"
OPERATORS_FILE: str = "src/Parsers/ExpressionListParsers.cpp"
ACCESS_FILE: str = "src/Access/Common/AccessType.h"
DATA_TYPES_DIR: str = "src/DataTypes"
SOURCE_FILES: tuple[str, ...] = (
    KEYWORDS_FILE,
    SYSTEM_FILE,
    SYSTEM_PARSER_FILE,
    OPERATORS_FILE,
    ACCESS_FILE,
)
DATA_TYPES_KEY: str = "DataTypes_sha256"
REVIEW_TABLES: dict[str, str] = {
    "keyword": "word",
    "sequence": "sequence",
    "operator": "operator",
    "privilege": "privilege",
    "type": "name",
    "block": "block",
}
REVIEW_CATEGORIES: frozenset[str] = frozenset(
    {"undocumented", "prose", "example", "privilege", "not syntax", "notation", "unsupported"}
)
OPERATOR_SYNONYMS: dict[str, str] = {"\u2212": "-"}
SPACE: str = " "
UNDERSCORE: str = "_"
