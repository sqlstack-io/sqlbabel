SHELL := /bin/bash

# CI sets RECORDER=0: the Snowflake recorder is never installed, type-checked or tested there.
RECORDER ?= 1
# The revision recorded results are compared against by the append-only guard.
EVIDENCE_BASE ?= origin/main
# The DuckShop benchmarks and the SQLBuild release that compiles them, pinned together as in CI.
SQLBUILD_REF ?= 46bbaa1117b369bb51c0c4739178b741ddb072e0
SQLBUILD_VERSION ?= 0.409.0
DUCKSHOP_DIR ?= target/duckshop
# Compiled DuckShop projects the exact parser check reads; `make duckshop-compiled` builds them.
DUCKSHOP_COMPILED ?= $(DUCKSHOP_DIR)/sqlbuild/benchmarks/duckshop/project/target/compiled $(DUCKSHOP_DIR)/duckshop-10k/target/compiled
# How to run cargo-fuzz, the corpus it starts from and how long it runs, as CI's fuzz job does.
FUZZ_CARGO ?= cargo +nightly fuzz
FUZZ_CORPUS ?= fuzz/corpus/tolerant
FUZZ_SECONDS ?= 90
FUZZ_TARGETS ?= tolerant diagnose

# The Python module `make python-module` builds into its package, and the tests of its API.
PYTHON_PACKAGE := python/src/sqlbabel
PYTHON_MODULE := $(PYTHON_PACKAGE)/_native.abi3.so
PYTHON_BUILD_JSON = $(or $(CARGO_TARGET_DIR),target)/python-module-build.json
PYTHON_API_TESTS := tests/unit/python

ifeq ($(RECORDER),1)
PYTHON_TYPED := .
PYTHON_TESTS := tests
else
PYTHON_TYPED := scripts tests/unit/scripts python/src $(PYTHON_API_TESTS)
PYTHON_TESTS := tests/unit/scripts $(PYTHON_API_TESTS)
endif

.PHONY: distribution-notices python-runtime-copy format rust-lint python-check fensu syntax-coverage website-figures website-figures-update website-examples depth-probe depth-probe-debug allocation-budget instruction-counts instruction-baseline gate-build engine-free bundled-extensions crate-pins dialect-builds generate-cases generated-cases dialect-rule-codes dialect-rule-codes-check generate-syntax-cases syntax-obligations syntax-cases dialect-cases dialect-validate check-postgres-hand-receipts corpus-rerecord corpus-verdicts corpus-verdicts-baseline generate-referee-cases referee-cases referee-pending translation-files translation-results help pending check-syntax record-syntax check-convert record-convert sql-sizes sql-size-baseline sql-benchmark check-ci check-merge test test-rust test-python python-build python-module python-api python-wheel verify-recorded verify-dialect verify-changed replay-scope test-crate check-pr-metadata evidence-clone evidence-refresh evidence-pin evidence-pin-check route-shards route-credit clutter-guard form-list form-progress tree-walls census-duckshop fuzz-smoke gate gate-parallel census duckshop-compiled duckshop-measure

format:
	cargo fmt --all
	uv run ruff format .

# Library and binary code reports failures as values and never panics; tests may.
NO_PANIC_LINTS := -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic \
  -D clippy::unreachable -D clippy::todo -D clippy::unimplemented

# The interpreter the Python module builds against (.cargo/config.toml), before any cargo build.
.venv/bin/python:
	uv venv

rust-lint: | .venv/bin/python
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo clippy --workspace --lib --bins --locked -- -D warnings $(NO_PANIC_LINTS)

python-check:
	uv run ruff format --check .
	uv run ruff check .
	uv run ty check $(PYTHON_TYPED)

fensu:
	uv run fensu check

# Fails on any unresolved coverage reference, a form or obligation the baseline claims and the
# current parser no longer supports, a form or obligation it supports that the baseline does not
# claim, or a catalogue change the baseline was not re-recorded for.
# The dialects whose syntax claims check-ci holds to their baseline, through `make check-syntax`.
# REQUIRE_BASELINE=1 fails instead of falling back to `summary`, which does not compare with one.
CHECK_SYNTAX_DIALECTS ?= snowflake sqlite duckdb postgres clickhouse databricks bigquery sqlserver

syntax-coverage: gate-build
	@set -e; for dialect in $(CHECK_SYNTAX_DIALECTS); do \
	  $(MAKE) --no-print-directory check-syntax DIALECT=$$dialect REQUIRE_BASELINE=1; \
	done

# Fails when the website's syntax figures (website/src/data/figures.json) differ from the Snowflake
# coverage summary; `website-figures-update` rewrites them from it.
SYNTAX_SUMMARY_FILE = target/syntax-summary.json
website-figures website-figures-update: gate-build
	@mkdir -p target
	$(GATE_DIR)/syntax-coverage summary --evidence $(call syntax_evidence_dir,snowflake) --json > $(SYNTAX_SUMMARY_FILE)
	uv run python -m scripts.check_website_figures $(if $(filter website-figures-update,$@),write,check) $(SYNTAX_SUMMARY_FILE)

# Fails when an example the website shows (homepage terminals and docs blocks marked as examples)
# differs from what the built sqlbabel prints for its inputs in website/examples, or when a
# terminal or console block names no example.
website-examples: gate-build python-module
	PYTHONPATH=$(abspath python/src) LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) \
	  uv run python -m scripts.check_website_examples $(GATE_DIR)/sqlbabel

# Fails when a native parser crashes, panics or hangs on deeply nested SQL on a 2 MiB thread and
# coverage/deep-nesting.toml does not list it, or when a listed failure no longer happens.
depth-probe: gate-build
	$(GATE_DIR)/syntax-coverage depth-probe --profile $(GATE_PROFILE)

# Fails when the instructions callgrind counts in strict Snowflake parsing or in lineage and findings
# of a fixed workload move more than coverage/instruction-counts.toml's tolerance from its counts,
# either way. Needs valgrind; CI installs it.
instruction-counts: gate-build
	$(GATE_DIR)/syntax-coverage instruction-counts

# Records the counts instruction-counts checks, with the arch and rustc they hold for. Run it in the
# change that moves them; a rust-toolchain.toml bump always does.
# Record each analysed construct's peak allocation after a change moves it on purpose.
allocation-budget: gate-build
	$(GATE_DIR)/syntax-coverage depth-probe --profile $(GATE_PROFILE) --update-allocations

instruction-baseline: gate-build
	$(GATE_DIR)/syntax-coverage instruction-counts --update

# The same probe on a debug build, whose larger frames fail at shallower depths; not in check-ci.
depth-probe-debug:
	cargo build --locked -p sqlbabel-coverage-check --bin syntax-coverage --bin analysis-worker
	$(or $(CARGO_TARGET_DIR),target)/debug/syntax-coverage depth-probe --profile dev

# $(call evidence_root,<dialect>): the snapshot of the commit evidence.toml pins for that dialect,
# fetched and verified by the first recipe that reads it, once per dialect and make run. Each dialect
# reads only its own pin, with no fallback to another's. EVIDENCE=working reads the clone's unpinned
# working tree; REFRESH=1 refetches.
evidence_root = $(or $(EVIDENCE_ROOT_$(1)),$(eval EVIDENCE_ROOT_$(1) := $$(or $$(shell EVIDENCE='$(EVIDENCE)' REFRESH='$(REFRESH)' scripts/evidence.sh path $(1)),$$(error the $(1) evidence is not available)))$(EVIDENCE_ROOT_$(1)))

# Clones the evidence repository into .evidence/clone (or EVIDENCE_DIR), unless it is there.
evidence-clone:
	scripts/evidence.sh clone

# Fetches DIALECT's pinned evidence commit (every pin's without DIALECT), then extracts and verifies
# its snapshot again.
evidence-refresh:
	scripts/evidence.sh refresh $(DIALECT)

# Pins REV of the evidence repository (default origin/main) and its content hash for DIALECT in
# evidence.toml; no other dialect's pin moves.
evidence-pin:
	@test -n "$(DIALECT)" || { echo "evidence-pin: name the dialect, as in make evidence-pin DIALECT=postgres" >&2; exit 2; }
	scripts/evidence.sh pin $(DIALECT) $(REV)

# Fails when a dialect's pin is malformed, unverified or off the evidence main, or moved since BASE
# other than forward and append-only from that dialect's own previous pin.
evidence-pin-check: BASE ?= $(EVIDENCE_BASE)
evidence-pin-check:
	uv run python -m scripts.check_evidence_pin --base $(BASE)

