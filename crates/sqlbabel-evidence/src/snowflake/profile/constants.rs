//! A closed grammar for local effect fixtures. Names are unquoted and unqualified, and values are integers or NULL.

pub const UNSET_COMMENT: &str = "UNSET COMMENT";
pub const CURRENT_SCHEMA_QUERY: &str = "SELECT CURRENT_SCHEMA()";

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

/// Additional source fixtures. Recording these does not admit them to local script conversion.
pub const SOURCE_STATEMENTS: &str = r"(?i-u)\A(?:
    CREATE (?:OR ALTER )?SEQUENCE @ (?:START = -?[0-9]+ )?INCREMENT = -?[0-9]+(?: ORDER)?
    |ALTER SEQUENCE @ (?:RENAME TO @|SET INCREMENT = -?[0-9]+|SET COMMENT = '[a-z0-9_ ]+'|UNSET COMMENT)
    |DROP SEQUENCE @
    |CREATE (?:OR ALTER )?FUNCTION calc_@\(N NUMBER\) RETURNS NUMBER LANGUAGE SQL AS 'N \+ [0-9]+'
    |CREATE FUNCTION calc_@\(N DOUBLE\) RETURNS DOUBLE LANGUAGE JAVASCRIPT AS 'return N \* [1-9][0-9]*;'
    |CREATE FUNCTION calc_@\(N NUMBER\) RETURNS TABLE \(UNITS NUMBER\) LANGUAGE SQL AS 'SELECT N UNION ALL SELECT N \+ [0-9]+'
    |CREATE FUNCTION calc_@\(N DOUBLE\) RETURNS TABLE \(UNITS DOUBLE\) LANGUAGE JAVASCRIPT AS '\(\{processRow: function\(row, writer, context\) \{writer\.writeRow\(\{UNITS: row\.N \+ [0-9]+\}\);\}\}\)'
    |CREATE FUNCTION calc_@\(N INT\) RETURNS TABLE \(UNITS INT\) LANGUAGE PYTHON RUNTIME_VERSION = '3\.11' HANDLER = 'Rows' AS \$\$class Rows: *\n    def process\(self, n\): yield \(n \+ [0-9]+,\)\$\$
    |CREATE FUNCTION calc_@\(N INT\) RETURNS TABLE \(UNITS INT\) LANGUAGE JAVA HANDLER = 'Rows' AS \$\$class Rows \{public static class Output \{public int UNITS; public Output\(int n\) \{UNITS=n;\}\} public static Class getOutputClass\(\) \{return Output\.class;\} public java\.util\.stream\.Stream<Output> process\(int n\) \{return java\.util\.stream\.Stream\.of\(new Output\(n\+[0-9]+\)\);\}\}\$\$
    |CREATE FUNCTION calc_@\(N INT\) RETURNS INT LANGUAGE SCALA RUNTIME_VERSION = '2\.12' HANDLER = 'Units\.add' AS \$\$object Units \{def add\(n: Int\): Int = n \+ [0-9]+\}\$\$
    |ALTER FUNCTION calc_@\((?:NUMBER|INT)\) RENAME TO calc_@
    |DROP FUNCTION calc_@\(NUMBER\)
    |INSERT INTO @ SELECT (?:[0-9]+, |UNITS, )(?:calc_@\([0-9]+\)|UNITS FROM TABLE\(calc_@\([0-9]+(?:::DOUBLE)?\)\))
    |CREATE (?:OR ALTER )?FILE FORMAT @ TYPE = (?:CSV|JSON|PARQUET)
    |ALTER FILE FORMAT @ (?:RENAME TO @|SET FIELD_DELIMITER = '\|'|SET SKIP_HEADER = 1)
    |DROP FILE FORMAT @
    |CREATE (?:OR ALTER )?STAGE @(?: DIRECTORY = \(ENABLE = TRUE\)| COMMENT = '[a-z0-9_ ]+')?
    |ALTER STAGE @ (?:RENAME TO @|SET COMMENT = '[a-z0-9_ ]+'|SET DIRECTORY = \(ENABLE = TRUE\)|REFRESH)
    |ALTER STAGE @ (?:SET STAGE_UNDROP_RETENTION_TIME_IN_DAYS = 1|UNSET STAGE_UNDROP_RETENTION_TIME_IN_DAYS)
    |(?:UN)?DROP STAGE @
    |COPY INTO \x40@/rows FROM @ FILE_FORMAT = \(TYPE = CSV (?:FIELD_DELIMITER = '\|' )?COMPRESSION = NONE\) SINGLE = TRUE
    |COPY INTO \x40@/@\.csv FROM \(SELECT -?[0-9]+, -?[0-9]+\) FILE_FORMAT = \(TYPE = CSV COMPRESSION = NONE\) SINGLE = TRUE
    |COPY INTO @ FROM \x40@ FILE_FORMAT = \(FORMAT_NAME = '@'\)
    |COPY INTO @ FROM (?:\x40@|\(SELECT \$2::INT, \$1::INT FROM \x40@\))
    |COPY FILES INTO \x40@ FROM \x40@
    |COPY FILES INTO \x40@ FROM \(SELECT FILE_URL, '@\.csv' FROM DIRECTORY\(\x40@\)\)
    |REMOVE \x40@/rows
    |ALTER (?:TABLE|VIEW) @ (?:SET COMMENT = '[a-z0-9_ ]+'|UNSET COMMENT)
    |COMMENT ON (?:TABLE @|COLUMN @\.@) IS '[a-z0-9_ ]+'
    |CREATE OR ALTER VIEW @ AS SELECT \* FROM @
    |CREATE OR ALTER TABLE @ \(@ INT(?:, @ INT)*\)
    |CREATE TABLE @ \(@ INT(?: CONSTRAINT @ PRIMARY KEY)?, @ INT(?: DEFAULT -?[0-9]+|, CONSTRAINT @ PRIMARY KEY \(@\))?\)
    |ALTER TABLE @ (?:ADD COLUMN @ INT CONSTRAINT @ UNIQUE|ADD CONSTRAINT @ PRIMARY KEY \(@\)|DROP CONSTRAINT @|ALTER COLUMN @ DROP DEFAULT)
    |INSERT INTO @ (?:SELECT \* FROM @|\(@\) VALUES \(-?[0-9]+\))
    |INSERT ALL INTO @ VALUES \(@, @\) INTO @ VALUES \(@, @\) SELECT @, @ FROM @
    |INSERT FIRST WHEN @ = -?[0-9]+ THEN INTO @ VALUES \(@, @\) WHEN @ > -?[0-9]+ THEN INTO @ VALUES \(@, @\) SELECT @, @ FROM @
    |MERGE INTO @ USING @ ON @\.@ = @\.@ WHEN MATCHED THEN UPDATE SET @ = @\.@ WHEN NOT MATCHED THEN INSERT \(@, @\) VALUES \(@\.@, @\.@\)
)\z";
pub const SESSION_SETTINGS: &str = r#"SHOW PARAMETERS IN SESSION ->> SELECT "key", "value" FROM $1 WHERE "level" = 'SESSION' AND "key" IN ('ERROR_ON_NONDETERMINISTIC_MERGE', 'ERROR_ON_NONDETERMINISTIC_UPDATE') ORDER BY "key""#;
pub(super) const RETENTION: &str = " DATA_RETENTION_TIME_IN_DAYS = 0";
pub(super) const LIMIT: &str = "MAX_DATA_EXTENSION_TIME_IN_DAYS";
pub(super) const DATABASE: &str = "{{run_database}}";
