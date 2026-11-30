// The SQLBabel playground: each edit runs the engine (SQLBabel compiled to WebAssembly, in a
// worker) and shows its stages; translated SQL runs in DuckDB-WASM, which downloads in the
// background once the page is idle.

import { DUCKDB_DIR, DUCKDB_EXTENSIONS, DUCKDB_WASM_BYTES } from './duckdb-version.js';
import { ENGINE_DIR, ENGINE_WASM_BYTES } from './engine-version.js';
import { EXAMPLE_GROUPS, EXAMPLES, ROWS, SOURCES, stopLabel } from './examples.js';
import { bracketInfo, escape, highlight, nameAt, previewLimit, rendered, resultTable, underlined } from './spans.js';

const here = (path) => new URL(path, import.meta.url).href;
const ENGINE_WASM = here(`${ENGINE_DIR}sqlbabel_wasm_bg.wasm`);
const DUCKDB_FILES = ['duckdb-browser.mjs', 'duckdb-browser-base.worker.js', 'duckdb-base.wasm'].map((file) => here(DUCKDB_DIR + file));

// The engine and DuckDB live in directories named for their content or version, so a URL never
// changes meaning: the page keeps them in Cache Storage, and a second visit loads them without the
// network whatever the host's cache headers (GitHub Pages sends ten minutes). Earlier versions'
// files are dropped.
const cache = (self.caches ? caches.open('sqlbabel-playground') : Promise.reject()).catch(() => null);
cache.then(async (store) => {
	for (const request of (await store?.keys()) ?? []) if (![ENGINE_WASM, ...DUCKDB_FILES].includes(request.url)) store.delete(request);
});

// `url`'s response, from the cache or the network, reporting its decoded bytes as they arrive.
async function cached(url, onProgress) {
	const store = await cache;
	let response = await store?.match(url).catch(() => undefined);
	if (!response) {
		response = await fetch(url);
		if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
		store?.put(url, response.clone()).catch(() => {});
	}
	if (!onProgress) return response;
	let received = 0;
	const counted = response.body.pipeThrough(
		new TransformStream({
			transform(chunk, controller) {
				received += chunk.byteLength;
				onProgress(received);
				controller.enqueue(chunk);
			},
		}),
	);
	return new Response(counted, { headers: response.headers });
}

// The engine's worker; `engine(op, fields)` resolves with its reply. The page compiles the wasm
// and hands the worker the module, so the download starts with this script, not after the worker
// and its imports load.
const worker = new Worker(here('./worker.js'), { type: 'module' });
const pending = new Map();
let nextId = 0;
const engineReady = new Promise((resolve) => {
	worker.addEventListener('message', ({ data }) => {
		if (data.ready) {
			performance.mark('engine-ready');
			return resolve();
		}
		pending.get(data.id)?.(data);
		pending.delete(data.id);
	});
});
const percent = (received, total) => Math.min(99, Math.floor((received / total) * 100));
cached(ENGINE_WASM, (received) => progress('parse', `loading the engine… ${percent(received, ENGINE_WASM_BYTES)}%`))
	.then((response) => {
		const copy = response.clone();
		// A host that serves .wasm with another type rules out streaming compilation.
		return WebAssembly.compileStreaming(response).catch(async () => WebAssembly.compile(await copy.arrayBuffer()));
	})
	.then((module) => worker.postMessage({ module }))
	.catch((error) => {
		setStage('parse', 'fail', terminal(`<span class="bad">The engine did not load:</span> ${escape(String(error.message ?? error))}`), '');
		selectTab('problems');
	});
function engine(op, fields) {
	const id = ++nextId;
	return new Promise((resolve) => {
		pending.set(id, resolve);
		worker.postMessage({ id, op, ...fields });
	});
}

// Updates a loading stage's subtitle, at most once a frame.
const progressText = {};
function progress(id, text) {
	if (progressText[id] === undefined) {
		requestAnimationFrame(() => {
			const stage = $(`#stage-${id}`);
			if (stage.dataset.status === 'loading') stage.querySelector('.pg-sub').textContent = progressText[id];
			if (id === 'run') renderDuckDBProgress();
			delete progressText[id];
		});
	}
	progressText[id] = text;
}

const $ = (selector) => document.querySelector(selector);
const sqlBox = $('#pg-sql');
const sourcesBox = $('#pg-sources');
const rowsBox = $('#pg-rows');
const sessionBox = $('#pg-session');
const strictBox = $('#pg-strict');
const zoneBox = $('#pg-zone');
const allowList = $('#pg-allow-list');
const tomlBox = $('#pg-toml');
const out = $('#pg-out');

// Every known difference, with whether the defaults allow it, from the engine; `allowed` holds each
// one the reader has ticked or unticked.
let differences = [];
const allowed = new Map();
const isAllowed = (difference) => allowed.get(difference.name) ?? difference.allowed_by_default;
// The choices that differ from the defaults, each a line under [allow].
const allowChanges = () => differences.filter((difference) => isAllowed(difference) !== difference.allowed_by_default);

// The session as [project.session] holds it: TIMEZONE when it is not UTC, then the other parameters.
const PARAMETER = /^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*?)\s*$/;
function sessionParameters() {
	const zone = zoneBox.value.trim();
	const others = sessionBox.value
		.split('\n')
		.map((line) => line.match(PARAMETER))
		.filter(Boolean)
		.map(([, name, value]) => [name.toUpperCase(), value]);
	return zone && zone.toUpperCase() !== 'UTC' ? [['TIMEZONE', zone], ...others] : others;
}
const tomlValue = (value) =>
	/^(true|false)$/i.test(value) ? value.toLowerCase() : /^-?\d+$/.test(value) ? value : JSON.stringify(value);

// The sqlbabel.toml these choices make: only what differs from the defaults.
function configText() {
	const parts = [];
	const session = sessionParameters();
	if (session.length) parts.push(`[project.session]\n${session.map(([name, value]) => `${name} = ${tomlValue(value)}`).join('\n')}`);
	const changes = allowChanges();
	if (changes.length) parts.push(`[allow]\n${changes.map((difference) => `${difference.name} = ${isAllowed(difference)}`).join('\n')}`);
	return parts.join('\n\n');
}