# Each writer's route report over the reader's contracts, with open-input credit (writers that read
# nothing of a case's closed inputs, so the credit holds for any input rows) beside the credit that
# includes forms holding only on the fixture's rows. Prints the table and writes it to
# target/route-credit.md; fails on any mismatch.
ROUTE_WRITERS ?= databricks bigquery clickhouse
route-credit: reader-contracts
	@for writer in $(ROUTE_WRITERS); do \
	  PYTHONPATH=$(abspath python/src) LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(VERIFY_PYTHON) -m scripts.index_writer $$writer \
	    --receipts $(call evidence_root,snowflake)/routes/snowflake/v1/receipts > target/route-$$writer-index.json || exit 1; \
	  PYTHONPATH=$(abspath python/src) LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(VERIFY_PYTHON) -m scripts.report_compatibility snowflake --route $$writer \
	    --case-report target/route-cases-$$writer.jsonl \
	    --receipts $(call evidence_root,snowflake)/routes/snowflake/v1/receipts > target/route-$$writer.json; \
	  test -s target/route-$$writer.json && test -s target/route-cases-$$writer.jsonl || exit 1; \
	done
	$(VERIFY_PYTHON) -m scripts.report_route_credit $(foreach writer,$(ROUTE_WRITERS),target/route-$(writer).json) \
	  > target/route-credit.md; status=$$?; cat target/route-credit.md; exit $$status

# Fails when a route observation or Databricks control shard that the merge base with BASE holds is
# deleted, renamed or edited without an entry in coverage/translation-duckdb/retired-shards.toml, when
# that list loses or changes an entry, or when a shard's name is not its content's sha256.
route-shards: BASE ?= $(EVIDENCE_BASE)
route-shards:
	uv run python -m scripts.check_route_shards --base $(BASE)

# Fails on tracked paths outside the allowed layout and on process notes, agent files, decision,
# stream or reviewer references, home paths and secret-shaped variable names.
clutter-guard:
	uv run python -m scripts.check_clutter_guard

# Fails when a catalogued feature has no place in coverage/forms, a form has nothing behind it, or
# the list does not add up to its approved totals.
form-list:
	uv run python -m scripts.check_form_list

# Fails when a reader's tree differs from what coverage/forms/requirements says, when SQL written from
# it gives an answer the real warehouse's saved one does not match, or when coverage/forms/progress.toml
# is out of date. `form-progress-update` rewrites that file.
form-progress: gate-build
	uv run python -m scripts.check_form_progress --show-forms $(GATE_DIR)/show-forms

form-progress-update: gate-build
	uv run python -m scripts.check_form_progress --show-forms $(GATE_DIR)/show-forms --update

# Fails when a tree, reader or writer crate is missing, or can reach the old translation code, a file
# outside its own folder, or, in a writer, a query's own names and values.
tree-walls:
	uv run python -m scripts.check_tree_walls

# Fails when the conversion pipeline crate, which builds without DuckDB's engine, reaches it, or when
# the printed-SQL check built without the engine passes SQL it was asked to bind. The workspace's
# other builds always enable the engine, so only this run checks the check without it.
engine-free:
	@tree="$$(cargo tree --locked -p sqlbabel-convert -e normal --prefix none)" || exit 1; \
	  if grep -E '^(duckdb|libduckdb-sys) ' <<<"$$tree"; then \
	    echo "sqlbabel-convert reaches DuckDB's engine" >&2; exit 1; \
	  fi
	@out="$$(cargo test --locked -q -p sqlbabel-blocks --lib checking:: 2>&1)"; status=$$?; \
	  echo "$$out"; [ "$$status" -eq 0 ] || exit 1; \
	  grep -q '^running [1-9]' <<<"$$out" || { echo "no checking test ran without the engine" >&2; exit 1; }

# Fails when an exact sibling pin in [workspace.dependencies] differs from the workspace version.
# Release Please bumps both, but a release pull request opened before a pin was added does not,
# and Cargo then cannot resolve the combined tree.
crate-pins:
	@python3 -c 'import sys, tomllib; m = tomllib.load(open("Cargo.toml", "rb")); want = "=" + m["workspace"]["package"]["version"]; bad = [name + " = " + str(spec.get("version")) for name, spec in m["workspace"]["dependencies"].items() if isinstance(spec, dict) and "path" in spec and spec.get("version") != want]; bad and sys.exit("Sibling pins differ from the workspace version " + want + ": " + ", ".join(bad))'

# Fails when DuckDB compiled into a distribution lacks the extensions the checking engine needs
# (json, ICU, parquet): the sqlbabel wheel and the sqlbabel-cli wheel both bundle DuckDB.
bundled-extensions:
	@features="$$(cargo tree --locked -p sqlbabel-blocks --features bundled -e features -i duckdb --prefix none)" || exit 1; \
	  for extension in json bundled-icu parquet; do \
	    grep -q "^duckdb feature \"$$extension\"" <<<"$$features" || { \
	      echo "sqlbabel-blocks' bundled feature compiles DuckDB without its $$extension extension" >&2; exit 1; \
	    }; \
	  done

# The crates whose features include dialects, as consumers build them one dialect at a time.
DIALECT_CRATES ?= sqlbabel-semantics sqlbabel-parse sqlbabel-fingerprint sqlbabel-format \
  sqlbabel-convert sqlbabel-diagnostics sqlbabel-evidence

# Fails when a DIALECT_CRATES library does not build with one of its dialect features alone. The
# other targets build every feature together, so they cannot see library code that needs another
# dialect. The dialects are semantics' features, which name every dialect; a crate is checked for
# those it declares. Tests are not checked this way: semantics' tests read every dialect, through
# its dev-dependency on itself.
dialect-builds:
	@set -e; builds="$$(cargo metadata --locked --no-deps --format-version 1 | uv run python -c \
	  'import json, sys; features = {p["name"]: set(p["features"]) for p in json.load(sys.stdin)["packages"]}; dialects = features["sqlbabel-semantics"] - {"default"}; print(*(f"{crate}:{dialect}" for crate in sys.argv[1:] for dialect in sorted(features[crate] & dialects)))' \
	  $(DIALECT_CRATES))"; \
	  test -n "$$builds"; \
	  for build in $$builds; do \
	    echo "$${build%%:*} --features $${build#*:}"; \
	    cargo check --locked --quiet -p "$${build%%:*}" --lib --no-default-features --features "$${build#*:}"; \
	  done

# Where the generated translation cases live: Snowflake's pinned evidence.
GENERATED_CASE_ARGS = --directory $(call convert_dir,snowflake,cases)/generated

# Rewrites the generated translation cases from the generators in scripts/case_generators/, into the
# evidence clone's working tree, to commit there.
generate-cases: EVIDENCE = working
generate-cases:
	uv run python -m scripts.generate_cases $(GENERATED_CASE_ARGS)

# Rewrites the outcomes recorded in corpora/everyday, everyday-models and basics from the current
# converter. Run it in the PR whose change moves an outcome, and commit the corpora with it.
corpus-rerecord:
	SQLBABEL_RERECORD=1 cargo test --locked -p sqlbabel --lib everyday_corpus

# Checks SQLBabel's parse verdict on every statement of the corpora under corpora/polyglot-check
# against coverage/syntax/corpus-verdicts.json, and fails on any change.
corpus-verdicts: gate-build
	$(GATE_DIR)/syntax-coverage corpus-verdicts

# Records the verdicts corpus-verdicts checks. Run it in the change that moves one, and commit it.
corpus-verdicts-baseline: gate-build
	$(GATE_DIR)/syntax-coverage corpus-verdicts --update

# Fails when a generated case file differs from what its generator writes.
generated-cases:
	uv run python -m scripts.generate_cases --check $(GENERATED_CASE_ARGS)

# Rewrites the registry entries and lock lines of the PostgreSQL and SQLite rule codes from
# crates/sqlbabel-diagnostics/src/diagnostics/dialect_rules.toml.
dialect-rule-codes:
	uv run python -m scripts.generate_dialect_rule_codes

# Fails when a dialect rule has no code, a code names no rule, or the registry differs from the file.
dialect-rule-codes-check:
	uv run python -m scripts.generate_dialect_rule_codes --check

# Where a dialect's recorded syntax cases and receipts are: that dialect's pinned evidence.
syntax_evidence_dir = $(call evidence_root,$(1))/syntax/$(1)

