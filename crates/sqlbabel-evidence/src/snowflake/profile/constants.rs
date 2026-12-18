//! A closed grammar for local effect fixtures. Names are unquoted and unqualified, and values are integers or NULL.

/// The schema's tables and views, independent of its generated name.
pub const TABLES_PROBE: &str = "SELECT LOWER(table_name) AS name, LOWER(table_type) AS kind FROM information_schema.tables WHERE table_schema = CURRENT_SCHEMA() ORDER BY 1, 2";

/// No arbitrary expressions, file references, session operations or qualified objects.
pub const LOCAL_STATEMENTS: &str = r"(?ix-u)\A\s*(?:
    CREATE\s+TABLE\s+[a-z][a-z0-9_]*\s*(?:
        \(\s*[a-z][a-z0-9_]*\s+INT(?:\s+(?:NOT\s+NULL|PRIMARY\s+KEY|UNIQUE))?(?:\s*,\s*[a-z][a-z0-9_]*\s+INT)*\s*\)
        |\s+(?:LIKE|CLONE)\s+[a-z][a-z0-9_]*
    )
    |CREATE\s+(?:TABLE|VIEW)\s+[a-z][a-z0-9_]*\s+AS\s+SELECT\s+\*\s+FROM\s+[a-z][a-z0-9_]*
    |ALTER\s+(?:TABLE|VIEW)\s+[a-z][a-z0-9_]*\s+RENAME\s+TO\s+[a-z][a-z0-9_]*
    |ALTER\s+TABLE\s+[a-z][a-z0-9_]*\s+SWAP\s+WITH\s+[a-z][a-z0-9_]*
    |ALTER\s+TABLE\s+[a-z][a-z0-9_]*\s+(?:ADD\s+COLUMN\s+[a-z][a-z0-9_]*\s+INT|DROP\s+COLUMN\s+[a-z][a-z0-9_]*)
    |DROP\s+(?:TABLE|VIEW)\s+[a-z][a-z0-9_]*
    |INSERT\s+INTO\s+[a-z][a-z0-9_]*\s+VALUES\s*\(\s*-?[0-9]+(?:\s*,\s*(?:-?[0-9]+|NULL))*\s*\)
    |UPDATE\s+[a-z][a-z0-9_]*\s+SET\s+[a-z][a-z0-9_]*\s*=\s*(?:-?[0-9]+|NULL)\s+WHERE\s+[a-z][a-z0-9_]*\s*=\s*-?[0-9]+
    |DELETE\s+FROM\s+[a-z][a-z0-9_]*\s+WHERE\s+[a-z][a-z0-9_]*\s*=\s*-?[0-9]+
    |TRUNCATE\s+TABLE\s+[a-z][a-z0-9_]*
)\s*\z";
