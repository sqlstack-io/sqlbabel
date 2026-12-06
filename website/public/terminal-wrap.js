// On a narrow screen the terminals wrap their long lines at words instead of running past the
// edge. Each line gets a hanging indent, so a wrapped line continues under where its text starts:
// after a diagnostic's label, under the carets, or indented under a command. Wide screens keep
// every line whole (styles.css).
(function () {
	// The column a wrapped line continues at, from the line's text as shown.
	function hang(text, command) {
		if (command) return 4; // past the `$ ` prompt and a two-space indent
		var m =
			/^(\s*\d*\s*\|\s*)\^/.exec(text) || // carets: continue under them
			/^(\s*= [\w ]+:\s)/.exec(text) || // = help: / = note:
			/^(\w+\[\w+\]:\s)/.exec(text) || // error[SBL0201]:
			/^(\s*-->\s)/.exec(text) || // --> file:line:col
			/^(\s*\d*\s*\|\s?\s*)/.exec(text); // a source line behind the gutter
		if (m) return m[1].length;
		return /^\s*/.exec(text)[0].length + 2;
	}

	// Where a line may break: words with a hyphen (`--no-config`, `-->`) stay whole, and paths and
	// qualified names break after `/`, `(` or the dot between two names rather than mid-word.
	function breaks(line) {
		return line
			.split(/(<[^>]+>)/)
			.map(function (part) {
				if (part[0] === '<') return part;
				return part
					.replace(/\/(?=\w)/g, '/<wbr>')
					.replace(/\((?!\s)/g, '(<wbr>')
					.replace(/[^\s<>]*-[^\s<>]*/g, '<span class="nobreak">$&</span>');
			})
			.join('')
			.replace(/<\/span>\.<span/g, '</span>.<wbr><span');
	}

	document.querySelectorAll('pre.terminal').forEach(function (pre) {
		if (pre.closest('.pgl')) return;
		var lines = pre.innerHTML.split('\n');
		var texts = lines.map(function (line) {
			var probe = document.createElement('span');
			probe.innerHTML = line;
			return probe.textContent;
		});
		pre.innerHTML = lines
			.map(function (line, i) {
				var n = hang(texts[i], /class="cmd"/.test(line));
				// A source line with carets under it never wraps, or the carets would mark the wrong text.
				var marked = /^\s*\d+\s*\|/.test(texts[i]) && /^\s*\|\s*\^/.test(texts[i + 1] || '');
				var cls = marked ? 'ln marked' : 'ln';
				return '<span class="' + cls + '" style="--hang:' + n + 'ch">' + (breaks(line) || ' ') + '</span>';
			})
			.join('');
		pre.classList.add('wraps');
	});
})();