# The Snowflake syntax-coverage families, whose obligations, cases and marks the builders write.
SYNTAX_FAMILIES = classes ddl dml expressions functions query scripting security_admin transaction_session utility
SYNTAX_CASE_ARGS = --evidence $(call syntax_evidence_dir,snowflake) \
  --receipts $(call syntax_evidence_dir,snowflake)/receipts --held coverage/syntax/held.jsonl \
  $(SYNTAX_FAMILIES)

# Rewrites the Snowflake syntax cases, marks and arity from the obligations and the recorded receipts.
# Once the evidence is pinned the cases go to the clone's working tree, to commit there.
generate-syntax-cases: EVIDENCE = working
generate-syntax-cases:
	uv run python -m scripts.build_syntax_cases $(SYNTAX_CASE_ARGS)

# Fails when a Snowflake obligations, withdrawn or elisions file differs from what the builder writes.
# Only the families whose inputs changed since SYNTAX_OBLIGATIONS_SINCE are rebuilt (every family
# when the builder changed); with none changed the target prints that it skipped them all and
# passes. An empty SYNTAX_OBLIGATIONS_SINCE checks every family, as CI's nightly run does.
SYNTAX_OBLIGATIONS_SINCE ?= $(EVIDENCE_BASE)

syntax-obligations:
	uv run python -m scripts.build_syntax_obligations_snowflake --check \
	  $(if $(SYNTAX_OBLIGATIONS_SINCE),--since $(SYNTAX_OBLIGATIONS_SINCE)) $(SYNTAX_FAMILIES)

# Fails when a syntax case, mark or arity file differs from what the committed receipts regenerate.
syntax-cases:
	uv run python -m scripts.build_syntax_cases --check $(SYNTAX_CASE_ARGS)

# Dialect obligation builders whose --check rebuilds the committed obligations and cases into a
# temporary directory and fails on a missing or differing file, or on any file under obligations/ or
# cases/ that the build does not write. A dialect joins once its builder has --check.
DIALECT_CASE_DIALECTS ?= databricks clickhouse bigquery sqlite postgres duckdb

dialect-cases:
	@set -e; $(foreach d,$(DIALECT_CASE_DIALECTS),uv run python -m scripts.build_syntax_obligations_$(d) --check --evidence $(call syntax_evidence_dir,$(d));)

# Fails on a broken reference in a dialect root, or when the tree screen finds a one-token variant of
# an approved form's case that parses to the same tree and screen.toml does not allow.
dialect-validate: gate-build
	@set -e; $(foreach d,$(DIALECT_CASE_DIALECTS),$(GATE_DIR)/syntax-coverage validate --root $(call suite_dir,syntax,$(d)) --evidence $(call syntax_evidence_dir,$(d));)

# Fails on a PostgreSQL or SQLite hand receipt that is missing or not recorded on the pinned engine
# (PostgreSQL's 18.6 image, SQLite 3.54.1), and, once its hand-receipts-review.toml signs off the
# list, on a statement the engine accepted that `sqlbabel check` refuses. The hand receipts count
# toward no form or figure.
check-postgres-hand-receipts: gate-build python-module
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) uv run python -m scripts.check_postgres_hand_receipts check \
	  --evidence $(call syntax_evidence_dir,postgres) --binary $(GATE_DIR)/sqlbabel
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) uv run python -m scripts.check_postgres_hand_receipts \
	  --dialect sqlite check --evidence $(call syntax_evidence_dir,sqlite) --binary $(GATE_DIR)/sqlbabel

# Fails when a registered named step is neither proven nor refused by name for every writer, or when a
# proof's hashes or mutations do not check. Proofs come from the [pins.steps] evidence; without that
# pin every registered step is unproven, so the check passes only while none is registered.
step-proofs: gate-build python-module
	@if grep -q '^\[pins\.steps\]' evidence.toml; then evidence=$$(scripts/evidence.sh path steps) || exit 1; \
	  else evidence=$$(mktemp -d); fi; \
	  LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel step-proofs --evidence "$$evidence"

# Lists the files coverage/protected-paths.toml protects that this branch changes since BASE. Pull
# Request Metadata also requires a reviewer's approval of the head when there are any.
protected-changes: BASE ?= $(EVIDENCE_BASE)
protected-changes:
	uv run python -m scripts.check_protected_changes --base $(BASE)

# Where the generated referee cases live: Snowflake's pinned evidence. The environments stay in
# referee/environments/.
REFEREE_CASE_ARGS = --cases $(call evidence_root,snowflake)/referee/snowflake/cases

# Rewrites the generated referee cases and referee/environments/ from scripts/referee_cases/.
generate-referee-cases: EVIDENCE = working
generate-referee-cases:
	uv run python -m scripts.generate_referee_cases $(REFEREE_CASE_ARGS)

# Fails when a generated referee file differs from what its generator writes.
referee-cases:
	uv run python -m scripts.generate_referee_cases --check $(REFEREE_CASE_ARGS)

# Writes evidence/pending/referee/ for the recorder. Example:
# make referee-pending REFEREE_ARGS="--select 'generated/*.json' --catalogue"
referee-pending:
	uv run python -m scripts.write_referee_pending $(REFEREE_ARGS)

# The static gate, the first step of `gate`, and the Python API's tests.
check-ci: rust-lint python-check python-runtime-copy fensu syntax-coverage website-figures website-examples depth-probe instruction-counts corpus-verdicts evidence-pin-check route-shards clutter-guard form-list form-progress tree-walls engine-free bundled-extensions crate-pins dialect-builds generated-cases dialect-rule-codes-check syntax-obligations syntax-cases dialect-cases dialect-validate check-postgres-hand-receipts step-proofs referee-cases translation-files python-api distribution-notices replay-scope ## The static gate CI runs.

# The evidence crate compiles in a copy of the package's Python runtime, so the crate's packages and the
# sqlbabel-cli source distribution carry it; replays must run exactly what the package ships.
python-runtime-copy:
	@diff -r --exclude=__pycache__ python/src/sqlbabel/python_runtime crates/sqlbabel-evidence/src/replay/python/python_runtime \
	  || { echo "crates/sqlbabel-evidence/src/replay/python/python_runtime differs from python/src/sqlbabel/python_runtime; copy it again"; exit 1; }

# Each distribution ships the licence and third-party notices; its copies must match the root files.
distribution-notices:
	@for dir in python crates/sqlbabel; do \
	  for file in LICENSE THIRD_PARTY_NOTICES; do \
	    cmp -s "$$file" "$$dir/$$file" || { echo "$$dir/$$file differs from $$file; copy it again"; exit 1; }; \
	  done; \
	done

# The gate builds everything it runs once, in `gate-build`: one profile, GATE_PROFILE (Cargo.toml's
# `gate`), and one feature set, GATE_FEATURES. Cargo unifies features per invocation, so a build of a
# single package would resolve them differently and compile the workspace again. The test binaries
# run RUST_TEST_JOBS at a time; any failure fails the target.
GATE_PROFILE ?= gate
GATE_FEATURES = sqlbabel-python/extension-module
GATE_DIR = $(or $(CARGO_TARGET_DIR),target)/$(GATE_PROFILE)
RUST_TEST_PROFILE ?= $(GATE_PROFILE)
RUST_TEST_JOBS ?= 4

test: test-rust test-python

# Every workspace crate, binary and test target, and the Python module, for the steps after it.
gate-build: | .venv/bin/python
	cargo build --locked --profile $(GATE_PROFILE) --workspace --all-targets --features $(GATE_FEATURES) \
	  --message-format=json-render-diagnostics > $(PYTHON_BUILD_JSON)

test-rust: gate-build
	$(TEST_EVIDENCE) RUST_TEST_JOBS=$(RUST_TEST_JOBS) RUST_TEST_FEATURES=$(GATE_FEATURES) \
	  scripts/run_rust_tests.sh $(RUST_TEST_PROFILE)

# One crate's tests in the gate profile, for the edit-test loop; it builds only that crate's graph.
test-crate: ## One crate's tests: make test-crate CRATE=sqlbabel-evidence.
	@test -n "$(CRATE)" || { echo "test-crate: name the crate, as in make test-crate CRATE=sqlbabel-evidence" >&2; exit 2; }
	$(TEST_EVIDENCE) cargo test --locked --profile $(GATE_PROFILE) -p $(CRATE)

# What every merge to main must pass, on the exact head: the static gate and the Rust tests. It does
# not replay the recorded cases; `make verify-recorded` does, and CI runs it on every pull request.
check-merge: check-ci test-rust ## The merge gate: check-ci and the Rust tests; it replays no recordings.

