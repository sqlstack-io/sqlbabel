// The hero window: the SQLBabel playground, built in HTML so it stays sharp, playing one loop.
// A Snowflake query passes all four stages and runs in DuckDB; then the pointer picks a query
// SQLBabel won't translate, and the translate stage says why. The SQL, diagnostics and results
// are the playground's real output for its own examples, trimmed where marked "…".
(function () {
	var root = document.querySelector('[data-pglive]');
	if (!root) return;
	// Described as one image only once there is something to show; without JS the hero is text alone.
	root.setAttribute('role', 'img');
	root.setAttribute('aria-label', root.dataset.label);

	var BASE_W = 760;
	var BASE_H = 484;
	var W = BASE_W;
	var H = BASE_H;

	function esc(s) {
		return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
	}
	// A light highlighter for the window's SQL: keywords, strings and numbers.
	var KW = /\b(SELECT|FROM|WHERE|GROUP|BY|ORDER|AS|CAST|CASE|WHEN|THEN|ELSE|END|DESC|NULLS|FIRST|IFF|SUM|COUNT|HASH|DECIMAL|VARCHAR|sum|count)\b/g;
	function sql(s) {
		return esc(s)
			.replace(/'[^']*'/g, function (m) {
				return '<i class="s">' + m + '</i>';
			})
			.replace(KW, '<b>$1</b>')
			.replace(/\b(\d+)\b/g, '<em>$1</em>');
	}

	var SCENES = {
		runs: {
			chip: 0,
			sql: "SELECT customer_id,\n       SUM(total) AS revenue,\n       IFF(COUNT(*) > 1, 'repeat', 'new') AS segment\nFROM orders\nWHERE status = 'shipped'\nGROUP BY customer_id\nORDER BY revenue DESC",
			translate: ['pass', 'PASS'],
			out:
				'<pre class="pgl-sql">' +
				sql(
					'SELECT\n    "ORDERS"."CUSTOMER_ID" AS "CUSTOMER_ID",\n    CAST(sum("ORDERS"."TOTAL") AS DECIMAL(24, 2)) AS "REVENUE",\n    (\n        CASE\n            WHEN (CAST(count(*) AS DECIMAL(18, 0)) > CAST(1 AS DECIMAL(1, 0)))\n            …\n    ) AS "SEGMENT"\nFROM "ORDERS"\n…'
				) +
				'</pre>',
			run: ['pass', 'PASS', '2 rows · DuckDB v2.0.0'],
			rows: '<div class="pgl-rows"><span>CUSTOMER_ID</span><span>REVENUE</span><span>SEGMENT</span><span>12</span><span>310.00</span><span>new</span><span>10</span><span>200.50</span><span>repeat</span></div>',
		},
		refused: {
			chip: 1,
			sql: 'SELECT order_id,\n       HASH(customer_id) AS bucket\nFROM orders',
			mark: 'HASH(customer_id)',
			translate: ['no', 'NOT TRANSLATED'],
			out:
				'<pre class="pgl-diag"><b class="bad">error[SBL0008]</b>: HASH gives a different value in DuckDB\n --&gt; query.sql:2:8\n  |\n2 |        HASH(customer_id) AS bucket\n  |        <b class="bad">^^^^^^^^^^^^^^^^^</b> DuckDB computes its own hash, never Snowflake\'s\n  <i>= note:</i> fine when: Joins, grouping, removing duplicates …\n  <i>= note:</i> wrong when: Storing, comparing or sorting by the …\n  <i>= help:</i> allow it with hash = true under [allow] in sqlbabel.toml</pre>' +
				'<span class="pgl-allow">Allow hash</span>',
			run: ['skip', 'SKIPPED', 'nothing was translated'],
			rows: '',
		},
	};

	function stage(n, name, note, key) {
		return '<div class="pgl-stage" data-stage="' + key + '"><div class="pgl-shead"><i>' + n + '</i><b>' + name + '</b><small data-note>' + note + '</small><span class="pgl-badge" data-badge></span></div><div class="pgl-body" data-body></div></div>';
	}

	root.innerHTML =
		'<div class="pgl-scale"><div class="pgl-win" aria-hidden="true">' +
		'<div class="pgl-chrome"><i></i><i></i><i></i><span>sqlbabel.io/playground</span></div>' +
		'<div class="pgl-page">' +
		'<div class="pgl-chips"><span class="pgl-chip" data-chip="runs"><b>Converts and runs</b><small class="ok">all four pass</small></span>' +
		'<span class="pgl-chip" data-chip="refused"><b>Translation refused</b><small class="warn">stops at Translate</small></span>' +
		'<span class="pgl-chip pgl-wide"><b>Syntax error</b><small class="bad">stops at Parse</small></span></div>' +
		'<div class="pgl-cols"><div class="pgl-left"><p class="pgl-label">Snowflake SQL</p><pre class="pgl-editor" data-editor></pre><p class="pgl-hint">Hover an underline for its diagnostic.</p></div>' +
		'<div class="pgl-stages">' +
		stage(1, 'Parse as Snowflake', '1 statement', 'parse') +
		stage(2, 'Snowflake checks', 'rejections, names and scopes', 'check') +
		stage(3, 'Translate to DuckDB', 'the defaults', 'translate') +
		stage(4, 'Run in DuckDB-WASM', '', 'run') +
		'</div></div></div>' +
		'<svg class="pgl-cursor" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 3l14 8-6 1.5L9.5 19z" /></svg>' +
		'</div></div>';

	var win = root.querySelector('.pgl-win');
	var scaler = root.querySelector('.pgl-scale');
	var cursor = root.querySelector('.pgl-cursor');
	var editor = root.querySelector('[data-editor]');
	var chips = {};
	root.querySelectorAll('[data-chip]').forEach(function (el) {
		chips[el.dataset.chip] = el;
	});
	var stages = {};
	root.querySelectorAll('[data-stage]').forEach(function (el) {
		stages[el.dataset.stage] = el;
	});

	function fit() {
		var compact = root.clientWidth < 640;
		W = compact ? 420 : BASE_W;
		H = compact ? 700 : BASE_H;
		win.classList.toggle('is-compact', compact);
		scaler.style.width = W + 'px';
		win.style.height = H + 'px';
		var s = Math.min(1, root.clientWidth / W);
		scaler.style.transform = 'scale(' + s + ')';
		root.style.height = H * s + 'px';
	}
	new ResizeObserver(fit).observe(root);
	fit();

	function set(key, state, label, note) {
		var el = stages[key];
		el.dataset.state = state;
		el.querySelector('[data-badge]').textContent = label;
		if (note !== undefined) el.querySelector('[data-note]').textContent = note;
	}

	// Show a scene's query, with every stage either waiting or finished.
	function show(name, done) {
		var sc = SCENES[name];
		Object.keys(chips).forEach(function (k) {
			chips[k].classList.toggle('is-on', k === name);
		});
		var text = sql(sc.sql);
		if (sc.mark) text = text.replace(sql(sc.mark), '<mark>' + sql(sc.mark) + '</mark>');
		editor.innerHTML = text;
		editor.classList.toggle('is-marked', false);
		stages.translate.querySelector('[data-body]').innerHTML = sc.out;
		stages.run.querySelector('[data-body]').innerHTML = sc.rows;
		['parse', 'check', 'translate', 'run'].forEach(function (k) {
			set(k, 'wait', '', k === 'run' ? '' : undefined);
		});
		if (done) finish(name, 4);
	}

	// Mark the first `n` stages of a scene as finished.
	function finish(name, n) {
		var sc = SCENES[name];
		if (n >= 1) set('parse', 'pass', 'PASS');
		if (n >= 2) set('check', 'pass', 'PASS');
		if (n >= 3) {
			set('translate', sc.translate[0], sc.translate[1]);
			editor.classList.toggle('is-marked', !!sc.mark);
		}
		if (n >= 4) set('run', sc.run[0], sc.run[1], sc.run[2]);
	}

	function move(x, y, ms) {
		cursor.style.transitionDuration = ms + 'ms';
		cursor.style.transform = 'translate(' + x + 'px, ' + y + 'px)';
	}
	function at(el) {
		var w = win.getBoundingClientRect();
		var r = el.getBoundingClientRect();
		var s = w.width / W;
		return [(r.left - w.left + r.width * 0.5) / s, (r.top - w.top + r.height * 0.6) / s];
	}

	var reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
	show('runs', true);
	move(W + 40, H - 60, 0);
	if (reduced) return;

	// The loop pauses while the window is off screen or the tab is hidden.
	var visible = false;
	var wake = null;
	function check() {
		if (wake && visible && !document.hidden) {
			wake();
			wake = null;
		}
	}
	new IntersectionObserver(function (entries) {
		visible = entries[0].isIntersecting;
		check();
	}).observe(root);
	document.addEventListener('visibilitychange', check);
	function sleep(ms) {
		return new Promise(function (done) {
			setTimeout(done, ms);
		});
	}
	function waitVisible() {
		if (visible && !document.hidden) return Promise.resolve();
		return new Promise(function (done) {
			wake = done;
		});
	}

	async function pick(name) {
		var p = at(chips[name]);
		move(p[0], p[1], 1200);
		await sleep(1320);
		chips[name].classList.add('is-pressed');
		await sleep(160);
		chips[name].classList.remove('is-pressed');
		show(name, false);
		move(p[0] + 60, p[1] + 260, 1500);
		for (var n = 1; n <= 4; n += 1) {
			await sleep(n === 1 ? 450 : 520);
			finish(name, n);
		}
	}

	async function loop() {
		for (;;) {
			await waitVisible();
			await sleep(2600);
			await pick('refused');
			await sleep(4800);
			await pick('runs');
			await sleep(2400);
		}
	}
	loop();
})();