function renderChoices() {
	allowList.innerHTML = differences
		.map(
			(difference) =>
				`<label><input type="checkbox" data-difference="${difference.name}"${isAllowed(difference) ? ' checked' : ''}${strictBox.checked ? ' disabled' : ''} /> ` +
				`<code>${difference.name}</code> <span>${escape(difference.title)}</span></label>`,
		)
		.join('');
	tomlBox.textContent = configText() || '# Empty: the defaults, with the session in UTC.';
}

// The Translate stage's subtitle: what the choices allow beyond the defaults.
function choicesSummary() {
	if (strictBox.checked) return 'strict: no known differences allowed';
	const added = allowChanges().filter(isAllowed);
	return added.length ? `allows: ${added.map((difference) => difference.name).join(', ')}` : 'the defaults';
}

// The engine reads the session from the config's [project.session], as `sqlbabel convert` does.
const settings = () => JSON.stringify({ config: configText(), strict: strictBox.checked });
const marks = $('#pg-marks');
const tip = $('#pg-tip');

// Each stage is a step on the rail above the editor; its output goes below it: the run's rows under
// Results, and every diagnostic under Problems. `label` names the status for screen readers and the
// status bar, and is otherwise the status itself.
const ICONS = { pass: '✓', fail: '✕', refused: '!', skipped: '–' };
const STAGES = ['parse', 'checks', 'translate', 'run'];
function setStage(id, status, body, sub, label) {
	const stage = $(`#stage-${id}`);
	stage.dataset.status = status;
	stage.dataset.label = label ?? status;
	const pill = stage.querySelector('.pg-status');
	pill.className = `pg-status ${status}`;
	pill.innerHTML = `<i aria-hidden="true">${ICONS[status] ?? ''}</i><span class="pg-sr">${escape(label ?? status)}</span>`;
	$(`.pg-body[data-stage="${id}"]`).innerHTML = body ?? '';
	// A stage that stopped the run names the code that stopped it.
	const first = STAGES.slice(0, STAGES.indexOf(id)).every((earlier) => $(`#stage-${earlier}`).dataset.status === 'pass');
	if (status === 'fail' && id !== 'run') sub = first && stageCode[id] ? `${stageCode[id]} · stopped here` : '';
	if (sub !== undefined) stage.querySelector('.pg-sub').textContent = sub;
	renderStatus();
}

// The first diagnostic code of each stage that stopped, for the status bar.
const stageCode = {};
const STAGE_NAMES = { parse: 'Parse', checks: 'Check', translate: 'Translate', run: 'Run' };

// The status bar says how the run went, in the colour of the result; the count on the Problems tab
// counts the diagnostics.
function renderStatus() {
	const status = Object.fromEntries(STAGES.map((id) => [id, $(`#stage-${id}`).dataset.status]));
	const stop = STAGES.find((id) => status[id] !== 'pass');
	const code = stageCode[stop] ? ` · ${stageCode[stop]}` : '';
	let tone = '';
	let text = '';
	if (!stop) [tone, text] = ['ok', '✓ Translated and ran'];
	else if (status[stop] === 'loading' || status[stop] === 'running') text = stop === 'run' ? 'Running in DuckDB…' : 'Loading the engine…';
	else if (stop === 'run' && status.run === 'skipped') [tone, text] = ['ok', '✓ Translated'];
	else if (stop === 'run' && status.run === 'refused') [tone, text] = ['warn', '! Translated, not run here'];
	else if (stop === 'run') [tone, text] = ['bad', '✕ DuckDB raised an error'];
	else if (status[stop] === 'refused') [tone, text] = ['warn', `! Not translated${code}`];
	else if (status[stop] === 'fail') [tone, text] = ['bad', `✕ Stopped at ${STAGE_NAMES[stop]}${code}`];
	else if (status[stop] === 'skipped' && $('.pg-body[data-stage="parse"]').innerHTML) [tone, text] = ['bad', '✕ Stopped before Parse'];
	$('#pg-statusbar').className = `pg-statusbar ${tone}`;
	$('#pg-verdict').textContent = text;
	const terminals = $('#pg-problems').querySelectorAll('.terminal');
	const problems = terminals.length;
	// A problem that points into the SQL opens it in the editor.
	for (const terminal of terminals) {
		const at = terminal.textContent.match(/--> query\.sql:(\d+):(\d+)/);
		if (!at || terminal.dataset.line) continue;
		[terminal.dataset.line, terminal.dataset.column] = [at[1], at[2]];
		terminal.classList.add('jump');
		terminal.tabIndex = 0;
		terminal.title = 'Show in the editor';
	}
	const count = $('#pg-problem-count');
	count.textContent = problems;
	count.hidden = !problems;
	count.className = status.translate === 'refused' ? 'warn' : '';
	$('#pg-no-problems').hidden = problems > 0;
}

function selectTab(name) {
	for (const tab of document.querySelectorAll('.pg-tabs [role=tab]')) {
		const on = tab.id === `tab-${name}`;
		tab.setAttribute('aria-selected', String(on));
		$(`#${tab.getAttribute('aria-controls')}`).hidden = !on;
	}
}

// The DuckDB SQL pane: the translation with line numbers, or why there is none.
function showOutput(html, kind) {
	out.innerHTML = html;
	$('#pg-out-kind').textContent = kind ?? '';
}
// SQL one line per block, so a long line wraps under its own line number.
// Brackets pair across lines, so they are worked out for the whole statement first.
function numbered(sql) {
	const info = bracketInfo(Array.from(sql));
	let at = 0;
	const lines = sql.split('\n').map((line) => {
		const html = highlight(line, at, info);
		at += Array.from(line).length + 1;
		return `<div class="ln">${html}</div>`;
	});
	// Editable only so it takes a caret and a selection; `beforeinput` below refuses every change.
	return `<pre class="pg-lines" contenteditable="true" spellcheck="false" role="textbox" aria-readonly="true" aria-multiline="true" aria-label="DuckDB SQL, read-only">${lines.join('')}</pre>`;
}

