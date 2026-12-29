# Compare compatibility offline

Read the committed results for Snowflake or BigQuery to DuckDB. The report separates syntax,
forms and query results. It runs no queries and sets no pass threshold.

From a clean checkout, prepare the tools and pinned files once per revision. This step can
download dependencies and evidence. Use `bigquery` in place of `snowflake` for the other source.

```sh
make python-module
cargo build --locked --profile gate --bin syntax-coverage
scripts/evidence.sh path snowflake
export LD_LIBRARY_PATH="$PWD/python/src/sqlbabel${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
```

Run either command offline from the repository root. The JSON adds the case references,
hashes, row counts, reviewed exclusions and a supporting example for each credited form.

```sh
.venv/bin/python -m scripts.report_compatibility snowflake
.venv/bin/python -m scripts.report_compatibility snowflake --json > target/snowflake.json
```

## The figures answer different questions

The translation figures measure **forms over an inline fixture** and the recorded cases that
exercise them. The route report uses the same basis. Its open-input column asks whether the
writer depends on particular input values. It does not test whether the reader can resolve a
table supplied by the caller. For **statements over declared tables**, a Snowflake project
census checks conversion without executing the statements.

| Figure | Numerator | Denominator |
| --- | --- | --- |
| Verified syntax | Forms the syntax checker marks `verified` | Catalogue forms except `absent` |
| Strict forms | Forms the [results checker](README.md#outcomes) marks `matching` | Active forms outside signed exclusion groups |
| Forms with a nonempty witness | Eligible forms with a met required obligation citing at least one `matching` case with rows | Same eligible forms |
| Matching row cases | Cases labelled `matching`, including empty results | Every statement reference with a `rows` source receipt |

A syntax check says nothing about equivalent results. One example can show partial support
even if a different use of that form is refused. A strict form can rely on error or effect
checks without a nonempty example. Do not add the two form counts. A refusal proves neither
success nor impossibility. Only signed exclusions remove forms, never queries.

Count each reference once, including generated test cases and references sharing a hash.
`distinct_row_hashes` shows how much repetition that includes. A `~canonical` companion tests
another source spelling and has no separate translation outcome. `sources` separates errors,
type-only records, effects and missing evidence from row cases. An unrecorded refusal stays
missing. No eligible cases gives a null percentage.

The row denominator includes shape-only comparisons with source rows, refusals, opt-in refusals,
declared divergences and matches only within a floating-point tolerance (`matching_within_ulps`).
None enters the numerator. Use the policy for the revision to interpret `matching`; it does
not promise byte equality. The test mix cannot predict success on a workload or a reverse trip.

## Compare the same cases

Save JSON at both revisions. Compare `format` (scoring version) and `inputs` first. Check the
catalogue, policy and evidence revisions, then compare `cases` by reference and hash. Separate
new or changed inputs from changed outcomes. Inspect changes to the translation files for
edited obligations or exclusions: a citation can change the form count without adding a single
matching query. For example, if 15 refusals become matches among the same 173 source successes,
73/173 becomes 88/173. Adding 15 citations alone leaves 73/173 unchanged.

The command checks the verified snapshot marker, catalogue hashes, review files, case identities
and baseline membership. Restore clean inputs or run `scripts/evidence.sh refresh snowflake`
if a snapshot is damaged. Like the checker, it trusts the read-only snapshot after verification.
The baseline stores outcomes by reference, without the original policy or case hashes. The
report cannot detect a stale judgement committed under an unchanged reference. Use the normal
strict verification checks to establish results for changed code or evidence.
