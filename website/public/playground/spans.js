// Diagnostic spans and result tables in the playground. The engine counts Unicode characters (code points), and
// JavaScript strings count UTF-16 units, so every span is applied to `Array.from(sql)`.

export const escape = (text) => text.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

// Spans count Unicode characters; JavaScript strings count UTF-16 units, so index by code point.
export function position(chars, offset) {
	let line = 1;
	let column = 1;
	for (let i = 0; i < offset && i < chars.length; i++) {
		if (chars[i] === '\n') {
			line += 1;
			column = 1;
		} else column += 1;
	}
	return { line, column };
}

// One diagnostic as the command line renders it, rustc style.
export function rendered(diagnostic, chars) {
	const head = `<span class="bad">error[${escape(diagnostic.code)}]</span>: ${escape(diagnostic.message)}`;
	const span = diagnostic.span;
	if (!span) return head + (diagnostic.label ? `\n  = ${escape(diagnostic.label)}` : '');
	const { line, column } = span.line ? span : position(chars, span.start);
	const lines = chars.join('').split('\n');
	const text = lines[line - 1] ?? '';
	const endOnLine = span.end_line && span.end_line !== line ? text.length + 1 : column + Math.max(1, span.end - span.start);
	const width = Math.max(1, endOnLine - column);
	const gutter = ' '.repeat(String(line).length);
	let out = `${head}\n${gutter}--> query.sql:${line}:${column}\n${gutter} |\n${line} | ${escape(text)}\n${gutter} | ${' '.repeat(column - 1)}<span class="bad">${'^'.repeat(width)}</span>`;
	if (diagnostic.label) out += ` ${escape(diagnostic.label)}`;
	for (const note of diagnostic.notes ?? []) out += `\n${gutter} = <span class="dim">note:</span> ${escape(note)}`;
	if (diagnostic.help) out += `\n${gutter} = <span class="dim">help:</span> ${escape(diagnostic.help)}`;
	return out;
}

// The editor's underline layer as HTML: every span marked; overlapping spans keep the first.
// `chars` is the SQL split into Unicode characters, the unit the engine's spans count; `paint`
// turns each run of plain text into HTML, such as `highlight` for syntax colours; it also gets the
// run's position in `chars`.
export function underlined(chars, items, paint = escape) {
	const sorted = items.filter((item) => item.span).sort((a, b) => a.span.start - b.span.start);
	let html = '';
	let at = 0;
	sorted.forEach((item, index) => {
		const start = Math.min(item.span.start, chars.length);
		let end = Math.min(Math.max(item.span.end, start + 1), chars.length);
		if (start < at) return;
		if (end === start) {
			// A span at the very end, such as a missing token: underline the last character.
			if (start === 0) return;
			html += paint(chars.slice(at, start - 1).join(''), at);
			html += `<mark data-i="${index}" class="${item.kind}">${paint(chars[start - 1], start - 1)}</mark>`;
			at = start;
			return;
		}
		html += paint(chars.slice(at, start).join(''), at);
		html += `<mark data-i="${index}" class="${item.kind}">${paint(chars.slice(start, end).join(''), start)}</mark>`;
		at = end;
	});
	html += paint(chars.slice(at).join(''), at) + '\n';
	return { html, items: sorted };
}

// Every bracket in `chars` outside strings, quoted names and comments: its nesting depth, its
// partner, the ones with no partner, and the pair beside `caret` (a position in `chars`, or -1).
export function bracketInfo(chars, caret = -1) {
	const depth = new Map();
	const pair = new Map();
	const bad = new Set();
	const open = [];
	const PARTNER = { ')': '(', ']': '[', '}': '{' };
	for (let i = 0; i < chars.length; i++) {
		const c = chars[i];
		if (c === "'" || c === '"') {
			for (i++; i < chars.length; i++) {
				if (chars[i] !== c) continue;
				if (chars[i + 1] !== c) break;
				i++;
			}
		} else if (c === '-' && chars[i + 1] === '-') {
			while (i < chars.length && chars[i] !== '\n') i++;
		} else if (c === '/' && chars[i + 1] === '*') {
			for (i += 2; i < chars.length && !(chars[i] === '*' && chars[i + 1] === '/'); i++);
			i++;
		} else if ('([{'.includes(c)) {
			depth.set(i, open.length);
			open.push(i);
		} else if (PARTNER[c]) {
			if (open.length && chars[open.at(-1)] === PARTNER[c]) {
				const start = open.pop();
				depth.set(i, open.length);
				pair.set(i, start).set(start, i);
			} else bad.add(i);
		}
	}
	for (const i of open) bad.add(i);
	// The bracket just before the caret wins, as in most editors.
	const at = [caret - 1, caret].find((i) => i >= 0 && pair.has(i));
	const match = new Set(at === undefined ? [] : [at, pair.get(at)]);
	return { depth, pair, bad, match };
}