// The editor layer's HTML as one block per line, as `numbered` lays out SQL; a mark or colour still
// open at a line break closes before it and opens again after it.
function byLine(html) {
	const open = [];
	let out = '<div class="ln">';
	for (const part of html.split(/(<[^>]+>|\n)/)) {
		if (part === '\n') {
			const closing = open.map((tag) => `</${tag.match(/^<(\w+)/)[1]}>`).reverse().join('');
			out += `${closing}</div><div class="ln">${open.join('')}`;
		} else if (part.startsWith('</')) {
			open.pop();
			out += part;
		} else if (part.startsWith('<')) {
			open.push(part);
			out += part;
		} else out += part;
	}
	return `${out}</div>`;
}
const emptyOutput = (title, ...lines) =>
	`<div class="pg-empty-out"><b>${title}</b>${lines.map((line) => `<span>${line}</span>`).join('')}</div>`;

const terminal = (html) => `<pre class="terminal">${html}</pre>`;

// Underlines every span in the editor; overlapping spans keep the first. The spans hold for this
// text only; `paintEditor` redraws the layer as the text or the caret changes.
let painted = { text: '', items: [] };
function underline(chars, items) {
	painted = { text: chars.join(''), items };
	paintEditor();
}

// Draws the editor's coloured layer straight away: syntax colours, brackets by depth, the pair
// beside the caret, and the last run's underlines while the text is still the text they were for.
function paintEditor() {
	const text = sqlBox.value;
	const chars = Array.from(text);
	const items = painted.text === text ? painted.items : [];
	const caret = sqlBox.selectionStart === sqlBox.selectionEnd ? Array.from(text.slice(0, sqlBox.selectionStart)).length : -1;
	const focused = document.activeElement === sqlBox;
	const info = bracketInfo(chars, focused ? caret : -1);
	// While the editor has the caret: every use of the name under it, and the caret's line.
	info.word = focused && caret >= 0 ? nameAt(text, sqlBox.selectionStart) : null;
	const { html, items: kept } = underlined(chars, items, (run, at) => highlight(run, at, info));
	// `underlined` ends with a line break of its own, after the text's last line.
	marks.innerHTML = byLine(html.slice(0, -1));
	if (focused) marks.children[text.slice(0, sqlBox.selectionStart).split('\n').length - 1]?.classList.add('cur');
	// A line with an underline shows it in the gutter too.
	for (const mark of marks.querySelectorAll('mark')) mark.closest('.ln').classList.add(mark.classList.contains('warn') ? 'has-warn' : 'has-error');
	marks.items = kept;
	syncEditor();
}

// The coloured layer follows the textarea's scroll, and stops short of its scroll bar, so both wrap
// at exactly the same width (the layer takes its edges from the pane, not a rounded pixel width).
function syncEditor() {
	marks.style.right = `${sqlBox.offsetWidth - sqlBox.clientWidth}px`;
	marks.style.bottom = `${sqlBox.offsetHeight - sqlBox.clientHeight}px`;
	marks.scrollTop = sqlBox.scrollTop;
}

let latest = null;
// The helper macros the translated statement calls, created before it runs.
let latestSetup = [];
let latestRaises = {};
// The Snowflake type of each column the translated statement returns, in order.
let latestTypes = [];

// The helper macro definitions a translation calls, folded away above its SQL.
function helperMacros(setup) {
	if (!setup.length) return '';
	const count = setup.length - 1;
	return (
		`<details class="pg-helpers"><summary>${count} SQLBabel helper macro${count === 1 ? '' : 's'}, created before the SQL runs</summary>` +
		`<pre class="terminal sql">${escape(setup.map((statement) => `${statement};`).join('\n'))}</pre></details>`
	);
}
// The editor's current text and underlines, so a run's error can add its own.
let shown = { chars: [], spans: [] };
let current = 0;

