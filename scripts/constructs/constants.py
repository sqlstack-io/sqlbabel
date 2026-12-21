"""Reviewed COUNT inputs, operation boundaries and answer-independent panel digest."""

COUNT_ALIAS: str = "R"
COUNT_FRACTION: str = "0.5"
COUNT_ENDPOINTS: tuple[str, str] = ("DATE.except_1", "DATE.except_7")
COUNT_RANGES: tuple[tuple[int, int], ...] = ((-180, 180), (-90, 90), (0, 1), (0, 100))
COUNT_RANGE_PROBES: tuple[int, int] = (180, 1)
COUNT_PERCENT_PRECISIONS: dict[str, int] = {"VARCHAR.blank": 22, "NUMBER(12,2).null": 27}
COUNT_PERCENT_SCALE: int = 6
COUNT_EMPTY: str = "VARCHAR.empty"
VALUES_EQUAL: str = "values_equal"
WRITER_REFUSED: str = "writer_refused"
COUNT_PROFILE: str = "ebe71fecd4972c8f350c56497d777e5b702bb236dcea2a470c3663a9fde76ec2"
COUNT_DECIMAL: str = "NUMBER(12,2)"
COUNT_TEXT: str = "VARCHAR"
COUNT_DATE: str = "DATE"
COUNT_INPUTS: tuple[str, ...] = (COUNT_DECIMAL, COUNT_TEXT, COUNT_DATE)
COUNT_RULES: tuple[str, ...] = (
    "rule.alias",
    "rule.column",
    "rule.count",
    "rule.from_relation",
    "rule.select",
)
COUNT_SAMPLE_SIZE: int = 24
COUNT_MAX_ROWS: int = 14
COUNT_INLINE_ROWS: int = 3
COUNT_NULL: str = "NULL"
COUNT_PROBES: tuple[str, ...] = ("ordinary", "boundary", "null")
COUNT_MODES: tuple[str, ...] = ("default", "allowed")
COUNT_WRITER_POLICY: str = "f673b6070088b78dd2c33749ffaac2701ac5678141babb5b426eae9346a02043"
COUNT_METRICS: str = "02d153d94407e52273c2cb7929e97076129c38f2fd7a0a7b3b3e2119d7b34c0a"
COUNT_PANEL: str = "208c0a313788ce8a1d2f5b9200aa6ba680e603bf2e2e091bc22dfb772608e29b"
COUNT_PRECISION: int = 18
COUNT_DAYS: tuple[int, ...] = (1, 2, 3, 4, 5, 6, 7)
COUNT_WITNESSES: dict[str, str] = {
    "0c5600580c74e3a189f80a3f22e77119c3457ff755de18ac070445e4c2d9264f": "ordinary",
    "b25f8643b8e8c4b58e1e186cfdb44255558076819ff8029db375469a891d08a9": "boundary",
    "19c247ccf4cec98229388c41473afc4a9529f115807a83efce902ae62136cdf1": "null",
    "28a7c7300df6663b9fc1673b87643e00f0ae1a1e466b7d5ecf71df5a50a65440": "ordinary",
    "a3fb1fb65c4ceb955075aa52c79ee3a9ee7859989679d844a8211527fb18274d": "boundary",
    "b9d84af734be4ca58e5845ffb02d03c5da65b634bf7c9f28dd215911ba7901ee": "null",
    "3739d4fb10e2d0675d413c06ddf420499a4c12723a2134591cc8b3e9f1654a1c": "ordinary",
    "2b24f8a1a88ab81afdef76e0ea0e4b6f829cceaede42284f5583c7c132e977fb": "boundary",
    "d91ea3e6ac9d39ea74ca9a492ddfab9914dad7be9fe9354216468f6360dac577": "null",
}
TEXT_PANEL: str = "41c59a27218625cc17bb001b087d924d06db2d9fc6b815f947c6da082a559d4f"
TEXT_MIN_WITNESSES: int = 3
TEXT_SUBJECTS: dict[str, str] = {"v": "?", "upper(v)": "upper(?)", "lower(v)": "lower(?)"}