// SQL as HTML with syntax colours: keywords, strings, quoted names, numbers, comments, function
// names, and brackets coloured by depth. `offset` is where `text` starts in the SQL that `info`
// (from `bracketInfo`) describes; on its own, `text` is the whole SQL.
const KEYWORDS = new Set(
	('select from where group by order having limit offset as and or not in is null case when then else end join left right ' +
		'inner outer full cross on using union all distinct with asc desc nulls first last cast try_cast over partition qualify ' +
		'within between like ilike exists true false interval create or replace macro table values insert into lateral rows range ' +
		'unbounded preceding following current row filter except intersect pivot unpivot any some at time zone date timestamp ' +
		'decimal varchar integer bigint double boolean struct list').split(' '),
);
const TOKEN = /(--[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|('(?:[^']|'')*'?)|("(?:[^"]|"")*"?)|([A-Za-z_][A-Za-z0-9_$]*)|(\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|([()[\]{}])/g;
// A name as Snowflake resolves it: unquoted names fold to upper case, quoted ones keep their case.
function nameKey(word, quoted) {
	if (word) return word.toUpperCase();
	if (quoted && quoted.length > 1 && quoted.endsWith('"')) return quoted.slice(1, -1).replaceAll('""', '"');
	return null;
}

// The key of the name the caret (a UTF-16 index into `text`) touches, or null inside a string or
// a comment or away from any name.
export function nameAt(text, caret) {
	let found = null;
	for (const match of text.matchAll(TOKEN)) {
		const start = match.index;
		const end = start + match[0].length;
		if (start > caret) break;
		if (caret > end) continue;
		const [, comment, string, quoted, word] = match;
		if ((comment || string) && caret > start && caret < end) return null;
		found ??= nameKey(word, quoted);
	}
	return found;
}

export function highlight(text, offset = 0, info = bracketInfo(Array.from(text))) {
	let html = '';
	let at = 0;
	let position = offset;
	for (const match of text.matchAll(TOKEN)) {
		const [token, comment, string, quoted, word, number, bracket] = match;
		html += escape(text.slice(at, match.index));
		position += Array.from(text.slice(at, match.index)).length;
		at = match.index + token.length;
		if (bracket) {
			const partner = info.pair.get(position);
			const kind = info.bad.has(position) ? 'brx' : `br${(info.depth.get(position) ?? 0) % 3}`;
			const pairId = partner === undefined ? '' : ` data-pair="${Math.min(position, partner)}"`;
			html += `<span class="${kind}${info.match.has(position) ? ' bm' : ''}"${pairId}>${escape(token)}</span>`;
		} else {
			const call = word && /^\s*\(/.test(text.slice(at));
			const kind = comment ? 'cm' : string ? 'str' : quoted ? 'id' : number ? 'num' : word && KEYWORDS.has(word.toLowerCase()) ? 'kw' : call ? 'fn' : '';
			// Each name carries its key, so every use of the name under the caret can be marked.
			const key = nameKey(word, quoted);
			const classes = [kind, key !== null && key === info.word ? 'occ' : ''].filter(Boolean).join(' ');
			const attributes = (classes ? ` class="${classes}"` : '') + (key === null ? '' : ` data-w="${escape(key)}"`);
			html += attributes ? `<span${attributes}>${escape(token)}</span>` : escape(token);
		}
		position += Array.from(token).length;
	}
	return html + escape(text.slice(at));
}

// The Run stage's table: `names` as the header and `columns` (one array of text or null per name)
// read by position, so two columns of the same name keep their own values.
// `types`, when given, names each column's Snowflake type under its name.
export function resultTable(names, columns, types) {
	const rows = columns[0]?.length ?? 0;
	const cell = (value) => (value === null ? '<span class="dim">NULL</span>' : escape(String(value)));
	const body = Array.from({ length: rows }, (_, row) => `<tr>${columns.map((column) => `<td>${cell(column[row])}</td>`).join('')}</tr>`);
	const type = (index) => (types?.[index] ? `<span class="ty" title="Snowflake type">${escape(types[index])}</span>` : '');
	const head = names.map((name, index) => `<th>${escape(name)}${type(index)}</th>`).join('');
	return { html: `<div class="pg-rows"><table><thead><tr>${head}</tr></thead><tbody>${body.join('')}</tbody></table></div>`, rows };
}

// Whether a DuckDB-WASM error on a translated statement comes from the in-browser engine rather
// than from the rows: a statement it could not bind or plan, or a crash of the WebAssembly engine.
// The playground runs a preview build of DuckDB-WASM; errors about values (conversion, out of
// range) would be raised by native DuckDB too, so they are not counted.
const PREVIEW_LIMITS = /^(Binder|Catalog|Parser|Not implemented|INTERNAL) Error|memory access out of bounds|unreachable|RuntimeError/;
export const previewLimit = (message) => PREVIEW_LIMITS.test(message);