test-python: python-api
	$(TEST_EVIDENCE) uv run pytest $(filter-out $(PYTHON_API_TESTS),$(PYTHON_TESTS)) --ignore=$(PYTHON_API_TESTS) \
	  -n auto --dist loadfile

# The build python-module copies from. `python-build`, the default, compiles only the module's
# library and the `sqlbabel` binary; CI sets `gate-build`, so its one gate build serves every step.
PYTHON_MODULE_BUILD ?= python-build

# The Python module's library and the `sqlbabel` binary, in the gate profile with the gate features.
# Cargo unifies features over only these two, so the crates whose features the rest of the workspace
# widens compile apart from gate-build's.
python-build: | .venv/bin/python
	mkdir -p $(dir $(PYTHON_BUILD_JSON))
	cargo build --locked --profile $(GATE_PROFILE) -p sqlbabel-python --lib -p sqlbabel --bin sqlbabel \
	  --features $(GATE_FEATURES) --message-format=json-render-diagnostics > $(PYTHON_BUILD_JSON)

# The `sqlbabel` Python module, built from the workspace into its package, where the tests import it.
# The DuckDB library it links goes next to it, where its rpath looks.
python-module: $(PYTHON_MODULE_BUILD)
	cp $(GATE_DIR)/lib_native.so $(PYTHON_MODULE)
	cp "$$(jq -r 'select(.reason == "build-script-executed" and (.package_id | contains("libduckdb-sys"))) \
	  | .linked_paths[] | sub("^[a-z]*="; "")' $(PYTHON_BUILD_JSON) | head -1)/libduckdb.so" \
	  $(PYTHON_PACKAGE)/

# The API tests compare the module's reports with the command line's, both built with GATE_PROFILE.
python-api: python-module ## Build the Python module and run its API tests.
	SQLBABEL_BIN=$(abspath $(GATE_DIR)/sqlbabel) \
	  LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) uv run pytest $(PYTHON_API_TESTS) -n auto --dist loadfile

# A local wheel of the Python module in target/wheels; never published.
python-wheel: | .venv/bin/python
	cd python && uvx --from "maturin[patchelf]>=1.9,<2" maturin build --release --locked

# Replays every recorded case on DuckDB; every rule and equivalence needs a passed case. CI and
# `make gate` both run verify-recorded, so these are the one set of verify flags.
# Backup pushes may drop --require-verified; failed cases and error findings still block.
VERIFY_FLAGS ?= --require-verified --strict-errors
# The cargo profile `pending` and a narrowed check-convert build with; verify-recorded runs the gate
# build's binary.
VERIFY_PROFILE ?= release
# Verify reports evidence coverage (docs/coverage.md) and writes it to COVERAGE_REPORT as JSON.
# REQUIRE_COVERAGE=1 fails on any gap; it stays 0 until the generated hazard cases are recorded.
COVERAGE_REPORT ?= target/coverage-report.json
REQUIRE_COVERAGE ?= 0
# The interpreter that replays cases calling Python functions; it needs the dev group's duckdb.
VERIFY_PYTHON ?= $(CURDIR)/.venv/bin/python
COVERAGE_FLAGS := --coverage-json $(COVERAGE_REPORT) $(if $(filter 1,$(REQUIRE_COVERAGE)),--require-coverage,)

# Verify also writes each recorded statement's translation outcome to TRANSLATION_STATEMENTS, which
# `syntax-coverage results` links to catalogue forms. It fails unless
# coverage/translation/results-baseline.json holds the measure exactly, and on any regression
# against the baseline at RESULTS_BASE, the target branch.
TRANSLATION_STATEMENTS ?= target/translation-statements.json
TRANSLATION_REPORT ?= target/translation-results.json
RESULTS_BASE ?= $(EVIDENCE_BASE)
RESULTS_BASE_FILE := target/translation-results-base.json

# Verify also writes the bytes of DuckDB SQL each converted case emits to SQL_SIZES, which must equal
# coverage/sql-size/baseline.json and must not grow against the baseline at RESULTS_BASE beyond what
# coverage/sql-size/allowances.toml rules.
SQL_SIZES ?= target/sql-sizes.json
SQL_SIZE_BASELINE := coverage/sql-size/baseline.json
SQL_SIZE_BASE_FILE := target/sql-size-base.json
SQL_SIZE_ALLOWANCES := coverage/sql-size/allowances.toml

# With REPLAY_CACHE set, verify reuses the judgements a run left there for every case whose
# conversion and recording are unchanged, and replays the rest. The cache is scoped to a digest of
# the full-replay paths in scripts/replay_scope and of the dialect's own evidence pin, so a change
# under them replays every case, and moving a dialect's pin replays that dialect's cases.
REPLAY_CACHE ?=
REPLAY_FLAGS = $(if $(REPLAY_CACHE),--replay-cache $(REPLAY_CACHE) --replay-scope $(shell uv run --no-sync python -m scripts.select_replay digest --dialect snowflake))

# verify runs the binary python-module builds, with the DuckDB library it puts beside the module.
verify-recorded: python-module ## Replay every recorded translation on DuckDB; check-convert DIALECT=snowflake runs it.
	mkdir -p $(dir $(COVERAGE_REPORT))
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel verify $(VERIFY_FLAGS) $(COVERAGE_FLAGS) \
	  --python $(VERIFY_PYTHON) $(REPLAY_FLAGS) \
	  $(call convert_paths,snowflake) --audit-results $(call convert_dir,snowflake,repeats) \
	  --translation-statements $(TRANSLATION_STATEMENTS) --sql-sizes $(SQL_SIZES)
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel audit --compare \
	  $(call convert_paths,snowflake) --audit-results $(call convert_dir,snowflake,repeats) > target/audit-snowflake.txt \
	  || { grep -v '  matched  ' target/audit-snowflake.txt; exit 1; }
	$(MAKE) translation-results
	$(MAKE) sql-sizes
	@set -e; for dialect in $(VERIFY_DIALECTS); do $(MAKE) --no-print-directory verify-dialect DIALECT=$$dialect; done

# The other source dialects' recorded translations, each replayed under its own policy and measured
# against coverage/translation-<dialect>/results-baseline.json and the baseline at RESULTS_BASE.
# Rules and equivalences are Snowflake's, so --require-verified applies to its replay only.
VERIFY_DIALECTS ?= databricks postgres sqlite bigquery duckdb clickhouse
DIALECT_STATEMENTS = target/translation-statements-$(DIALECT).json
DIALECT_RESULTS_BASE_FILE = target/translation-results-base-$(DIALECT).json
# A dialect's verify also writes the bytes of DuckDB SQL each converted case emits. A dialect opts into
# the size ratchet by committing coverage/sql-size/baseline-<dialect>.json, which its sizes must then
# equal and must not grow against at RESULTS_BASE beyond what SQL_SIZE_ALLOWANCES rules.
DIALECT_SQL_SIZES = target/sql-sizes-$(DIALECT).json
DIALECT_SQL_SIZE_BASELINE = coverage/sql-size/baseline-$(DIALECT).json
DIALECT_SQL_SIZE_BASE_FILE = target/sql-size-base-$(DIALECT).json
# The audit compares each recorded case's repeat with its stored result; a dialect's
# coverage/translation-<dialect>/nondeterministic.toml names the cases that read the clock or otherwise
# change between recordings, which it lists as exempt with the reason, counts apart and never counts as
# matched. Every case that is not matched is printed.
DIALECT_NONDETERMINISTIC = $(if $(wildcard coverage/translation-$(DIALECT)/nondeterministic.toml),--nondeterministic coverage/translation-$(DIALECT)/nondeterministic.toml)
DIALECT_REPLAY_FLAGS = $(if $(REPLAY_CACHE),--replay-cache $(REPLAY_CACHE:.json=-$(DIALECT).json) \
  --replay-scope $(shell uv run --no-sync python -m scripts.select_replay digest --dialect $(DIALECT)))
verify-dialect: python-module gate-build
	@test -n "$(filter $(DIALECT),$(VERIFY_DIALECTS))" || { echo "$@: name DIALECT, one of $(VERIFY_DIALECTS)" >&2; exit 2; }
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel verify --strict-errors \
	  --evidence crates/sqlbabel-policy/policy-$(DIALECT).toml --python $(VERIFY_PYTHON) $(DIALECT_REPLAY_FLAGS) \
	  $(call convert_paths,$(DIALECT)) --translation-statements $(DIALECT_STATEMENTS) --sql-sizes $(DIALECT_SQL_SIZES)
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel audit --compare \
	  --evidence crates/sqlbabel-policy/policy-$(DIALECT).toml $(call convert_paths,$(DIALECT)) \
	  --audit-results $(call convert_dir,$(DIALECT),repeats) $(DIALECT_NONDETERMINISTIC) > target/audit-$(DIALECT).txt \
	  || { grep -v '  matched  ' target/audit-$(DIALECT).txt; exit 1; }
	@grep -v '  matched  ' target/audit-$(DIALECT).txt || true