async function run() {
	const ticket = ++current;
	const sql = sqlBox.value;
	const reply = await engine('analyze', { sql, sources: sourcesBox.value, settings: settings() });
	// A newer edit has already been sent; its reply will render instead.
	if (ticket !== current) return;
	const chars = Array.from(sql);
	const report = JSON.parse(reply.result);
	latest = null;
	for (const id of STAGES) delete stageCode[id];
	if (report.sources_error || report.settings_error) {
		underline(chars, []);
		const what = report.sources_error ? 'The sources are not valid' : 'The sqlbabel.toml or session is not valid';
		setStage('parse', 'skipped', terminal(`<span class="bad">${what}:</span> ${escape(report.sources_error ?? report.settings_error)}`));
		for (const id of ['checks', 'translate', 'run']) setStage(id, 'skipped');
		showOutput(emptyOutput('Not translated', escape(what) + '. See Problems below.'));
		selectTab('problems');
		return;
	}
	if (report.empty) {
		underline(chars, []);
		for (const id of STAGES) setStage(id, 'skipped');
		showOutput(emptyOutput('Nothing to translate', 'Type Snowflake SQL on the left, or open an example.'));
		return;
	}
	const spans = [];
	const add = (diagnostics, kind) => {
		for (const diagnostic of diagnostics ?? []) spans.push({ kind, span: diagnostic.span, text: rendered(diagnostic, chars) });
	};

	// A source left out, as `sqlbabel convert` warns about it; the other sources still declare.
	const warnings = (report.warnings ?? []).map((w) => terminal(`<span class="warn">warning:</span> ${escape(w)}`)).join('');
	const parse = report.parse;
	add(parse.diagnostics, 'error');
	stageCode.parse = parse.diagnostics?.[0]?.code;
	stageCode.checks = report.checks.diagnostics?.[0]?.code ?? report.checks.findings?.[0]?.code;
	stageCode.translate = report.translate.diagnostics?.[0]?.code;
	setStage(
		'parse',
		parse.status,
		warnings + (parse.diagnostics ? parse.diagnostics.map((d) => terminal(rendered(d, chars))).join('') : ''),
		parse.statements ? `${parse.statements} statement${parse.statements === 1 ? '' : 's'}` : '',
	);

	const checks = report.checks;
	add(checks.diagnostics, 'error');
	const findings = (checks.findings ?? []).map((finding) => {
		const text = rendered({ code: finding.code, message: finding.message, span: finding.span }, chars).replaceAll('class="bad"', 'class="warn"');
		spans.push({ kind: 'warn', span: finding.span, text });
		return terminal(text);
	});
	setStage(
		'checks',
		checks.status,
		checks.status === 'skipped' ? '' : (checks.diagnostics ?? []).map((d) => terminal(rendered(d, chars))).join('') + findings.join(''),
		checks.status === 'skipped' ? '' : checks.names_checked ? 'rejections, names and scopes' : 'rejections',
	);

	const translate = report.translate;
	// Valid SQL that SQLBabel declines to translate is not an error in the SQL: shown in amber, not red.
	const refused = parse.status === 'pass' && checks.status === 'pass' && translate.status === 'fail';
	const tone = (html) => (refused ? html.replaceAll('class="bad"', 'class="warn"') : html);
	for (const diagnostic of translate.diagnostics ?? [])
		spans.push({ kind: refused ? 'warn' : 'error', span: diagnostic.span, text: tone(rendered(diagnostic, chars)) });
	let problems = '';
	if (translate.status !== 'skipped') {
		// Translated SQL keeps its line layout and scrolls sideways; diagnostics still wrap.
		const sql = (translate.statements ?? []).map((s) => helperMacros(s.setup ?? []) + numbered(s.sql)).join('');
		const reason = escape(translate.diagnostics?.[0]?.message ?? 'no supported conversion');
		if (sql) showOutput(sql + conversionNotes(translate), 'translated · read-only');
		else if (refused) showOutput(emptyOutput('Not translated', `${reason}.`, 'Valid Snowflake SQL that SQLBabel declines to translate. See Problems below.'));
		else showOutput(emptyOutput('Not translated', 'See Problems below.'));
		problems = unknownRelationHints(translate.diagnostics);
		problems += (translate.diagnostics ?? []).map((d) => terminal(tone(rendered(d, chars)))).join('');
		problems += allowButtons(translate.diagnostics);
	} else showOutput(emptyOutput('Not translated', `${STAGE_NAMES[parse.status === 'pass' ? 'checks' : 'parse']} stopped first. See Problems below.`));
	const policy = translate.status === 'skipped' ? '' : choicesSummary();
	if (refused) setStage('translate', 'refused', problems, `${stageCode.translate} · not translated`, 'not translated');
	else setStage('translate', translate.status, problems, translate.status === 'pass' ? policy : '');
	selectTab(translate.status === 'pass' ? 'results' : 'problems');
	underline(chars, spans);
	shown = { chars, spans };

	const statements = translate.statements ?? [];
	if (translate.status === 'pass' && statements.length === 1) {
		latest = statements[0].sql;
		latestSetup = statements[0].setup ?? [];
		latestRaises = statements[0].raises ?? {};
		latestTypes = (statements[0].columns ?? []).map((column) => column.type);
		if (duckdb) execute();
		else showDuckDBLoading();
	} else if (translate.status === 'pass') {
		setStage('run', 'skipped', '<p class="pg-empty">The playground runs one statement at a time.</p>', 'one statement at a time');
	} else setStage('run', 'skipped', '<p class="pg-empty">Nothing ran: the SQL was not translated.</p>', 'skipped');
}

// A button to allow each refused known difference, once each; strict mode refuses them whatever
// [allow] says, so it offers none.
function allowButtons(diagnostics) {
	if (strictBox.checked) return '';
	const names = [...new Set((diagnostics ?? []).map((d) => d.known_difference).filter(Boolean))];
	return names
		.map((name) => `<p class="pg-hint"><button class="pg-link" type="button" data-allow="${escape(name)}">Allow ${escape(name)}</button></p>`)
		.join('');
}

function allowDifference(name) {
	allowed.set(name, true);
	renderChoices();
	showView('config');
	// The list scrolls on its own; bring the newly ticked row into it without moving the page.
	const row = allowList.querySelector(`[data-difference="${name}"]`)?.parentElement;
	if (row) allowList.scrollTop = row.offsetTop - allowList.offsetTop - allowList.clientHeight / 2;
	schedule();
}

// What the translation relies on that a reader should know, as `sqlbabel convert` prints it:
// each known difference the policy allows, and each assumption, which gives a wrong value
// silently where it does not hold.
function conversionNotes(translate) {
	const notes = [];
	for (const statement of translate.statements ?? [])
		for (const d of statement.divergences ?? []) {
			const at = d.constructs.map((construct) => `<code>${escape(construct)}</code>`).join(', ');
			const kind = d.assumption ? 'assumption' : 'known difference';
			notes.push(`Relies on ${kind} <code>${escape(d.id)}</code> at ${at}${d.reason ? `: ${escape(d.reason)}` : ''}`);
		}
	return [...new Set(notes)].map((note) => `<p class="pg-conversion-note"><strong>Note.</strong> ${note}</p>`).join('');
}

// A relation the sources do not declare: SQLBabel needs its columns and Snowflake types, and
// does not guess them. Each one gets a line saying so, with a button that adds a stub to fill in.
const UNKNOWN_RELATION = /^relation `(.+)` has no known columns$/;
const SOURCE_NAME = /^ {2}- name: *(.+?) *$/gm;
const STUB_COLUMN = ['column_name', 'SNOWFLAKE_TYPE'];

// A name as a source file writes it: unquoted when Snowflake folds it to itself, else quoted.
function sourceName(name) {
	return name === name.toUpperCase() ? name.toLowerCase() : `'"${name.replaceAll('"', '""')}"'`;
}

