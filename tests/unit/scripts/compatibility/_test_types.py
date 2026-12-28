"""Translation changes and inconsistent receipts."""

from dataclasses import dataclass, field

import pyarrow as pa


@dataclass(frozen=True)
class RouteQuotientTestCase:
    description: str
    minimum: int
    factor: str
    expected_sites: tuple[str, ...]


@dataclass(frozen=True)
class RouteSourceTestCase:
    description: str
    source: str
    expected_source: str


@dataclass(frozen=True)
class AssessmentTestCase:
    description: str
    outcome: str
    expected_state: str


@dataclass(frozen=True)
class OutcomeTestCase:
    description: str
    outcome: str
    expected_count: int
    expected_percent: float


@dataclass(frozen=True)
class StaleTestCase:
    description: str
    outcome: str
    expected_message: str


@dataclass(frozen=True)
class ReviewTestCase:
    description: str
    original: str
    replacement: str
    expected_message: str


@dataclass(frozen=True)
class ReadTestCase:
    description: str
    expected_step: int
    query: str


@dataclass(frozen=True)
class FieldTestCase:
    description: str
    strict: bool
    expected_error: str


@dataclass(frozen=True)
class CommandTestCase:
    description: str
    strict: bool
    expected_code: str


@dataclass(frozen=True)
class SessionTestCase:
    description: str
    strict: bool
    expected_rows: int


@dataclass(frozen=True)
class NamespaceTestCase:
    description: str
    strict: bool
    expected_database: str


@dataclass(frozen=True)
class ColumnTestCase:
    description: str
    expected_converted: bool


@dataclass(frozen=True)
class MetricTestCase:
    description: str
    strict: bool
    expected_reads: int


@dataclass(frozen=True)
class ScriptTestCase:
    description: str
    strict: bool
    expected_partial: int


@dataclass(frozen=True)
class OpenInputTestCase:
    description: str
    target: str
    sql: str
    expected_ending: str


@dataclass(frozen=True)
class WriterTestCase:
    description: str
    target: str
    other: str
    expected_state: str = "direct_only"
    expected_error: str = "invalid metadata"


@dataclass(frozen=True)
class RouteFormTestCase:
    description: str
    first: str
    second: str
    expects: str
    expected_state: str


@dataclass(frozen=True)
class RouteOrderTestCase:
    description: str
    order: str
    last: bool | None
    expected_match: bool


@dataclass(frozen=True)
class RoutePolicyTestCase:
    description: str
    observation: str
    notices: tuple[str, ...]
    expected_gap: str | None


@dataclass(frozen=True)
class RouteRetirementTestCase:
    description: str
    expected_gap: str | None = "changed_writer_notice"
    ref: str = "example"
    receipt: str = "live"
    rechecked: bool = True
    bound: bool = True
    failure: str = "loud"
    previous: str = "old"
    recorded: str = "default"
    retired: tuple[str, ...] = ("range", "text")
    emitted: tuple[str, ...] = ()
    suffix: str = ""


@dataclass(frozen=True)
class RouteGuardTestCase:
    description: str
    second_message: str
    observed: tuple[str, ...]
    expected_gap: str | None


@dataclass(frozen=True)
class RouteReplayTestCase:
    description: str
    setup: tuple[str, ...]
    column_type: str
    expected_match: bool


@dataclass(frozen=True)
class RouteObservationTestCase:
    description: str
    sql: str
    target: str
    expected_observation: str


@dataclass(frozen=True)
class RouteErrorTestCase:
    description: str
    dialect: str
    sqlstate: str
    message: str
    reader: str
    expected_observation: str
    source_state: str = "22012"


@dataclass(frozen=True)
class RouteTriggerTestCase:
    description: str
    observed: str
    expected_guard_gap: str | None
    expected_policy_gap: str | None


@dataclass(frozen=True)
class RouteRaiseTestCase:
    description: str
    program: str
    expected_guard_gap: str


@dataclass(frozen=True)
class RouteSteppedGuardTestCase:
    description: str
    target: str
    step: str
    program: str
    expected_tags: list[str]


@dataclass(frozen=True)
class RouteOutputSiteTestCase:
    description: str
    types: tuple[str, ...]
    projection: str
    observed: str
    expected_site: str | None
    second_site: str = "0123456789ab"
    extra: str = ""