ifneq ($(filter bigquery duckdb,$(DIALECT)),)
# These cases already had a repeat. Check both recordings, but count the case only once.
	@manifest=$(abspath coverage/translation-$(DIALECT)/uncached-repeats.sha256); \
	  cd $(call convert_dir,$(DIALECT),.) && sha256sum --quiet --check "$$manifest" && \
	  diff -u <(awk '$$2 ~ /^uncached\// {print $$2}' "$$manifest" | LC_ALL=C sort) \
	          <(find uncached/repeats ! -type d -print | LC_ALL=C sort)
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel audit --compare \
	  --evidence crates/sqlbabel-policy/policy-$(DIALECT).toml $(call convert_paths,$(DIALECT)) \
	  --audit-results $(call convert_dir,$(DIALECT),uncached/repeats) > target/audit-uncached-$(DIALECT).txt \
	  || { grep -v '  matched  ' target/audit-uncached-$(DIALECT).txt; exit 1; }
endif
	@if git show $(RESULTS_BASE):coverage/translation-$(DIALECT)/results-baseline.json > $(DIALECT_RESULTS_BASE_FILE) 2>/dev/null; \
	  then against="--against $(DIALECT_RESULTS_BASE_FILE)"; \
	  else echo "verify-dialect: $(RESULTS_BASE) has no $(DIALECT) baseline; checking the committed one only"; against=; fi; \
	  $(GATE_DIR)/syntax-coverage results $(DIALECT_STATEMENTS) --root $(call suite_dir,syntax,$(DIALECT)) \
	    --evidence $(call syntax_evidence_dir,$(DIALECT)) --cases $(call convert_dir,$(DIALECT),cases) \
	    --policy crates/sqlbabel-policy/policy-$(DIALECT).toml $$against
	@if test -f $(DIALECT_SQL_SIZE_BASELINE); then \
	  if git show $(RESULTS_BASE):$(DIALECT_SQL_SIZE_BASELINE) > $(DIALECT_SQL_SIZE_BASE_FILE) 2>/dev/null; \
	  then against="--against $(DIALECT_SQL_SIZE_BASE_FILE)"; \
	  else echo "verify-dialect: $(RESULTS_BASE) has no $(DIALECT) size baseline; checking the committed one only"; against=; fi; \
	  uv run python -m scripts.check_sql_sizes $(DIALECT_SQL_SIZES) --baseline $(DIALECT_SQL_SIZE_BASELINE) \
	    --allowances $(SQL_SIZE_ALLOWANCES) $$against; fi
ifeq ($(DIALECT),duckdb)
	$(MAKE) verify-duckdb-clickhouse verify-duckdb-databricks verify-duckdb-snowflake
endif

.PHONY: verify-duckdb-clickhouse verify-duckdb-databricks verify-duckdb-snowflake
DUCKDB_TARGET_POLICY = crates/sqlbabel-policy/policy-duckdb-$*.toml
DUCKDB_TARGET_PATHS = --evidence $(DUCKDB_TARGET_POLICY) --cases $(call convert_dir,duckdb,cases) \
  --results $(call convert_dir,duckdb,$*/results)
verify-duckdb-clickhouse verify-duckdb-databricks verify-duckdb-snowflake: verify-duckdb-%: python-module gate-build
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel verify --strict-errors \
	  $(DUCKDB_TARGET_PATHS) --translation-statements target/translation-statements-duckdb-$*.json \
	  --json > target/verify-duckdb-$*.json
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel audit --compare $(DUCKDB_TARGET_PATHS) \
	  --audit-results $(call convert_dir,duckdb,$*/repeats) > target/audit-duckdb-$*.txt
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) uv run python -m scripts.check_duckdb_refusals $* \
	  $(GATE_DIR)/sqlbabel $(call syntax_evidence_dir,duckdb) target/verify-duckdb-$*.json
	@if git show $(RESULTS_BASE):coverage/translation-duckdb/$*/results-baseline.json > target/base-duckdb-$*.json 2>/dev/null; \
	  then against="--against target/base-duckdb-$*.json"; else against=; fi; \
	  $(GATE_DIR)/syntax-coverage results target/translation-statements-duckdb-$*.json $(DUCKDB_RESULTS_ROOTS) \
	    --policy $(DUCKDB_TARGET_POLICY) --report target/translation-results-duckdb-$*.json $$against

verify-changed: ## Replay only the recorded cases whose conversion changed since the last verify-changed.
	$(MAKE) verify-recorded REPLAY_CACHE=$(or $(REPLAY_CACHE),target/replay-cache.json)

# Validates a pull request's branch, title and description as the Pull Request Metadata check does.
check-pr-metadata: ## Check PR metadata: make check-pr-metadata PR_TITLE='fix: …' PR_BODY_FILE=body.md.
	@test -n "$(PR_TITLE)" || { echo "PR_TITLE is required" >&2; exit 2; }
	@test -n "$(PR_BODY_FILE)" || { echo "PR_BODY_FILE is required" >&2; exit 2; }
	uv run python -m scripts.validate_pr_metadata --title "$(PR_TITLE)" --body-file "$(PR_BODY_FILE)"

# Fails when a declared full-replay or replay-input path matches no tracked file.
replay-scope:
	uv run python -m scripts.select_replay check

# The suites, one pattern for every dialect; README.md, "Running the suites", walks through them.
# DIALECT is always named, so no dialect is the unnamed default. The check- targets replay committed
# evidence offline and need no account; the record- targets need the dialect's engine or account,
# and refuse when RECORDER=0, as in CI.
DIALECT ?=
SUITE_DIALECTS := snowflake duckdb postgres sqlite bigquery databricks clickhouse sqlserver
# Where a suite's committed inputs for a dialect live: $(call suite_dir,<suite>,<dialect>). Every
# suite target reads its paths from here, so moving the inputs changes this one definition.
suite_dir = $(if $(filter syntax,$(1)),$(if $(filter snowflake,$(2)),coverage/syntax,coverage/syntax-$(2)),cases)
SYNTAX_ROOT = $(call suite_dir,syntax,$(DIALECT))
# Where the recorded evidence is: the snapshot of the commit evidence.toml pins for the dialect.
# $(call convert_dir,<dialect>,cases|results|repeats) is a translation suite's cases, recorded rows and
# re-recordings; SYNTAX_EVIDENCE points the checker at DIALECT's recorded syntax cases and receipts.
convert_dir = $(call evidence_root,$(1))/convert/$(1)/$(2)
convert_paths = --cases $(call convert_dir,$(1),cases) --results $(call convert_dir,$(1),results)
SYNTAX_EVIDENCE = --evidence $(call syntax_evidence_dir,$(DIALECT))
# Points the tests that read the recorded evidence at the pinned snapshot of each dialect they read.
TEST_EVIDENCE = SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE=$(call evidence_root,snowflake) \
  SQLBABEL_EVIDENCE_ROOT_DATABRICKS=$(call evidence_root,databricks) \
  SQLBABEL_EVIDENCE_ROOT_SQLITE=$(call evidence_root,sqlite) \
  SQLBABEL_EVIDENCE_ROOT_POSTGRES=$(call evidence_root,postgres) \
  SQLBABEL_EVIDENCE_ROOT_DUCKDB=$(call evidence_root,duckdb) \
  SQLBABEL_EVIDENCE_ROOT_CLICKHOUSE=$(call evidence_root,clickhouse) \
  SQLBABEL_EVIDENCE_ROOT_BIGQUERY=$(call evidence_root,bigquery)
