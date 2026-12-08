"""Snowflake DCM DEFINE qualification: the names a case qualifies, and the clauses it reads."""

from __future__ import annotations

SCHEMA_QUALIFIER: str = "d1.s1."

DATABASE_QUALIFIER: str = "d1."

SCHEMA_REFERENCES: tuple[str, ...] = (
    "table_name",
    "ref_table_name",
    "stream_name",
    "network_rule",
    "root_task_name",
    "finalizer_task_name",
    "search_service_name",
    "external_stage_name",
)

DEFINE_QUALIFIED_NAMES: dict[str, tuple[str, str]] = {
    **dict.fromkeys(
        (
            "sf.ddl.create-alert.define-alert",
            "sf.ddl.create-data-metric-function.define-data-metric-function",
            "sf.ddl.create-dynamic-table.define-dynamic-table",
            "sf.ddl.create-file-format.define-file-format",
            "sf.ddl.create-function.define-function",
            "sf.ddl.create-pipe.define-pipe",
            "sf.ddl.create-procedure.define-procedure",
            "sf.ddl.create-semantic-view.define-semantic-view",
            "sf.ddl.create-sequence.define-sequence",
            "sf.ddl.create-stream.define-stream",
            "sf.ddl.create-streamlit.define-streamlit",
            "sf.ddl.create-tag.define-tag",
            "sf.ddl.create-task-graph.define-task-graph",
            "sf.ddl.create-task.define-task",
            "sf.ddl.create-view.define-view",
            "sf.security_admin.create-authentication-policy.define-authentication-policy",
            "sf.security_admin.create-network-rule.define-network-rule",
            "sf.security_admin.create-secret.define-secret",
        ),
        ("name", SCHEMA_QUALIFIER),
    ),
    "sf.ddl.create-table.define-table": ("table_name", SCHEMA_QUALIFIER),
    "sf.ddl.create-stage.define-stage": ("internal_stage_name", SCHEMA_QUALIFIER),
    "sf.ddl.create-schema.define-schema": ("name", DATABASE_QUALIFIER),
    "sf.security_admin.create-database-role.define-database-role": ("name", DATABASE_QUALIFIER),
    "sf.ddl.create-database.define-database": ("", ""),
    "sf.ddl.create-warehouse.define-warehouse": ("", ""),
    "sf.ddl.create-code-bundle.define-code-bundle": ("", ""),
    "sf.security_admin.create-network-policy.define-network-policy": ("", ""),
    "sf.security_admin.create-role.define-role": ("", ""),
    "sf.security_admin.create-share.define-share": ("", ""),
}

DEFINE_FORM_FILLS: dict[str, dict[str, str]] = {
    "sf.ddl.create-task.define-task": {"task_name": "p1"}
}

DEFINE_REFERENCE_CLAUSES: tuple[str, ...] = (
    "AFTER",
    "FINALIZE =",
    "ROOTS = (",
    "FINALIZER =",
    "CORTEX SEARCH SERVICE",
    "REFRESH USING ( DELETE FROM",
)

DEFINE_SECRETS_CLAUSE: str = "SECRETS = ("

DEFINE_REFERENCE_ITEM: str = (
    r"(?:'[^']*'|(?:[A-Za-z_][A-Za-z0-9_$]*\.)*(?:\"[^\"]*\"|[A-Za-z_][A-Za-z0-9_$]*))"
)