// Each source's name as Snowflake resolves it: quoted names keep their case, others upper case.
function declaredRelations() {
	return [...sourcesBox.value.matchAll(SOURCE_NAME)].map(([, written]) => {
		const unquoted = written.replace(/^'(.*)'$/, '$1');
		return unquoted.startsWith('"') ? unquoted.slice(1, -1).replaceAll('""', '"') : unquoted.toUpperCase();
	});
}

function unknownRelationHints(diagnostics) {
	const relations = new Set();
	for (const d of diagnostics ?? []) {
		const match = d.code === 'SBL0004' && UNKNOWN_RELATION.exec(d.label ?? '');
		if (match) relations.add(match[1]);
	}
	const declared = declaredRelations();
	return [...relations]
		.map((name) => {
			const code = `<code>${escape(name)}</code>`;
			return declared.includes(name)
				? `<p class="pg-hint"><span>SQLBabel needs each table's columns and Snowflake types. Fill in ${code}'s in the Sources box.</span></p>`
				: `<p class="pg-hint"><span>SQLBabel needs each table's columns and Snowflake types. Add ${code} to the Sources box.</span>` +
						`<button class="pg-link" type="button" data-add-relation="${escape(name)}">Add ${escape(name)} to sources</button></p>`;
		})
		.join('');
}

// Adds `name` with one placeholder column to the end of the sources, keeping the rest of the text
// as typed, and selects the placeholder so typing replaces it.
function addRelation(name) {
	if (declaredRelations().includes(name)) return;
	const before = sourcesBox.value.trimEnd();
	const head = `${before ? `${before}\n` : 'sources:\n'}  - name: ${sourceName(name)}\n    columns:\n      - name: `;
	sourcesBox.value = `${head}${STUB_COLUMN[0]}\n        type: ${STUB_COLUMN[1]}\n`;
	showView('sources');
	sourcesBox.focus();
	sourcesBox.setSelectionRange(head.length, head.length + STUB_COLUMN[0].length);
	schedule();
}

// DuckDB-WASM, downloaded in the background once the page is idle (or on the first run).
let duckdb = null;
let duckdbLoad = null;
let duckdbReceived = 0;
let duckdbError = null;
let running = 0;

function startDuckDB() {
	duckdbLoad ??= loadDuckDB().then(
		(loaded) => {
			duckdb = loaded;
			performance.mark('duckdb-ready');
			if (latest) execute();
			return loaded;
		},
		(error) => {
			duckdbError = error;
			duckdbLoad = null;
			if (latest) showDuckDBLoading();
			throw error;
		},
	);
	return duckdbLoad;
}

async function loadDuckDB() {
	duckdbError = null;
	// Each file as a same-origin blob URL, so DuckDB's module, worker and wasm all come from the cache.
	const blob = async (url, type, onProgress) => {
		const contents = await (await cached(url, onProgress)).blob();
		return URL.createObjectURL(contents.slice(0, contents.size, type));
	};
	const [moduleUrl, workerUrl, wasmUrl] = await Promise.all([
		blob(DUCKDB_FILES[0], 'text/javascript'),
		blob(DUCKDB_FILES[1], 'text/javascript'),
		blob(DUCKDB_FILES[2], 'application/wasm', (received) => {
			duckdbReceived = received;
			progress('run', '');
		}),
	]);
	duckdbReceived = DUCKDB_WASM_BYTES;
	progress('run', '');
	const module = await import(moduleUrl);
	const db = new module.AsyncDuckDB(new module.VoidLogger(), new Worker(workerUrl));
	await db.instantiate(wasmUrl);
	const conn = await db.connect();
	// The extensions this build lacks, from the site, before any SQL: DuckDB autoloads ICU while
	// binding the first statement that needs it, which corrupts that statement's function lookups.
	await conn.query(`SET custom_extension_repository = '${here(`${DUCKDB_DIR}extensions`)}'`);
	for (const extension of DUCKDB_EXTENSIONS) {
		await conn.query(`LOAD ${extension}`).catch((error) => {
			throw new Error(`the ${extension} extension did not load: ${error.message ?? error}`);
		});
	}
	const version = await conn.query('SELECT version() AS v');
	await conn.close();
	return { db, version: String(version.toArray()[0].v) };
}

// The run stage while DuckDB downloads: a progress bar, or the error with a retry.
function showDuckDBLoading() {
	if (duckdbError) {
		setStage(
			'run',
			'fail',
			terminal(`<span class="bad">DuckDB did not load:</span> ${escape(String(duckdbError.message ?? duckdbError))}`) +
				'<button class="button" type="button" id="pg-run">Try again</button>',
			'',
		);
		return;
	}
	setStage('run', 'loading', '<div class="pg-progress"><span></span></div>', '', 'loading');
	renderDuckDBProgress();
}

function renderDuckDBProgress() {
	const bar = $('.pg-body[data-stage="run"] .pg-progress span');
	if (!bar) return;
	const done = percent(duckdbReceived, DUCKDB_WASM_BYTES);
	bar.style.width = `${done}%`;
	$('#stage-run .pg-sub').textContent =
		duckdbReceived >= DUCKDB_WASM_BYTES ? 'Starting DuckDB…' : `Loading DuckDB… ${done}%`;
}