CONVERT_CASES = $(call convert_dir,$(DIALECT),cases)
# The referee that records each dialect's syntax receipts on its engine, with the arguments its
# coverage README gives passed in RECORD_ARGS. Snowflake's capture tool is not in the repository
# yet.
RECORD_SYNTAX_duckdb = uv run python -m scripts.run_duckdb_receipts run
RECORD_SYNTAX_sqlite = uv run python -m scripts.run_sqlite_receipts run
RECORD_SYNTAX_bigquery = uv run -q --no-project --with google-auth --with requests python -m scripts.run_bigquery_receipts run
RECORD_SYNTAX_databricks = uv run python -m scripts.run_databricks_receipts run
RECORD_SYNTAX_clickhouse = uv run python -m scripts.run_clickhouse_receipts run --skip-cloud coverage/syntax-clickhouse/cloud.toml
# PostgreSQL's raw parser (pg_query, libpg_query) checks each parse-time refusal; only recording builds it.
POSTGRES_RAW_PARSER_DIR = $(or $(CARGO_TARGET_DIR),target)/postgres-raw-parser
RECORD_SYNTAX_postgres = cargo build --release --locked --manifest-path recorder/postgres-raw-parser/Cargo.toml \
  --target-dir $(POSTGRES_RAW_PARSER_DIR) && uv run python -m scripts.run_postgres_receipts run \
  --image postgres@sha256:bd5dfa494a5a259704365813dbfa5fa6b3e69be7348d43b547f540c730478583 \
  --raw-parser $(POSTGRES_RAW_PARSER_DIR)/release/sqlbabel-postgres-raw-parser

define suite_dialect
@case " $(SUITE_DIALECTS) " in *" $(DIALECT) "*) ;; *) \
  echo "$@: name the dialect, as in make $@ DIALECT=snowflake; one of $(SUITE_DIALECTS)" >&2; exit 2;; esac
endef

define convert_dialect
@test "$(DIALECT)" = snowflake || { \
  echo "$@: name DIALECT=snowflake; Snowflake is the only source dialect today, and every conversion targets DuckDB" >&2; exit 2; }
endef

define recording
@test "$(RECORDER)" = 1 || { echo "$@: recording is off when RECORDER=$(RECORDER)" >&2; exit 2; }
endef

help: ## List the suite and gate targets.
	@awk -F':.*## ' '/^[a-z][a-z-]*:.*## /{printf "  %-15s %s\n", $$1, $$2}' $(firstword $(MAKEFILE_LIST))

pending: ## What DIALECT has not recorded yet, in both suites.
	$(suite_dialect)
	$(if $(wildcard $(SYNTAX_ROOT)),$(MAKE) --no-print-directory gate-build)
	$(if $(wildcard $(SYNTAX_ROOT)),$(GATE_DIR)/syntax-coverage missing --root $(SYNTAX_ROOT) $(SYNTAX_EVIDENCE),@echo "pending: $(DIALECT) has no syntax suite yet")
	$(if $(filter snowflake,$(DIALECT)),cargo run --profile $(VERIFY_PROFILE) --locked -p sqlbabel -- pending $(call convert_paths,$(DIALECT)),@echo "pending: $(DIALECT) has no translation suite; Snowflake is the only source dialect today")

# Every receipted case the parser contradicts must be in the root's receipt-disagreements.toml,
# which only shrinks: an entry the target branch (EVIDENCE_BASE) does not have fails, as does one
# the parser now agrees with.
# A receipt refused as syntax whose case EVIDENCE_BASE's baseline judged and is now gone, orphaned
# or adopted, fails too, unless the file's removed_cases gives the reason.
DISAGREEMENTS := receipt-disagreements.toml
DISAGREEMENTS_BASE_FILE = target/receipt-disagreements-base-$(DIALECT).toml
BASELINE_BASE_FILE = target/baseline-base-$(DIALECT).json
check-syntax: ## Rerun DIALECT's parser against its recorded syntax evidence, offline.
	$(suite_dialect)
	@test -d $(SYNTAX_ROOT) || { echo "check-syntax: $(DIALECT) has no recorded syntax evidence yet" >&2; exit 2; }
ifeq ($(DIALECT),sqlserver)
	cargo build --locked --profile $(GATE_PROFILE) -p sqlbabel-coverage-check --bin syntax-coverage
	uv run python -m scripts.check_sqlserver_receipts $(GATE_DIR)/syntax-coverage
else
	@test "$(REQUIRE_BASELINE)" != 1 || test -f $(SYNTAX_ROOT)/baseline.json || { \
	  echo "check-syntax: $(SYNTAX_ROOT)/baseline.json is missing, so nothing would catch a lost form or obligation" >&2; exit 2; }
	$(MAKE) --no-print-directory gate-build
	@if test ! -f $(SYNTAX_ROOT)/baseline.json; then \
	  $(GATE_DIR)/syntax-coverage summary --root $(SYNTAX_ROOT) $(SYNTAX_EVIDENCE); \
	elif ! git rev-parse --verify --quiet '$(EVIDENCE_BASE)^{commit}' > /dev/null; then \
	  echo "check-syntax: EVIDENCE_BASE $(EVIDENCE_BASE) is not a commit here" >&2; exit 2; \
	elif mkdir -p target && git show $(EVIDENCE_BASE):$(SYNTAX_ROOT)/$(DISAGREEMENTS) > $(DISAGREEMENTS_BASE_FILE) 2>/dev/null; then \
	  if git show $(EVIDENCE_BASE):$(SYNTAX_ROOT)/baseline.json > $(BASELINE_BASE_FILE) 2>/dev/null; \
	  then against="--baseline-against $(BASELINE_BASE_FILE)"; else against=; fi; \
	  $(GATE_DIR)/syntax-coverage diff --root $(SYNTAX_ROOT) $(SYNTAX_ROOT)/baseline.json \
	    --disagreements-against $(DISAGREEMENTS_BASE_FILE) $$against $(SYNTAX_EVIDENCE); \
	else echo "check-syntax: $(EVIDENCE_BASE) has no $(SYNTAX_ROOT)/$(DISAGREEMENTS); checking the committed one only"; \
	  $(GATE_DIR)/syntax-coverage diff --root $(SYNTAX_ROOT) $(SYNTAX_ROOT)/baseline.json $(SYNTAX_EVIDENCE); fi
endif

record-syntax: ## Record DIALECT's syntax receipts on its engine; options in RECORD_ARGS.
	$(suite_dialect)
	$(recording)
	@test $(DIALECT) != snowflake || { \
	  echo "record-syntax: Snowflake's syntax capture tool is not public yet; it comes into the repository with the evidence move" >&2; exit 2; }
	@test -n "$(RECORD_SYNTAX_$(DIALECT))" || { echo "record-syntax: $(DIALECT)'s syntax referee is not in the repository yet" >&2; exit 2; }
	$(RECORD_SYNTAX_$(DIALECT)) $(RECORD_ARGS)

check-convert: ## Replay DIALECT's recorded translations on DuckDB, offline; CASES (a case folder, e.g. temporal) narrows it.
	$(convert_dialect)
	$(if $(CASES),cargo run --profile $(VERIFY_PROFILE) --locked -p sqlbabel -- verify --strict-errors --cases $(CONVERT_CASES)/$(CASES) \
	  --results $(call convert_dir,snowflake,results) --audit-results $(call convert_dir,snowflake,repeats) --python $(VERIFY_PYTHON))
	$(if $(CASES),,$(MAKE) --no-print-directory verify-recorded)

# Recording writes into the evidence clone's working tree once the evidence is pinned, never into
# the read-only snapshot; commit it there, then pin it with `make evidence-pin DIALECT=<dialect>`.
record-convert: EVIDENCE = working
record-convert: ## Record DIALECT's pending translation cases on Snowflake; options in RECORD_ARGS.
	$(convert_dialect)
	$(recording)
	cargo run --profile $(VERIFY_PROFILE) --locked -p sqlbabel -- pending $(call convert_paths,$(DIALECT))
	uv run sqlbabel-record --results $(call convert_dir,$(DIALECT),results) $(RECORD_ARGS)

# The generated-SQL size ratchet over the sizes verify wrote; see verify-recorded.
sql-sizes:
	@if git show $(RESULTS_BASE):$(SQL_SIZE_BASELINE) > $(SQL_SIZE_BASE_FILE) 2>/dev/null; \
	  then against="--against $(SQL_SIZE_BASE_FILE)"; \
	  else echo "sql-sizes: $(RESULTS_BASE) has no baseline; checking the committed one only"; against=; fi; \
	  uv run python -m scripts.check_sql_sizes $(SQL_SIZES) --baseline $(SQL_SIZE_BASELINE) \
	    --allowances $(SQL_SIZE_ALLOWANCES) $$against

# Rewrites coverage/sql-size/baseline.json from the sizes the last verify-recorded wrote; with DIALECT,
# that dialect's baseline from the sizes its last verify-dialect wrote.
sql-size-baseline:
	uv run python -m scripts.check_sql_sizes $(if $(DIALECT),$(DIALECT_SQL_SIZES) --baseline $(DIALECT_SQL_SIZE_BASELINE),$(SQL_SIZES) --baseline $(SQL_SIZE_BASELINE)) --update

