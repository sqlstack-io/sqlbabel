# Translation results measure

The checker counts **forms over an inline fixture** against `coverage/syntax`. It compares
DuckDB results with Snowflake recordings. Its statement totals do not distinguish reads of
declared tables from inline values. Syntax verification measures parsing separately.
For **statements over declared tables**, a Snowflake project census checks conversion, not rows.
See [Compare compatibility offline](compatibility.md) to count matching row cases and forms
with a direct example separately from this strict measure.

## Inputs

- Recorded statements: every evidence case under `cases/`, with Snowflake's recorded result.
  `sqlbabel verify --translation-statements FILE` replays them on DuckDB and writes each
  statement's outcome and the constructs it uses.
- `form-links.toml`: how constructs link to catalogue forms. A function call links by name to every
  function form whose grammar calls that name; this file links operators, clauses, casts and the
  rest, and lists the constructs that name no form of their own. A `[[link]]` with
  `shell = true` marks its forms as shells, grammar nearly every statement wraps other forms in,
  such as identifiers. Only the cases a shell form's own required obligations cite credit it. A
  refused statement counts against it when the refusal names one of its constructs or the whole
  statement, or when the statement links no form but shells; a statement that differs counts
  against it only in that last case. A shell form needs a required obligation citing a case, and
  its links are all shells or none.
- The policy verify judged the statements by (`--policy`): the constructs of its divergences that
  set `float64_ulps` or `float64_family_ulps` are the ones a result may differ within ULPs for. A
  statement matching only within ULPs counts only for the forms those constructs reach, and neither
  for nor against its other forms or their obligations. A statement using none of them counts for
  every form it links, and a listed construct that calls no catalogued function form fails the
  measure. The report records the policy's SHA-256.
- `argument-types.toml` (optional): for a function name several forms share, the type families
  each form's first argument takes (`[[form]]` with `id` and `first`), as the dialect's converter
  names them. A statement recording its calls with their argument types links a call only to the
  listed forms whose families hold its first argument; a form the file does not list, and a call
  the statement records no types for, still link by name. The families are part of the
  function-links index the review signs.
- `not-translatable.toml`: forms with no meaningful DuckDB translation, in groups, each with its
  reason. A group leaves the denominator only once a reviewer signs it off in
  `reviews/results.toml`, which binds its reason and forms by SHA-256.
- `declared-refusals.toml` (optional): statements a declared divergence makes DuckDB raise on where
  the source returned rows, in `[[declared]]` groups with `id`, `divergence`, `reason` and
  `statements`. Each listed statement must be `declared_divergence` with exactly that divergence.
  A group sets its statements aside from its forms' state only once a reviewer signs it off in
  `reviews/results.toml` as `declared-refusal:<id>`, binding its divergence, reason and statements
  by SHA-256. `[[refused]]` groups, with `id`, `refusal`, `construct`, `reason`, `receipts` and
  `statements`, do the same for statements convert refuses with that code at that construct while
  every receipt they cite is recorded, once signed off as `declared-convert-refusal:<id>`.
- `obligations/<family>.toml`: what each form must be shown to do. Each
  `[[obligation]]` has `id` (`<form>.t<NNN>`), `form`, `kind` (`type_combination`,
  `null_argument`, `boundary` with a `subkind`, `error_parity`, `effect`,
  `grammar_alternative`), `target`, `note`, `catches`,
  `reading`, `cases` (references `cases/translation/<family>/<file>.toml#<case>`) and `required`,
  and optionally `expects`: `rows`, `rejection` or `either`. It defaults to `rejection` for
  `error_parity`, which may declare nothing else, and to `either` for every other kind, since a
  rejection both engines share also says what the source does with the case. A hand-written
  obligation that the source must return rows for declares `rows`.
  Two shapes have no case:
  - held: `required = true`, `cases = []`, `held = "<reason>"`, for a case held back (a parse gap,
    a case waiting on another PR or a receipt). It is never met, so its form cannot match.
  - unmeasured: `required = false`, `cases = []`, `reason = "<reason>"`, for a documented
    alternative no case can measure. It is never met and does not block its form.
- Distinct arguments: a form whose translation cases include one with two or more input columns,
  but no row of any case holding two different non-NULL values, cannot match: such cases cannot
  tell its arguments apart, so a converter that swaps them would pass. The checker reads the rows
  of every case file under the cases root, for every dialect's translation files.
- `distinct-argument-exemptions.toml` (optional): `[[group]]`s with `id`, `reason` and `forms`
  exempting forms from that rule, for instance where the further arguments are literals in the
  query. A group counts only once a reviewer signs it off as `distinct-arguments:<id>`, binding its
  reason and forms by SHA-256; listing a form that does not need it fails.
- `retired-obligations.toml`: withdrawn obligation ids, each `[[retired]]` with `id`, `form`,
  `reason` and `replaced_by` (live obligation ids). A retired id is never reused.
- `unsigned-signoffs.toml` (optional): the link indexes, `form-links` and `function-links`, left
  unsigned for now, each `[[unsigned]]` with `subject`, `reason` and `removed_by`. The measure and
  `--files-only` fail on a link index `reviews/results.toml` does not sign off at its current
  SHA-256 unless this file lists it, and on a listed one it does sign off. The list may only
  shrink: an entry the target branch's baseline does not list fails.
- `results-baseline.json`: every statement's outcome and every form's state, as the checker last
  measured them.

## Outcomes

A statement:

| Outcome | Meaning |
| --- | --- |
| `matching` | Translated, and DuckDB returned Snowflake's recorded rows. |
| `matching_error` | Translated, and DuckDB raised the same kind of error Snowflake recorded. |
| `shape_only` | Only types were recorded, or only two Snowflake spellings were compared. |
| `declared_divergence` | Translated, and DuckDB raised a declared divergence's guard where Snowflake returned rows. |
| `refused` | SQLBabel refused it, with its `SBL` code; an opt-in divergence counts as refused. |
| `matching_rejection` | SQLBabel refused it, and its case declares `compile_error = true` and records Snowflake refusing to compile it (SQLSTATE class `42` or `0A`), and the refusal is specific to the invalid use: its code is not `SBL0002`, and no case of the same case file without `compile_error` is refused on one of its refused construct keys. It counts as `matching_error`; otherwise, or for a recorded runtime error, the statement stays `refused`. |
| `unrecorded_translates`, `unrecorded_refused` | No Snowflake result is recorded yet. |
| `differs` | DuckDB's result differs from Snowflake's: a bug. |

A form takes its state from the statements linked to it. A refused statement, or one whose guard
raised, counts only against the forms of the constructs its refusal names, or against all of its
forms when it names none. Any other statement counts for every form it links to.

| State | Rule |
| --- | --- |
| `not_translatable` | Listed in a signed-off group. Outside the denominator. |
| `differs` | Any linked statement differs. |
| `refused` | Any linked statement is refused for it, raised a guard for it, or cannot be judged. |
| `no_obligations` | Otherwise, a linked statement returns Snowflake's rows, but the form declares no required obligation, so nothing shows what it must do. |
| `unmet_obligations` | Otherwise, a linked statement returns Snowflake's rows, but a required obligation is unmet or held. |
| `matching` | Otherwise, at least one linked statement returns Snowflake's rows, and it declares required obligations, every one met. |
| `matching_with_declared_refusals` | As `matching`, but a refused or guard-raising linked statement is in a signed-off declared-refusal group. Counted and printed separately from `matching`, never as it. |
| `syntax_only` | Otherwise, linked statements exist but none returns compared rows: only types, matching errors or matching rejections. |
| `unmeasured` | No linked statement remains after setting aside signed refusals. |

An obligation is `met` when it cites at least one case and every cited case is `matching` or
`matching_error` or `matching_rejection` and shows what it `expects`: rows (`matching` or matching
within ULPs) for `rows`, an error or rejection for `rejection`, and either for `either`; otherwise
it is `unmet`, or `held` or `unmeasured` by its shape. The report counts the met obligations
proved only by cases both engines rejected, which it does not deduct, and lists each obligation's
state, the `held` and `unmeasured` obligations with their reasons, and the
`uncited_cases`: recorded translation cases no obligation cites, which meet no obligation.

## Check a documented limit

For BigQuery ↔ DuckDB, read `classification` beside each `unmeasured` or `unmet_obligations`
state in the results report. `documented_limit` explains the gap. It does not count as a
match, exclude the form or prove that no translation is possible.

- If signed groups account for every linked statement, the report cites their reasons.
- For each unmet translation obligation, `reviews/results.toml` must explain a refused case
  that the obligation cites and identify it by its current hash. A refusal in setup leaves
  the later statements untested.
- When there is no linked statement or unmet translation obligation, the review must cite
  a positive syntax obligation and the SHA-256 of a separate source control under
  `receipts/limits/` beside `cases/`. Check the recorded result or setup error, the first
  strict conversion refusal and the documentation link. For example, a failed temporary
  table function definition tells you nothing about the following pipe call.

`syntax-coverage results` fails on missing or stale evidence and any `unclassified` form.
The raw states still drive the baseline and regression checks.

## Figures

- Forms: `matching` forms out of all catalogued forms less the signed-off not-translatable ones.
- Statements, over the statements recorded as evidence (not a sample of real-world SQL): `matching`
  statements out of all recorded ones, and, as a separate line, `matching_error` and
  `matching_rejection` statements together.
- Syntax only: a separate count, never part of either figure.
- Capture queue: translatable function, expression and query forms with no matching, refused or
  pending statement. DDL, DML, session and utility forms without one are a separate gap: measuring them
  needs a receipt of a statement's effect, which is not built.

## Commands

```sh
make verify-recorded           # verify, then the measure against the baseline and the target branch
make translation-files         # these files and the cases they cite, without a replay; in check-ci
syntax-coverage results target/translation-statements.json $ROOTS --report target/translation-results.json
syntax-coverage results target/translation-statements.json $ROOTS --write-baseline
```

`$ROOTS` is `--evidence <pinned>/syntax/snowflake --cases <pinned>/convert/snowflake/cases`, the
pinned evidence's recorded syntax and translation cases (`make` passes them as `RESULTS_ROOTS`).
Both are required, and they are the only places the command reads cases from: an obligation's
`cases/translation/...` citation resolves under `--cases`, never under the working directory, so
a stale local copy of either cannot stand in for missing evidence.

The check fails on obligations it cannot read whole: a missing `obligations/` directory, an
unknown key, a form the catalogue does not hold or that is absent from its source, an id that is
not the form's or is declared or retired twice, a case outside its family's folder, cited twice,
not recorded, or in a case file whose `construct` is another form, a boundary without a known
subkind, a required obligation with neither cases nor a `held` reason, a blank reason, and
a retired id that is reused or replaced by an id that is not a live obligation. It also fails on a
construct that neither links nor names no form, a link to a form the catalogue
does not hold, a signed-off not-translatable form with a matching statement, and any difference
from `results-baseline.json`. Against the target branch's baseline it prints the diff and fails if a
statement or form drops out of matching, a met obligation stops being met, an obligation is
dropped without being listed in `retired-obligations.toml`, or anything becomes `differs`.

The report's worklist lists differences first, then refusals by how many forms each keeps from
matching, then forms that need a recorded result.