async function execute() {
	const sql = latest;
	if (!sql) return;
	const ticket = ++running;
	setStage('run', 'running', '');
	// Whether the error came from the translated statement itself, after the fixture loaded.
	let ranStatement = false;
	try {
		if (!duckdb) await startDuckDB();
		const conn = await duckdb.db.connect();
		try {
			const tables = JSON.parse((await engine('fixture', { sources: sourcesBox.value })).result);
			if (tables.error) throw new Error(`sources: ${tables.error}`);
			for (const statement of latestSetup) await conn.query(statement);
			for (const table of tables.tables) await conn.query(table.replace(/^CREATE TABLE/, 'CREATE OR REPLACE TABLE'));
			if (rowsBox.value.trim()) await conn.query(rowsBox.value);
			const started = performance.now();
			ranStatement = true;
			// Every value as DuckDB's own text, so decimals and timestamps show exactly.
			const result = await conn.query(`SELECT COLUMNS(*)::VARCHAR FROM (${sql}) AS result`);
			const elapsed = performance.now() - started;
			// The wrapper renames a repeated output name (ORDER_ID_1); the statement's own names come
			// from DESCRIBE, which keeps them as DuckDB and Snowflake return them.
			const fields = result.schema.fields.map((field) => field.name);
			const described = await conn.query(`DESCRIBE ${sql}`).catch(() => null);
			const own = described ? Array.from(described.getChild('column_name').toArray(), String) : [];
			if (ticket !== running) return;
			const columns = fields.map((_, index) => Array.from(result.getChildAt(index).toArray()));
			const types = latestTypes.length === fields.length ? latestTypes : null;
			const { html: table, rows } = resultTable(own.length === fields.length ? own : fields, columns, types);
			setStage('run', 'pass', table, `${rows} row${rows === 1 ? '' : 's'} · ${elapsed.toFixed(0)} ms`);
			$('#pg-meta').textContent = `DuckDB ${duckdb.version} in your browser`;
		} finally {
			await conn.close();
		}
	} catch (error) {
		const message = String(error.message ?? error);
		// An error a building block raised as Snowflake would: shown as Snowflake's, where it comes from.
		const failure = JSON.parse((await engine('failure', { message })).result);
		if (ticket !== running) return;
		const version = duckdb ? `DuckDB ${duckdb.version}` : '';
		if (!failure.errno && ranStatement && previewLimit(message)) {
			setStage(
				'run',
				'refused',
				'<p class="pg-conversion-note"><strong>A limit of the in-browser DuckDB, not of the translation.</strong> ' +
					'This page runs a preview build of DuckDB-WASM, which could not run this translated SQL. SQLBabel translates for ' +
					'native DuckDB 2.0: <code>sqlbabel convert</code> binds every translated statement in native DuckDB before ' +
					'returning it, so run it there to see the result.</p>' +
					terminal(`<span class="dim">DuckDB-WASM:</span> ${escape(message)}`),
				version,
				'not run here',
			);
			return;
		}
		if (!failure.errno) {
			setStage('run', 'fail', terminal(`<span class="bad">DuckDB:</span> ${escape(message)}`), version);
			return;
		}
		const { chars, spans } = shown;
		const raised = (latestRaises[failure.raise_id] ?? []).map((location) => {
			const diagnostic = { code: String(failure.errno), message: failure.message, span: { start: location.start, end: location.end }, label: 'raised here' };
			return { kind: 'error', span: diagnostic.span, text: rendered(diagnostic, chars) };
		});
		if (raised.length) underline(chars, [...spans, ...raised]);
		const head = `<span class="bad">error ${escape(String(failure.errno))} (${escape(failure.sqlstate)})</span>: ${escape(failure.message)}`;
		setStage(
			'run',
			'fail',
			terminal(raised[0]?.text ?? head) +
				'<p class="pg-conversion-note">Snowflake raises this error for these rows, and so does the translated SQL in DuckDB.</p>',
			version,
			'error',
		);
	}
}

let timer = 0;
const schedule = () => {
	clearTimeout(timer);
	timer = setTimeout(run, 120);
};

document.addEventListener('click', (event) => {
	if (event.target.id === 'pg-run') execute();
	if (event.target.dataset.addRelation) addRelation(event.target.dataset.addRelation);
	if (event.target.dataset.allow) allowDifference(event.target.dataset.allow);
});
sqlBox.addEventListener('input', () => {
	// Edited SQL is no longer the example, so neither the chip nor the link names it any more.
	if (activeExample) {
		setActiveExample(null);
		const url = new URL(location.href);
		url.searchParams.delete('example');
		history.replaceState(null, '', url);
	}
	schedule();
});
sourcesBox.addEventListener('input', schedule);
for (const box of [sessionBox, zoneBox, strictBox])
	box.addEventListener('input', () => {
		renderChoices();
		schedule();
	});
allowList.addEventListener('change', (event) => {
	const name = event.target.dataset.difference;
	if (!name) return;
	allowed.set(name, event.target.checked);
	renderChoices();
	schedule();
});
rowsBox.addEventListener('input', () => latest && duckdb && schedule());
sqlBox.addEventListener('scroll', syncEditor);
new ResizeObserver(syncEditor).observe(sqlBox);

// The cursor's line and column, in the status bar.
function showPosition() {
	const before = sqlBox.value.slice(0, sqlBox.selectionStart).split('\n');
	$('#pg-pos').textContent = `Ln ${before.length}, Col ${Array.from(before.at(-1)).length + 1}`;
}
for (const type of ['keyup', 'click', 'input', 'select']) sqlBox.addEventListener(type, showPosition);
// Typing and moving the caret repaint the layer at once; the engine's run follows on its own.
let caretFrame = 0;
const repaintSoon = () => {
	cancelAnimationFrame(caretFrame);
	caretFrame = requestAnimationFrame(paintEditor);
};
for (const type of ['input', 'keyup', 'click', 'focus', 'blur']) sqlBox.addEventListener(type, repaintSoon);
document.addEventListener('selectionchange', () => document.activeElement === sqlBox && repaintSoon());

// The DuckDB SQL is read-only: it takes a caret and a selection, as a read-only file in an editor
// does, and refuses typing, pasting, cutting and dropping.
out.addEventListener('beforeinput', (event) => event.preventDefault());
out.addEventListener('drop', (event) => event.preventDefault());

// Pointing at a bracket marks its partner.
const clear = (name) => {
	for (const on of out.querySelectorAll(`.${name}`)) on.classList.remove(name);
};
const markPair = (pre, pair, name) => {
	for (const bracket of pre.querySelectorAll(`[data-pair="${pair}"]`)) bracket.classList.add(name);
};
out.addEventListener('mouseover', (event) => {
	clear('bh');
	const pair = event.target.closest?.('[data-pair]')?.dataset.pair;
	const pre = event.target.closest?.('.pg-lines');
	if (pair && pre) markPair(pre, pair, 'bh');
});
out.addEventListener('mouseleave', () => clear('bh'));