# Times the converted VARIANT and decimal division examples over a million rows against hand-written
# DuckDB SQL, and fails when one's time over its reference exceeds twice the ratio
# coverage/sql-size/benchmarks.json records. SQL_BENCHMARK_ARGS=--update records the ratios.
SQL_BENCHMARK_ARGS ?=
sql-benchmark:
	cargo build --locked --release -p sqlbabel
	target="$${CARGO_TARGET_DIR:-target}"; \
	  library="$$(ls "$$target"/duckdb-download/*/*/libduckdb.so 2>/dev/null | head -1)"; \
	  test -n "$$library" || { echo "sql-benchmark: no libduckdb.so under $$target/duckdb-download" >&2; exit 1; }; \
	  LD_LIBRARY_PATH="$$(dirname "$$library")" uv run python -m scripts.benchmark_sql --sqlbabel "$$target/release/sqlbabel" \
	  --budget coverage/sql-size/benchmarks.json $(SQL_BENCHMARK_ARGS)

# The two roots `syntax-coverage results` reads cases from, and the only ones: Snowflake's recorded
# syntax cases and the recorded translation cases its obligations cite, both in the pinned evidence.
RESULTS_ROOTS = --evidence $(call syntax_evidence_dir,snowflake) --cases $(call convert_dir,snowflake,cases)
# The same for Databricks, whose translation files are coverage/translation-databricks; its
# obligations are rebuilt from the cases and must equal the committed ones.
DATABRICKS_RESULTS_ROOTS = --root $(call suite_dir,syntax,databricks) \
  --evidence $(call syntax_evidence_dir,databricks) --cases $(call convert_dir,databricks,cases)
# The same for PostgreSQL, whose translation files are coverage/translation-postgres.
POSTGRES_RESULTS_ROOTS = --root $(call suite_dir,syntax,postgres) \
  --evidence $(call syntax_evidence_dir,postgres) --cases $(call convert_dir,postgres,cases)
# The same for SQLite, whose translation files are coverage/translation-sqlite.
SQLITE_RESULTS_ROOTS = --root $(call suite_dir,syntax,sqlite) \
  --evidence $(call syntax_evidence_dir,sqlite) --cases $(call convert_dir,sqlite,cases)
# The same for BigQuery, whose translation files are coverage/translation-bigquery.
BIGQUERY_RESULTS_ROOTS = --root $(call suite_dir,syntax,bigquery) \
  --evidence $(call syntax_evidence_dir,bigquery) --cases $(call convert_dir,bigquery,cases)
# The same for DuckDB, whose cases are converted to BigQuery; its translation files are
# coverage/translation-duckdb.
DUCKDB_RESULTS_ROOTS = --root $(call suite_dir,syntax,duckdb) \
  --evidence $(call syntax_evidence_dir,duckdb) --cases $(call convert_dir,duckdb,cases)

# Every case's hash, which `sqlbabel pending --hashes` lists so the Databricks and PostgreSQL
# obligation builds can read each generated error-parity case's source receipt.
OBLIGATION_HASHES = target/obligation-hashes
# The same for ClickHouse, whose translation files are coverage/translation-clickhouse.
CLICKHOUSE_RESULTS_ROOTS = --root $(call suite_dir,syntax,clickhouse) \
  --evidence $(call syntax_evidence_dir,clickhouse) --cases $(call convert_dir,clickhouse,cases)

# The translation files and every case they cite, read from RESULTS_ROOTS as translation-results
# reads them, without a replay; check-ci runs it so a gate without verify-recorded still reads them.
# It credits no form: effect receipts are checked by the full measure, which fails on any missing
# or stale one and credits an effect form only through statements that cite their receipt.
translation-files: gate-build python-module
	$(GATE_DIR)/syntax-coverage results --files-only $(RESULTS_ROOTS)
	$(GATE_DIR)/syntax-coverage results --files-only $(DATABRICKS_RESULTS_ROOTS)
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel pending \
	  --evidence crates/sqlbabel-policy/policy-databricks.toml $(call convert_paths,databricks) \
	  --out $(OBLIGATION_HASHES)/databricks --hashes $(OBLIGATION_HASHES)/databricks.json
	uv run python -m scripts.build_translation_obligations_databricks --check --cases $(call convert_dir,databricks,cases) \
	  --hashes $(OBLIGATION_HASHES)/databricks.json --receipts $(call convert_dir,databricks,results)
	$(GATE_DIR)/syntax-coverage results --files-only $(POSTGRES_RESULTS_ROOTS)
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel pending \
	  --evidence crates/sqlbabel-policy/policy-postgres.toml $(call convert_paths,postgres) \
	  --out $(OBLIGATION_HASHES)/postgres --hashes $(OBLIGATION_HASHES)/postgres.json
	uv run python -m scripts.build_translation_obligations_postgres --check --cases $(call convert_dir,postgres,cases) \
	  --hashes $(OBLIGATION_HASHES)/postgres.json --receipts $(call convert_dir,postgres,results)
	$(GATE_DIR)/syntax-coverage results --files-only $(SQLITE_RESULTS_ROOTS)
	uv run python -m scripts.build_translation_obligations_sqlite --check --cases $(call convert_dir,sqlite,cases)
	$(GATE_DIR)/syntax-coverage results --files-only $(BIGQUERY_RESULTS_ROOTS)
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel pending \
	  --evidence crates/sqlbabel-policy/policy-bigquery.toml $(call convert_paths,bigquery) \
	  --out $(OBLIGATION_HASHES)/bigquery --hashes $(OBLIGATION_HASHES)/bigquery.json
	uv run python -m scripts.build_translation_obligations_bigquery --check --cases $(call convert_dir,bigquery,cases) \
	  --hashes $(OBLIGATION_HASHES)/bigquery.json --receipts $(call convert_dir,bigquery,results)
	$(GATE_DIR)/syntax-coverage results --files-only $(DUCKDB_RESULTS_ROOTS)
	uv run python -m scripts.build_translation_obligations_duckdb --check --cases $(call convert_dir,duckdb,cases)
	$(GATE_DIR)/syntax-coverage results --files-only $(CLICKHOUSE_RESULTS_ROOTS)
	uv run python -m scripts.build_translation_obligations_clickhouse --check --cases $(call convert_dir,clickhouse,cases)

# The result-matching measure over the statements verify wrote, under the policy verify judged them
# by; see verify-recorded.
translation-results: gate-build
	@if git show $(RESULTS_BASE):coverage/translation/results-baseline.json > $(RESULTS_BASE_FILE) 2>/dev/null; \
	  then against="--against $(RESULTS_BASE_FILE)"; \
	  else echo "translation-results: $(RESULTS_BASE) has no baseline; checking the committed one only"; against=; fi; \
	  $(GATE_DIR)/syntax-coverage results \
	    $(TRANSLATION_STATEMENTS) $(RESULTS_ROOTS) --policy crates/sqlbabel-policy/policy.toml \
	    --report $(TRANSLATION_REPORT) $$against

# Keep the resolved catalogue (including held obligations) alongside the two conversions per case.
.PHONY: reader-contracts reader-contracts-bigquery reader-build
reader-build: | .venv/bin/python
	mkdir -p $(dir $(PYTHON_BUILD_JSON))
	cargo build --locked --profile $(GATE_PROFILE) -p sqlbabel-python -p sqlbabel -p sqlbabel-coverage-check \
	  --lib --bin sqlbabel --bin syntax-coverage --example reader_contracts --example route_setup --features $(GATE_FEATURES) \
	  --message-format=json-render-diagnostics > $(PYTHON_BUILD_JSON)

.PHONY: reader-prepare
reader-prepare:
	@test "$(EVIDENCE)" != working && git diff --quiet HEAD || { echo 'Reader export requires a clean revision and pinned evidence'; exit 1; }
	$(MAKE) python-module PYTHON_MODULE_BUILD=reader-build

reader-contracts: reader-prepare
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel verify --require-verified --strict-errors \
	  --python $(VERIFY_PYTHON) $(REPLAY_FLAGS) $(call convert_paths,snowflake) \
	  --audit-results $(call convert_dir,snowflake,repeats) --translation-statements $(TRANSLATION_STATEMENTS)
	$(GATE_DIR)/syntax-coverage results $(TRANSLATION_STATEMENTS) $(RESULTS_ROOTS) \
	  --policy crates/sqlbabel-policy/policy.toml --route-links target/reader-links.json
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/examples/reader_contracts \
	  target/reader-links.json "$$(git rev-parse HEAD)" $(VERIFY_PYTHON) > target/reader-contracts.jsonl.tmp
	mv target/reader-contracts.jsonl.tmp target/reader-contracts.jsonl

