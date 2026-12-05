// The hero terminal plays its session in a loop: each command is typed, its output appears line by
// line, and the caret under the refused call is drawn in. The session is the page's real text, so
// without JS, or with reduced motion, it shows in full. Lines only fade, so the terminal keeps its
// height and screen readers read the whole session.
(function () {
	var root = document.querySelector('[data-hero-term]');
	if (!root) return;
	var pre = root.querySelector('pre');
	pre.innerHTML = pre.innerHTML
		.split('\n')
		.map(function (line) {
			return '<span class="ln">' + (line || ' ') + '</span>';
		})
		.join('');
	pre.querySelectorAll('.bad').forEach(function (el) {
		if (/^\^+$/.test(el.textContent)) el.classList.add('draw');
	});
	// On a narrow screen the session scrolls sideways; the right edge fades while there's more.
	function edge() {
		pre.classList.toggle('has-more', pre.scrollLeft + pre.clientWidth < pre.scrollWidth - 2);
	}
	pre.addEventListener('scroll', edge, { passive: true });
	new ResizeObserver(edge).observe(pre);
	if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;

	var lines = Array.prototype.slice.call(pre.querySelectorAll('.ln'));
	var caret = document.createElement('span');
	caret.className = 'caret';
	caret.setAttribute('aria-hidden', 'true');

	// The loop pauses while the terminal is off screen or the tab is hidden.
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
	function awake() {
		if (visible && !document.hidden) return Promise.resolve();
		return new Promise(function (done) {
			wake = done;
		});
	}

	// Types a command by widening the box that shows it, one character at a time. Where the command
	// runs past the terminal's edge (a narrow screen), it appears whole instead.
	async function type(line) {
		var cmd = line.querySelector('.cmd, .cmd-cont');
		var chars = cmd.textContent.length + (cmd.classList.contains('cmd') ? 2 : 0); // the prompt
		line.classList.add('is-on');
		if (cmd.offsetLeft + cmd.offsetWidth > pre.clientWidth) return sleep(400);
		line.classList.add('is-typing');
		line.appendChild(caret);
		for (var n = chars - cmd.textContent.trimStart().length; n <= chars; n += 1) {
			cmd.style.width = n + 'ch';
			await sleep(22 + Math.random() * 30);
		}
		await sleep(380);
		line.classList.remove('is-typing');
		cmd.style.width = '';
		caret.remove();
	}

	// The page opens on the whole session; the loop starts once a reader has seen it.
	async function play() {
		lines.forEach(function (line) {
			line.classList.add('is-on');
		});
		root.classList.add('is-playing');
		await awake();
		await sleep(3200);
		for (;;) {
			pre.classList.add('is-fading');
			await sleep(450);
			await awake();
			lines.forEach(function (line) {
				line.classList.remove('is-on');
			});
			pre.classList.remove('is-fading');
			await sleep(700);
			for (var i = 0; i < lines.length; i += 1) {
				var line = lines[i];
				if (line.querySelector('.cmd, .cmd-cont')) {
					await type(line);
					continue;
				}
				line.classList.add('is-on');
				// A pause after each result, and the caret line held while it draws.
				if (/done,/.test(line.textContent)) await sleep(1500);
				else if (line.querySelector('.draw')) await sleep(650);
				else await sleep(i < 6 ? 110 : 70);
			}
			await sleep(5600);
		}
	}
	play();
})();