// The caret in the DuckDB SQL: its line and column in the status bar, and the bracket pair beside
// it marked. Offsets count characters of the text, which holds no line breaks between the lines.
const textBefore = (node, offset, within) => {
	const range = document.createRange();
	range.setStart(within, 0);
	range.setEnd(node, offset);
	return Array.from(range.toString()).length;
};
document.addEventListener('selectionchange', () => {
	const selection = getSelection();
	const pre = selection.focusNode?.parentElement?.closest('.pg-lines') ?? (selection.focusNode?.closest?.('.pg-lines') || null);
	for (const name of ['bm', 'occ', 'cur']) clear(name);
	if (!pre || !out.contains(pre)) return;
	const { focusNode, focusOffset } = selection;
	const line = (focusNode.nodeType === 1 ? focusNode : focusNode.parentElement).closest('.ln');
	line?.classList.add('cur');
	if (selection.isCollapsed) {
		// The name the caret is in or touches, as the editor finds it, and every use of it.
		const element = focusNode.nodeType === 1 ? focusNode : focusNode.parentElement;
		const sibling = focusNode.nodeType !== 3 ? null : focusOffset === focusNode.length ? focusNode.nextSibling : focusOffset === 0 ? focusNode.previousSibling : null;
		const name = element.closest('[data-w]') ?? (sibling?.nodeType === 1 && sibling.matches('[data-w]') ? sibling : null);
		if (name) for (const use of pre.querySelectorAll('[data-w]')) if (use.dataset.w === name.dataset.w) use.classList.add('occ');
	}
	if (line) {
		const number = [...pre.children].indexOf(line) + 1;
		$('#pg-pos').textContent = `Ln ${number}, Col ${textBefore(focusNode, focusOffset, line) + 1}`;
	}
	if (!selection.isCollapsed) return;
	const caret = textBefore(focusNode, focusOffset, pre);
	// The bracket just before the caret wins, as in the editor.
	const brackets = [...pre.querySelectorAll('[data-pair]')].map((span) => [textBefore(span, 0, pre), span]);
	const hit = brackets.find(([at]) => at === caret - 1) ?? brackets.find(([at]) => at === caret);
	if (hit) markPair(pre, hit[1].dataset.pair, 'bm');
});

$('.pg-tabs').addEventListener('click', (event) => {
	const tab = event.target.closest('[role=tab]');
	if (tab) selectTab(tab.id.slice('tab-'.length));
});

// The left pane shows the SQL, or one of the project's files: the sources, the fixture rows, or the
// sqlbabel.toml with the settings that make it.
const VIEWS = { sources: ['sources.yml', 'YAML'], rows: ['fixtures.sql', 'DuckDB SQL'], config: ['sqlbabel.toml', 'TOML · from the settings below'] };
function showView(view) {
	for (const pane of document.querySelectorAll('.pg-view')) pane.hidden = pane.dataset.view !== view;
	for (const file of document.querySelectorAll('.pg-files [data-view]')) file.setAttribute('aria-pressed', String(file.dataset.view === view));
	const [name, kind] = VIEWS[view] ?? [activeExample ? fileName(examples.find((example) => example.key === activeExample)) : 'query.sql', 'Snowflake'];
	$('#pg-file-name').textContent = name;
	$('#pg-file-kind').textContent = kind;
	if (view === 'sql') {
		setActiveExample(activeExample);
		syncEditor();
	} else for (const chip of examplesBox.querySelectorAll('.pg-file')) chip.setAttribute('aria-pressed', 'false');
}
document.querySelector('.pg-files').addEventListener('click', (event) => {
	const view = event.target.closest('[data-view]')?.dataset.view;
	if (view) showView(view);
});

// The example chips: one click loads an example and runs it, and the link names it
// (`?example=<slug>`) so it can be shared.
const examples = EXAMPLE_GROUPS.flatMap((group) => group.examples);
const examplesBox = $('#pg-examples');
// Each example is a file in the sidebar, its dot coloured by where its run stops.
const fileName = (example) => `${example.slug.replaceAll('-', '_')}.sql`;
examplesBox.innerHTML = examples
	.map(
		(example) =>
			`<button class="pg-file" type="button" aria-pressed="false" data-example="${example.key}" data-stops="${example.stops ?? 'none'}" title="${escape(example.name)}: ${escape(stopLabel(example.stops))}">` +
			`<i aria-hidden="true"></i>${escape(fileName(example))}</button>`,
	)
	.join('');

let activeExample = null;
function setActiveExample(key) {
	activeExample = key;
	for (const chip of examplesBox.querySelectorAll('.pg-file')) chip.setAttribute('aria-pressed', String(chip.dataset.example === key));
	$('#pg-file-name').textContent = key ? fileName(examples.find((example) => example.key === key)) : 'query.sql';
}

function loadExample(key) {
	sqlBox.value = EXAMPLES[key];
	setActiveExample(key);
	showView('sql');
	sqlBox.scrollTop = 0;
}

examplesBox.addEventListener('click', (event) => {
	const key = event.target.closest('.pg-file')?.dataset.example;
	if (!key) return;
	loadExample(key);
	const url = new URL(location.href);
	url.searchParams.delete('sql');
	url.searchParams.set('example', examples.find((example) => example.key === key).slug);
	history.replaceState(null, '', url);
	run();
});

// The underline layer sits under the textarea, so hovering is tracked on the textarea itself.
sqlBox.addEventListener('mousemove', (event) => {
	const hit = [...marks.querySelectorAll('mark')].find((mark) =>
		[...mark.getClientRects()].some((r) => event.clientX >= r.left && event.clientX <= r.right && event.clientY >= r.top && event.clientY <= r.bottom),
	);
	if (!hit) {
		tip.hidden = true;
		return;
	}
	tip.innerHTML = marks.items[Number(hit.dataset.i)].text;
	tip.hidden = false;
	const x = Math.min(event.clientX + 14, innerWidth - tip.offsetWidth - 8);
	tip.style.left = `${Math.max(8, x)}px`;
	tip.style.top = `${event.clientY + 18}px`;
});
sqlBox.addEventListener('mouseleave', () => (tip.hidden = true));

