// The hero mark: the SQLBabel mark as two dot-shaded discs turning slowly, the yellow one over the
// ink one, each with a speech bubble's tail on opposite sides. Drawn like the stacks on
// sqlstack.io. The canvas is decoration only; a click or tap on the mark knocks the disc nearest it,
// as on sqlstack.io, and the discs spring back.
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
	// On a light page the dots are drawn larger and more opaque, or the yellow fades into the white.
	let ink = { size: 1, alpha: 0.3 };
	let angle = 0.9;
	// Each disc's offset from its place on screen, and its velocity, while it springs back.
	LAYERS.forEach((layer) => (layer.o = { x: 0, y: 0, vx: 0, vy: 0 }));
	const kicks = [];

	function readColours() {
		const style = getComputedStyle(root);
		background = rgb(style.getPropertyValue('--background'));
		const lightPage = background[0] + background[1] + background[2] > 3 * 128;
		ink = lightPage ? { size: 1.3, alpha: 0.75 } : { size: 1, alpha: 0.3 };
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
		const baseX = cx;
		const baseY = cy;

		for (let i = LAYERS.length - 1; i >= 0; i -= 1) {
			const layer = LAYERS[i];
			cx = baseX + layer.o.x;
			cy = baseY + layer.o.y;
			const buckets = [[], [], [], [], []];
			const add = ([x, y], light) => buckets[Math.min(4, Math.max(0, Math.floor(light * 5)))].push(x, y);
			const flush = () => {
				buckets.forEach((points, b) => {
					if (!points.length) return;
					const light = (b + 0.5) / 5;
					const r = dot * ink.size * (0.45 + 1.1 * light);
					ctx.beginPath();
					for (let p = 0; p < points.length; p += 2) {
						ctx.moveTo(points[p] + r, points[p + 1]);
						ctx.arc(points[p], points[p + 1], r, 0, Math.PI * 2);
					}
					ctx.globalAlpha = Math.min(1, ink.alpha + (1 - ink.alpha) * light);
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
		cx = baseX;
		cy = baseY;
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
		if (moving()) angle += (elapsed / 1000) * ((Math.PI * 2) / TURN_SECONDS);
		// Knocked discs spring back, with a little overshoot.
		while (kicks.length && kicks[0].at <= time) {
			const k = kicks.shift();
			k.o.vx += k.vx;
			k.o.vy += k.vy;
		}
		let bouncing = kicks.length > 0;
		const sub = elapsed / 1000 / 4;
		for (const { o } of LAYERS) {
			for (let i = 0; i < 4; i += 1) {
				o.vx += (-90 * o.x - 6 * o.vx) * sub;
				o.vy += (-90 * o.y - 6 * o.vy) * sub;
				o.x += o.vx * sub;
				o.y += o.vy * sub;
			}
			if (Math.abs(o.x) + Math.abs(o.y) + (Math.abs(o.vx) + Math.abs(o.vy)) / 20 > 0.05) bouncing = true;
			else o.x = o.y = o.vx = o.vy = 0;
		}
		draw();
		if (moving() || bouncing) frame = requestAnimationFrame(tick);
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
	// The disc nearest the click is pushed away from it, and the push runs on into the other disc.
	function knock(x, y) {
		const at = performance.now();
		const V = scale * 3;
		const mid = LAYERS.map((layer) => cy + scale * (layer.top + HEIGHT / 2) * COS);
		const near = mid.reduce((b, m, i) => (Math.abs(m - y) < Math.abs(mid[b] - y) ? i : b), 0);
		const reach = Math.max(0.35, 1 - Math.max(0, Math.hypot(x - cx, y - mid[near]) - scale * 1.1) / (scale * 2));
		const dx = cx - x;
		const dy = (mid[near] - y) * 0.5;
		const len = Math.hypot(dx, dy) || 1;
		LAYERS.forEach((layer, i) => {
			const f = reach * 0.55 ** Math.abs(i - near);
			kicks.push({ o: layer.o, at: at + 60 * Math.abs(i - near), vx: (dx / len) * V * f, vy: (dy / len) * V * f });
		});
		kicks.sort((a, b) => a.at - b.at);
	}
	// A click on the empty background over the mark knocks it. The canvas itself takes no pointer
	// events, so text selection still starts there; the playground and text keep their clicks.
	document.querySelector('main').addEventListener('click', (e) => {
		if (reduced.matches || !e.target.matches('main, .hero, .hero-text, .hero-visual')) return;
		const box = canvas.getBoundingClientRect();
		const x = e.clientX - box.left;
		const y = e.clientY - box.top;
		if (x < 0 || y < 0 || x > box.width || y > box.height) return;
		knock(x, y);
		wake();
	});
	reduced.addEventListener('change', wake);

	readColours();
	layout();
	draw();
	wake();
})();
