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

/// Additional source fixtures. Recording these does not admit them to local script conversion.
pub const SOURCE_STATEMENTS: &str = r"(?i-u)\A(?:
    CREATE (?:OR ALTER )?SEQUENCE @ (?:START = -?[0-9]+ )?INCREMENT = -?[0-9]+(?: ORDER)?
    |ALTER SEQUENCE @ (?:RENAME TO @|SET INCREMENT = -?[0-9]+|SET COMMENT = '[a-z0-9_ ]+'|UNSET COMMENT)
    |DROP SEQUENCE @
    |CREATE (?:OR ALTER )?FILE FORMAT @ TYPE = (?:CSV|JSON|PARQUET)
    |ALTER FILE FORMAT @ (?:RENAME TO @|SET FIELD_DELIMITER = '\|'|SET SKIP_HEADER = 1)
    |DROP FILE FORMAT @
    |CREATE (?:OR ALTER )?STAGE @(?: DIRECTORY = \(ENABLE = TRUE\)| CLONE @| COMMENT = '[a-z0-9_ ]+')?
    |ALTER STAGE @ (?:RENAME TO @|SET COMMENT = '[a-z0-9_ ]+'|SET DIRECTORY = \(ENABLE = TRUE\)|REFRESH)
    |DROP STAGE @
    |CREATE (?:OR ALTER )?STAGE lake URL = 's3://example\.invalid/fixture/' STORAGE_INTEGRATION = fixture_read DIRECTORY = \(ENABLE = FALSE\) FILE_FORMAT = \(TYPE = PARQUET\)
    |CREATE EXTERNAL TABLE orders \(id INT AS \(VALUE:id::INT\), units INT AS \(VALUE:units::INT\)\) LOCATION = \x40lake REFRESH_ON_CREATE = FALSE AUTO_REFRESH = FALSE FILE_FORMAT = \(TYPE = PARQUET\)
    |ALTER EXTERNAL TABLE orders (?:(?:ADD|REMOVE) FILES \('one/orders\.parquet'\)|REFRESH|SET AUTO_REFRESH = FALSE)
    |DROP EXTERNAL TABLE orders
    |COPY INTO orders FROM \(SELECT \$1:ID::INT, \$1:UNITS::INT FROM \x40lake\)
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