// A problem opens in the editor with its span selected: from its line and column to the end of
// its underline. Selecting the problem's text to copy it does not.
function showProblem(terminal) {
	const chars = Array.from(sqlBox.value);
	let start = Number(terminal.dataset.column) - 1;
	for (const line of sqlBox.value.split('\n').slice(0, terminal.dataset.line - 1)) start += Array.from(line).length + 1;
	start = Math.min(start, chars.length);
	const end = Math.min(Math.max(start, marks.items?.find((item) => item.span.start === start)?.span.end ?? start), chars.length);
	const offset = (n) => chars.slice(0, n).join('').length;
	sqlBox.focus();
	sqlBox.setSelectionRange(offset(start), offset(end));
}
$('#pg-problems').addEventListener('click', (event) => {
	const terminal = event.target.closest('.terminal.jump');
	if (terminal && !getSelection().toString()) showProblem(terminal);
});
$('#pg-problems').addEventListener('keydown', (event) => {
	if (event.key === 'Enter' && event.target.matches('.terminal.jump')) showProblem(event.target);
});

// Editor keys: brackets and quotes close themselves, Tab and Shift+Tab indent, and Ctrl+/ (⌘/ on
// a Mac) comments lines out. Escape then Tab leaves the editor. Each edit goes through
// `insertText`, so undo takes it back.
const PAIRS = { '(': ')', '[': ']', '{': '}', "'": "'", '"': '"' };
const insert = (text) => document.execCommand('insertText', false, text);
// Rewrites the lines the selection touches, keeping the selection on the same text.
function editLines(change) {
	const { selectionStart: start, selectionEnd: end, value } = sqlBox;
	const from = value.lastIndexOf('\n', start - 1) + 1;
	const last = end > start && value[end - 1] === '\n' ? end - 1 : end;
	const to = value.indexOf('\n', last) < 0 ? value.length : value.indexOf('\n', last);
	const lines = value.slice(from, to).split('\n');
	const changed = change(lines);
	if (changed.join('\n') === lines.join('\n')) return;
	sqlBox.setSelectionRange(from, to);
	insert(changed.join('\n'));
	const first = Math.max(from, start + changed[0].length - lines[0].length);
	sqlBox.setSelectionRange(first, start === end ? first : end + changed.join('\n').length - (to - from));
}
const outdent = (line) => line.replace(/^( {1,4}|\t)/, '');
function toggleComment(lines) {
	const filled = lines.filter((line) => line.trim());
	if (filled.length && filled.every((line) => /^\s*--/.test(line))) return lines.map((line) => line.replace(/^(\s*)-- ?/, '$1'));
	const indent = Math.min(...filled.map((line) => line.match(/^\s*/)[0].length));
	return lines.map((line) => (line.trim() ? `${line.slice(0, indent)}-- ${line.slice(indent)}` : line));
}
let escaped = false;
sqlBox.addEventListener('keydown', (event) => {
	const leaving = escaped;
	escaped = event.key === 'Escape';
	if (event.isComposing || event.altKey) return;
	const { selectionStart: start, selectionEnd: end, value } = sqlBox;
	const [before, after] = [value[start - 1] ?? '', value[end] ?? ''];
	if ((event.metaKey || event.ctrlKey) && event.key === '/') {
		event.preventDefault();
		editLines(toggleComment);
	} else if (event.metaKey || event.ctrlKey) {
		return;
	} else if (event.key === 'Tab' && !leaving) {
		event.preventDefault();
		if (event.shiftKey || value.slice(start, end).includes('\n')) editLines((lines) => lines.map(event.shiftKey ? outdent : (line) => `    ${line}`));
		else insert(' '.repeat(4 - ((start - value.lastIndexOf('\n', start - 1) - 1) % 4)));
	} else if (start === end && after === event.key && ")]}'\"".includes(event.key)) {
		// Typing the closing bracket or quote already after the caret steps over it.
		event.preventDefault();
		sqlBox.setSelectionRange(start + 1, start + 1);
	} else if (event.key in PAIRS && start !== end) {
		event.preventDefault();
		insert(event.key + value.slice(start, end) + PAIRS[event.key]);
		sqlBox.setSelectionRange(start + 1, end + 1);
	} else if (event.key in PAIRS && /^[\s)\]},;]?$/.test(after) && !(PAIRS[event.key] === event.key && /[\w'"]/.test(before))) {
		// Only before a space, a closing bracket or the end; a quote only where one could start.
		event.preventDefault();
		insert(event.key + PAIRS[event.key]);
		sqlBox.setSelectionRange(start + 1, start + 1);
	} else if (event.key === 'Backspace' && start === end && PAIRS[before] && PAIRS[before] === after) {
		event.preventDefault();
		sqlBox.setSelectionRange(start - 1, start + 1);
		document.execCommand('delete');
	}
});

const params = new URLSearchParams(location.search);
if (params.get('sql') !== null) sqlBox.value = params.get('sql');
else {
	// A slug, or an example's key as earlier links used; anything else opens the default quietly.
	const requested = params.get('example');
	const key = examples.find((example) => example.slug === requested)?.key ?? (Object.hasOwn(EXAMPLES, requested ?? '') ? requested : 'valid');
	loadExample(key);
}
sourcesBox.value = SOURCES;
rowsBox.value = ROWS;
for (const id of STAGES) setStage(id, 'waiting', '', '');
setStage('parse', 'loading', '', 'loading the engine…', 'loading');
showOutput(emptyOutput('Loading the engine…', 'SQLBabel runs in your browser, compiled to WebAssembly.'));
showPosition();
await engineReady;
differences = JSON.parse((await engine('differences', {})).result);
renderChoices();
await run();
// DuckDB starts once the page has settled; `run` above already shows its progress.
(self.requestIdleCallback ?? ((callback) => setTimeout(callback, 200)))(() => startDuckDB().catch(() => {}), { timeout: 2000 });
