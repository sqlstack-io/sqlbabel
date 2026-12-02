// The hero mark: the SQLBabel mark as two dot-shaded discs turning slowly, the yellow one over the
// ink one, each with a speech bubble's tail on opposite sides. Drawn like the stacks on
// sqlstack.io. The canvas is decoration only; a click or tap on the mark sends a ripple through its
// dots.
(() => {
	const root = document.querySelector('[data-babel-mark]');
	if (!root) return;
	const canvas = root.querySelector('canvas');
	const ctx = canvas.getContext('2d');
	const reduced = window.matchMedia('(prefers-reduced-motion: reduce)');

	const TILT = 0.5; // camera elevation in radians
	const SIN = Math.sin(TILT);
	const COS = Math.cos(TILT);
	const HEIGHT = 0.24; // disc thickness, in units of the radius
	const GAP = 0.12;
	const TURN_SECONDS = 48;
	const SPOKES = 112;
	const ROWS = 4;
	const RINGS = 6;
	const LIGHT = (() => {
		const v = [-0.62, -0.55, 0.56];
		const n = Math.hypot(...v);
		return v.map((c) => c / n);
	})();
	// Top to bottom. `tail` is the angle of the speech bubble's tail on the disc, `colour` a CSS
	// custom property read from the page.
	const LAYERS = [
		{ radius: 0.94, tail: 0.35, colour: '--mark-yellow' },
		{ radius: 1, tail: Math.PI + 0.35, colour: '--foreground' },
	];
	const total = LAYERS.length * HEIGHT + (LAYERS.length - 1) * GAP;
	LAYERS.forEach((layer, i) => (layer.top = -total / 2 + i * (HEIGHT + GAP)));

	function rgb(value) {
		const hex = value.trim().replace('#', '');
		const full = hex.length === 3 ? hex.split('').map((c) => c + c).join('') : hex;
		const n = parseInt(full, 16);
		return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
	}

	let width = 0;
	let height = 0;
	let scale = 0;
	let cx = 0;
	let cy = 0;
	let dpr = 1;
	let background = [255, 255, 255];
	let angle = 0.9;
	let now = 0;
	const ripples = [];
	const RIPPLE_SECONDS = 1.6;

	function readColours() {
		const style = getComputedStyle(root);
		background = rgb(style.getPropertyValue('--background'));
		for (const layer of LAYERS) layer.rgb = rgb(style.getPropertyValue(layer.colour));
	}

	function layout() {
		width = root.clientWidth;
		height = root.clientHeight;
		if (!width) return;
		dpr = Math.min(window.devicePixelRatio || 1, 2);
		canvas.width = Math.round(width * dpr);
		canvas.height = Math.round(height * dpr);
		scale = Math.min(width, height * 1.25) * 0.36;
		cx = width / 2;
		cy = height / 2;
	}

	// A point on the mark, in its own units, to the screen: x across, y down, z towards the viewer.
	const project = (x, y, z) => [cx + scale * x, cy + scale * (y * COS + z * SIN)];

	function draw() {
		if (!width) return;
		ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
		ctx.clearRect(0, 0, width, height);
		const dot = scale / 150;
		const band = scale * 0.22;
		const waves = ripples
			.map((q) => ({ x: q.x, y: q.y, age: (now - q.t) / 1000 }))
			.filter((q) => q.age < RIPPLE_SECONDS)
			.map((q) => ({ x: q.x, y: q.y, r: q.age * scale * 2.6, fade: 1 - q.age / RIPPLE_SECONDS }));

		for (let i = LAYERS.length - 1; i >= 0; i -= 1) {
			const layer = LAYERS[i];
			const buckets = [[], [], [], [], []];
			const add = ([x, y], light) => buckets[Math.min(4, Math.max(0, Math.floor(light * 5)))].push(x, y);
			const flush = () => {
				buckets.forEach((points, b) => {
					if (!points.length) return;
					const light = (b + 0.5) / 5;
					const r = dot * (0.45 + 1.1 * light);
					ctx.beginPath();
					for (let p = 0; p < points.length; p += 2) {
						// Dots on a passing ripple swell and are pushed outwards from where the click landed.
						let x = points[p];
						let y = points[p + 1];
						let k = 0;
						for (const q of waves) {
							const dx = x - q.x;
							const dy = y - q.y;
							const d = Math.hypot(dx, dy) || 1;
							const push = Math.exp(-(((d - q.r) / band) ** 2)) * q.fade;
							if (push < 0.01) continue;
							x += (dx / d) * push * scale * 0.07;
							y += (dy / d) * push * scale * 0.07;
							k += push;
						}
						const size = r * (1 + 1.3 * Math.min(1, k));
						ctx.moveTo(x + size, y);
						ctx.arc(x, y, size, 0, Math.PI * 2);
					}
					ctx.globalAlpha = Math.min(1, 0.3 + 0.7 * light);
					ctx.fillStyle = `rgb(${layer.rgb})`;
					ctx.fill();
					points.length = 0;
				});
				ctx.globalAlpha = 1;
			};

			// The tail: a wedge out of the disc's side that narrows and drops, like a speech bubble's.
			const tail = (front) => {
				const base = layer.tail + angle;
				if (Math.sin(base) >= 0 !== front) return;
				// Rows of dots across the tail as wide apart as the disc's, so it doesn't clump at the tip.
				const pitch = (Math.PI * 2) / SPOKES;
				for (let t = 0; t <= 1.001; t += 0.09) {
					const reach = layer.radius * (1 + 0.34 * t);
					const half = 0.2 * (1 - t) + 0.015;
					// Its top edge slopes down and its bottom edge a little less, meeting below the disc.
					const upper = layer.top + HEIGHT * 0.95 * t;
					const lower = layer.top + HEIGHT * (1 + 0.35 * t);
					const rows = Math.max(1, Math.round(ROWS * (1 - 0.7 * t)));
					const across = Math.max(1, Math.round((2 * half) / pitch));
					for (let k = 0; k <= across; k += 1) {
						const theta = base + half * ((2 * k) / across - 1);
						const nx = Math.cos(theta);
						const nz = Math.sin(theta);
						const light = 0.2 + 0.8 * Math.max(0, nx * LIGHT[0] + nz * LIGHT[2]);
						for (let row = 0; row < rows; row += 1) {
							const y = upper + (lower - upper) * ((row + 0.5) / rows);
							add(project(reach * nx, y, reach * nz), light);
						}
					}
				}
				flush();
			};

			// The half of the tail behind the disc first, so the disc hides what it covers.
			tail(false);
			const r = layer.radius * scale;
			const topY = cy + scale * layer.top * COS;
			const bottomY = cy + scale * (layer.top + HEIGHT) * COS;
			ctx.beginPath();
			ctx.ellipse(cx, topY, r, r * SIN, 0, Math.PI, Math.PI * 2);
			ctx.lineTo(cx + r, bottomY);
			ctx.ellipse(cx, bottomY, r, r * SIN, 0, 0, Math.PI);
			ctx.closePath();
			ctx.fillStyle = `rgb(${background})`;
			ctx.fill();

			// The side, facing the viewer.
			for (let s = 0; s < SPOKES; s += 1) {
				const theta = (s / SPOKES) * Math.PI * 2 + angle;
				const nx = Math.cos(theta);
				const nz = Math.sin(theta);
				if (nz < -0.05) continue;
				const light = 0.2 + 0.8 * Math.max(0, nx * LIGHT[0] + nz * LIGHT[2]);
				for (let row = 0; row < ROWS; row += 1) {
					const y = layer.top + ((row + 0.5) / ROWS) * HEIGHT;
					add(project(layer.radius * nx, y, layer.radius * nz), light);
				}
			}
			// The cap.
			const capLight = 0.25 + 0.75 * Math.max(0, -LIGHT[1]);
			for (let ring = 1; ring <= RINGS; ring += 1) {
				const rho = ring / RINGS;
				const spokes = Math.round(SPOKES * rho);
				for (let s = 0; s < spokes; s += 1) {
					const theta = (s / spokes) * Math.PI * 2 + angle;
					const nx = Math.cos(theta);
					const nz = Math.sin(theta);
					const light = capLight * (0.75 + (0.25 * rho * (nx * LIGHT[0] + nz * LIGHT[2] + 1)) / 2);
					add(project(layer.radius * rho * nx, layer.top, layer.radius * rho * nz), light);
				}
			}
			flush();
			tail(true);
		}
	}

	let onScreen = true;
	let last = 0;
	let frame = 0;
	const moving = () => !reduced.matches && onScreen && !document.hidden;
	function tick(time) {
		frame = 0;
		const elapsed = last ? Math.min(time - last, 100) : 0;
		// Thirty frames a second is plenty for a slow turn.
		if (last && elapsed < 32) {
			frame = requestAnimationFrame(tick);
			return;
		}
		last = time;
		now = time;
		while (ripples.length && time - ripples[0].t > RIPPLE_SECONDS * 1000) ripples.shift();
		if (moving()) angle += (elapsed / 1000) * ((Math.PI * 2) / TURN_SECONDS);
		draw();
		if (moving() || ripples.length) frame = requestAnimationFrame(tick);
		else last = 0;
	}
	const wake = () => {
		if (!frame) frame = requestAnimationFrame(tick);
	};

	new ResizeObserver(() => {
		layout();
		draw();
	}).observe(root);
	new IntersectionObserver(([entry]) => {
		onScreen = entry.isIntersecting;
		wake();
	}).observe(root);
	new MutationObserver(() => {
		readColours();
		draw();
	}).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
	document.addEventListener('visibilitychange', wake);
	// A click on the empty background over the mark ripples it. The canvas itself takes no pointer
	// events, so text selection still starts there; the playground window and text keep their clicks.
	document.querySelector('main').addEventListener('click', (e) => {
		if (reduced.matches || !e.target.matches('main, .hero, .hero-text, .hero-visual')) return;
		const box = canvas.getBoundingClientRect();
		const x = e.clientX - box.left;
		const y = e.clientY - box.top;
		if (x < 0 || y < 0 || x > box.width || y > box.height) return;
		ripples.push({ x, y, t: performance.now() });
		if (ripples.length > 4) ripples.shift();
		wake();
	});
	reduced.addEventListener('change', wake);

	readColours();
	layout();
	draw();
	wake();
})();