reader-contracts-bigquery: reader-prepare
	mkdir -p target/bigquery
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/sqlbabel verify --strict-errors \
	  --evidence crates/sqlbabel-policy/policy-bigquery.toml --python $(VERIFY_PYTHON) \
	  $(call convert_paths,bigquery) --translation-statements target/bigquery/statements.json
	$(GATE_DIR)/syntax-coverage results target/bigquery/statements.json $(BIGQUERY_RESULTS_ROOTS) \
	  --policy crates/sqlbabel-policy/policy-bigquery.toml --route-links target/bigquery/reader-links.json
	LD_LIBRARY_PATH=$(abspath $(PYTHON_PACKAGE)) $(GATE_DIR)/examples/reader_contracts \
	  target/bigquery/reader-links.json "$$(git rev-parse HEAD)" $(VERIFY_PYTHON) bigquery > target/bigquery/reader-contracts.jsonl.tmp
	mv target/bigquery/reader-contracts.jsonl.tmp target/bigquery/reader-contracts.jsonl

# Compiles DuckShop and DuckShop 10K at SQLBUILD_REF with sqlbuild SQLBUILD_VERSION, as CI does.
# Skipped when DUCKSHOP_DIR already holds that revision.
duckshop-compiled:
	@if [ "$$(cat $(DUCKSHOP_DIR)/.ref 2>/dev/null)" = "$(SQLBUILD_REF) $(SQLBUILD_VERSION)" ]; then \
	  echo "duckshop-compiled: $(DUCKSHOP_DIR) is current"; exit 0; fi; \
	set -e; rm -rf $(DUCKSHOP_DIR); mkdir -p $(DUCKSHOP_DIR); \
	git clone -q --filter=blob:none --no-checkout https://github.com/sqlstack-io/sqlbuild $(DUCKSHOP_DIR)/sqlbuild; \
	git -C $(DUCKSHOP_DIR)/sqlbuild sparse-checkout set benchmarks; \
	git -C $(DUCKSHOP_DIR)/sqlbuild checkout -q $(SQLBUILD_REF); \
	uv venv -q -p 3.12 $(DUCKSHOP_DIR)/venv; \
	VIRTUAL_ENV=$(abspath $(DUCKSHOP_DIR)/venv) uv pip install -q "sqlbuild==$(SQLBUILD_VERSION)"; \
	python3 $(DUCKSHOP_DIR)/sqlbuild/benchmarks/duckshop-10k/generate.py --out $(DUCKSHOP_DIR)/duckshop-10k; \
	(cd $(DUCKSHOP_DIR)/sqlbuild/benchmarks/duckshop/project && $(abspath $(DUCKSHOP_DIR)/venv/bin/sqb) compile); \
	(cd $(DUCKSHOP_DIR)/duckshop-10k && $(abspath $(DUCKSHOP_DIR)/venv/bin/sqb) compile); \
	echo "$(SQLBUILD_REF) $(SQLBUILD_VERSION)" > $(DUCKSHOP_DIR)/.ref

# Converting each compiled DuckShop project, with chained models and a diagnostic for each blocked
# file, must finish within DUCKSHOP_CENSUS_SECONDS. DuckShop 10K takes about 25 s on a development
# machine; 300 s is about twelve times that, room for slower CI runners, so only a pathological
# slowdown fails the gate. Blocked files (exit 1) pass; census failing to run (2) or timing out fails.
DUCKSHOP_CENSUS_SECONDS ?= 300

census-duckshop:
	@for compiled in $(DUCKSHOP_COMPILED); do test -d "$$compiled" || \
	  { echo "census-duckshop: $$compiled is missing; run make duckshop-compiled" >&2; exit 1; }; done
	cargo build --locked --release -p sqlbabel
	for compiled in $(DUCKSHOP_COMPILED); do \
	  status=0; timeout $(DUCKSHOP_CENSUS_SECONDS) cargo run --locked --release -q -p sqlbabel -- \
	    census --chain-models --json "$$compiled" > /dev/null || status=$$?; \
	  [ $$status -le 1 ] \
	    || { echo "census-duckshop: converting $$compiled failed or took over $(DUCKSHOP_CENSUS_SECONDS) s" >&2; exit 1; }; \
	done

# Measures DuckShop with this checkout's own binary and policy: its unit tests on DuckDB, and its
# models converted and run on DuckDB over Snowflake's recorded inputs, compared with Snowflake's
# rows. DUCKSHOP_RESULTS is the recorded results directory, with index-<target>.json beside it.
# Reports go to DUCKSHOP_MEASURE_DIR: tests.json and snowflake.json.
DUCKSHOP_MEASURE_DIR ?= target/duckshop-measure
duckshop-measure: duckshop-compiled
	@test -d "$(DUCKSHOP_RESULTS)" || \
	  { echo "duckshop-measure: set DUCKSHOP_RESULTS to the recorded results directory" >&2; exit 1; }
	cargo build --locked --release -p sqlbabel
	rm -rf $(DUCKSHOP_MEASURE_DIR)
	mkdir -p $(DUCKSHOP_MEASURE_DIR)/converted $(DUCKSHOP_MEASURE_DIR)/guards
	set -e; target="$${CARGO_TARGET_DIR:-target}"; \
	library="$$(dirname "$$(ls "$$target"/duckdb-download/*/*/libduckdb.so | head -1)")"; \
	compiled="$(abspath $(word 1,$(DUCKSHOP_COMPILED)))"; out="$(DUCKSHOP_MEASURE_DIR)"; \
	uv run python -m scripts.measure_duckshop project --environment referee/environments/duckshop.json \
	  --recorded "$(DUCKSHOP_RESULTS)" --functions "$$compiled/functions" --out "$$out/project"; \
	SQLBABEL_CONVERTED_DIR="$$out/converted" SQLBABEL_GUARDS_DIR="$$out/guards" \
	  LD_LIBRARY_PATH="$$library" "$$target/release/sqlbabel" census --config sqlbabel.toml --json \
	  --detailed --project "$$out/project" "$$compiled/models" \
	  > "$$out/census.json" || [ $$? -eq 1 ]; \
	uv run python -m scripts.measure_duckshop tests --compiled "$$compiled" \
	  --sqlbabel "$$target/release/sqlbabel" --library "$$library" --out "$$out/tests.json"; \
	uv run python -m scripts.measure_duckshop snowflake --results "$(DUCKSHOP_RESULTS)" \
	  --compiled "$$compiled" --census "$$out/census.json" --converted "$$out/converted" \
	  --guards "$$out/guards" --functions "$$compiled/functions" --project "$$out/project" \
	  --sqlbabel "$$target/release/sqlbabel" --library "$$library" \
	  --work "$$out/work" --out "$$out/snowflake.json"

# Fuzzes each of FUZZ_TARGETS from the corpora's statements for FUZZ_SECONDS: tolerant parsing,
# and strict parsing through to rendered diagnostics.
fuzz-smoke:
	uv run python -m scripts.seed_fuzz_corpus --out $(FUZZ_CORPUS)
	for target in $(FUZZ_TARGETS); do \
	  (cd fuzz && $(FUZZ_CARGO) run --target x86_64-unknown-linux-gnu $$target $(abspath $(FUZZ_CORPUS)) -- \
	    -max_total_time=$(FUZZ_SECONDS) -max_len=4096 -timeout=10 -rss_limit_mb=2048) || exit 1; \
	done

# Everything CI runs: the static gate, the tests, the recorded-case replay, the timed conversion on
# DuckShop, and the fuzz smoke.
# After the static gate, the independent targets run in parallel, each target's output kept
# together; any failure fails the gate. The fuzz smoke and then the SQL timing benchmark run alone
# afterwards, so each gets the machine to itself.
gate: check-ci $(if $(filter command line,$(origin DUCKSHOP_COMPILED)),,duckshop-compiled) ## Everything: check-ci, the tests, the replay, DuckShop, fuzz and the SQL benchmark.
	$(MAKE) -j --output-sync=target gate-parallel
	$(MAKE) fuzz-smoke
	$(MAKE) sql-benchmark

gate-parallel: test-rust test-python verify-recorded census-duckshop

# Example: make census CENSUS_ARGS="path/to/sql --json"
census:
	cargo run --release --locked -p sqlbabel -- census $(CENSUS_ARGS)