@dataclass(frozen=True)
class RouteSortedKeysTestCase:
    description: str
    key_type: str
    value_type: str
    entries: str
    expected_sites: tuple[str, ...]
    sort: str = "list_sort(k)"


@dataclass(frozen=True)
class RouteErroredSiteTestCase:
    description: str
    observed: str
    target_error: str
    program: str
    expected_site: str | None


@dataclass(frozen=True)
class RouteMapSchemaTestCase:
    description: str
    sql: str
    expected_observation: str


@dataclass(frozen=True)
class RouteArrayTestCase:
    description: str
    target: str
    setup_length: int
    expected_observation: str


@dataclass(frozen=True)
class RouteVectorTestCase:
    description: str
    value: str
    expected_sites: tuple[str, ...]


@dataclass(frozen=True)
class RoutePairTestCase:
    description: str
    point: str
    reference: str
    expected_sites: tuple[str, ...]


@dataclass(frozen=True)
class RouteShapeTestCase:
    description: str
    cell: str
    column: str
    call: str
    code: str
    expected_sites: tuple[str, ...]


@dataclass(frozen=True)
class RouteCellTestCase:
    description: str
    kind: str
    source: object
    target: str
    expected_equal: bool


@dataclass(frozen=True)
class RouteCellRefusalTestCase:
    description: str
    kind: str
    value: str
    expected_error: str


@dataclass(frozen=True)
class RouteSnapshotTestCase:
    description: str
    target_row: tuple[str | None, ...]
    expected_match: bool


@dataclass(frozen=True)
class RouteDifferenceTestCase:
    description: str
    mode: str
    middle: str
    receipt: str
    expected_warning: str | None
    target: str = "bigquery"


@dataclass(frozen=True)
class ClickhouseNanTestCase:
    description: str
    type_text: str
    cell: str
    expected_cell: str


@dataclass(frozen=True)
class CountTestCase:
    description: str
    before: str
    after: str
    expected_operation: str = "NUMBER(12,2).negative"


@dataclass(frozen=True)
class RouteStepTestCase:
    description: str
    first_steps: tuple[str, ...]
    second_steps: tuple[str, ...]
    proven: frozenset[str]
    expected_state: str
    expected_unproven: tuple[str, ...]


@dataclass(frozen=True)
class CastSiteTestCase:
    description: str
    expression: str
    expected_credit: str


@dataclass(frozen=True)
class RouteCreditTestCase:
    description: str
    first: tuple[tuple[str, ...], tuple[str, ...]]
    second: tuple[tuple[str, ...], tuple[str, ...]]
    expected_credit: str
    scripted: bool = False


@dataclass(frozen=True)
class MetricPairTestCase:
    description: str
    expected_credit: str
    form: str = "sf.functions.dmf-min"
    reason: str = "rows"
    partner: str = "b"
    value: int = 3
    cells: int = 3


@dataclass(frozen=True)
class CatalogueStepTestCase:
    description: str
    step: str
    setup: tuple[str, ...]
    read: str
    expected_credit: str
    receipt: str = "observation"
    rechecked: bool = True
    source_sql: str = "SHOW SEQUENCES LIKE 'IDS'"
    steps: tuple[str, ...] = ()


@dataclass(frozen=True)
class ScriptedTestCase:
    description: str
    conversion: dict[str, object]
    expected_scripted: bool


@dataclass(frozen=True)
class ProofRevisionTestCase:
    description: str
    revision: int
    expected_error: str


@dataclass(frozen=True)
class ProvenStepsTestCase:
    description: str
    pins: dict[str, dict[str, str]]
    proofs: tuple[str, ...]
    expected_steps: frozenset[str]
    refusals: str = ""


@dataclass(frozen=True)
class PrecisionWarningTestCase:
    description: str
    mode: str
    target: str
    middle: str | None
    observed: str
    expected_warned: bool


@dataclass(frozen=True)
class TemporalObservationTestCase:
    description: str
    sql: str
    target: str
    expected_observation: str
    values: pa.Array = field(default_factory=lambda: pa.array([1, None], pa.time64("ns")))
    writer: str = "bigquery"
    kind: str = "TIME"
    extra_sql: str = ""
    extra_rows: tuple[tuple[str], ...] = ()
