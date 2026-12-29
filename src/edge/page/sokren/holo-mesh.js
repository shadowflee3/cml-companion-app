// SPDX-License-Identifier: MPL-2.0
// Changed for CML Companion: each triangle and each line also carries the letter of the part it belongs to (`kinds` and
// `lineKinds`), so that the app can light up the guns. Search for `letter`. The rest is as Sokren wrote it.
// Turns the text of a hologram (holo-data.js) into a 3D mesh: triangles, outlines, fine lines, exhausts and wheels.
// round = 0 (straight edges) to 1 (soft curves).
// Units while building: u = nose to tail, v = sideways, z = up, in % of the drawing.
// Parts: H main body, B side body, W wing, F fin, X slab, K wheel, M mudguard, C canopy, V windscreen, Y side window,
// N glass pane, T turret, O disc, G gun, J barrel, U cylinder, S strut, E exhaust, P and L panel lines.
/** Corners of the two triangles that make a line: which end, which side. */
const QUAD = [
	[0, -1],
	[0, 1],
	[1, 1],
	[0, -1],
	[1, 1],
	[1, -1],
];

/** Number of the first folding wing, less one, among the parts that move. */
const WING = 100;

export function buildHull(text, round = 0.5, volume = "||", moves = {}) {
	let tri = new Float64Array(1 << 17),
		used = 0;
	const rim = [],
		fineLines = [],
		plumes = [],
		wheels = [];
	const pairs = (s) =>
		(s || "")
			.trim()
			.split(/\s+/)
			.filter(Boolean)
			.map((p) => p.split(",").map(Number));
	const [topText, botText, main = "", extra = "", more = ""] = volume.split("|");
	const parts = (text + ";" + extra)
		.split(";")
		.map((s) => s.trim())
		.filter(Boolean)
		.map((s) => {
			const [, wing, side, k, opt, rest] = s.match(/^(?:~(\d))?([<>]?)([A-Z])(\S*)\s+(.*)$/);
			return { side, k, opt, n: pairs(rest), own: wing ? WING + +wing : null };
		});
	for (const p of parts) if (p.k === "R") round = p.n[0][0];
	const us = parts.flatMap((p) => ("HWB".includes(p.k) ? p.n.map((q) => q[0]) : p.k === "G" ? p.n[0].slice(0, 2) : [])),
		u0 = us.length ? Math.min(...us) : 0,
		size = us.length ? (Math.max(...us) - u0) / 100 : 1,
		at = (t) => u0 + t * size;
	// One height entry per W and B; "±" makes a second copy, upside down.
	const heights = (main + " " + more).trim().split(/\s+/);
	let turn = 0;
	const solids = [];
	for (const p of parts) {
		if (!"WB".includes(p.k)) {
			if (p.k !== "R") solids.push(p);
			continue;
		}
		const h = heights[turn++] || "0",
			two = h[0] === "±",
			a = h
				.replace("±", "")
				.split(",")
				.map((x) => (+x || 0) * size);
		solids.push({ ...p, h: a });
		if (two) solids.push({ ...p, h: [-a[0], p.k === "W" ? -(a[1] ?? a[0]) : -(a[1] || 0), p.k === "W" ? -(a[2] || 0) : a[2], a[3]] });
	}

	const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]],
		cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]],
		dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2],
		unit = (a) => {
			const l = Math.hypot(a[0], a[1], a[2]) || 1;
			return [a[0] / l, a[1] / l, a[2] / l];
		};
	// Points are [v, u, z]. n = normals, out = direction used to draw the outline (none: zero).
	const NONE = [0, 0, 0];
	// What moves is kept apart: 0 the ship, 1 the tilting engines, 2 and more the landing gear, from WING the folding wings. `force`: decided by the part.
	const owner = [],
		letters = [];
	let letter = "";
	let force = null,
		gilt = false;
	const tilts = (p) => moves.vtol && p[1] >= moves.vtol.from[0] && Math.abs(p[0]) >= moves.vtol.from[1];
	const face = (p, n, o = {}) => {
		letters.push(letter);
		owner.push(force ?? (tilts([(Math.abs(p[0][0]) + Math.abs(p[1][0]) + Math.abs(p[2][0])) / 3, (p[0][1] + p[1][1] + p[2][1]) / 3]) ? 1 : 0));
		// Eleven numbers per corner, in the order the drawing reads them: place, normal, outline direction, tone, gold.
		for (let i = 0; i < 3; i++) {
			const a = p[i],
				b = n[i],
				e = o.out ? o.out[i] : NONE;
			if (used + 11 > tri.length) {
				const more = new Float64Array(tri.length * 2);
				more.set(tri);
				tri = more;
			}
			for (let j = 0; j < 3; j++) {
				tri[used + j] = a[j];
				tri[used + 3 + j] = b[j];
				tri[used + 6 + j] = e[j];
			}
			tri[used + 9] = o.tone ?? 1;
			tri[used + 10] = o.gold ? 1 : 0;
			used += 11;
		}
	};
	const line = (p, o = {}) => {
		for (let i = 0; i + 1 < p.length; i++) (o.rim ? rim : fineLines).push({ letter, of: force ?? (tilts(p[i]) && tilts(p[i + 1]) ? 1 : 0), a: p[i], b: p[i + 1], al: o.al ?? 0.6, gold: o.gold || gilt ? 1 : 0, w: o.w ?? 0.8 });
	};
	// A grid of rows of points becomes a smooth surface; its normals point away from "from".
	const skin = (rows, o = {}) => {
		const R = rows.length,
			N = rows[0].length,
			nn = rows.map((r) => r.map(() => [0, 0, 0]));
		const mid = rows.map((r) => [0, 1, 2].map((j) => r.reduce((s, p) => s + p[j], 0) / N));
		for (let i = 0; i + 1 < R; i++)
			for (let j = 0; j < N - (o.open ? 1 : 0); j++) {
				const k = (j + 1) % N,
					A = rows[i][j],
					B = rows[i][k],
					C = rows[i + 1][k],
					D = rows[i + 1][j],
					n = cross(sub(C, A), sub(D, B));
				let side = 0;
				for (let x = 0; x < 3; x++) side += n[x] * ((A[x] + B[x] + C[x] + D[x]) / 4 - (o.from ? o.from[x] : (mid[i][x] + mid[i + 1][x]) / 2));
				const s = side < 0 ? -1 : 1;
				for (const m of [nn[i][j], nn[i][k], nn[i + 1][k], nn[i + 1][j]]) for (let x = 0; x < 3; x++) m[x] += s * n[x];
			}
		const un = nn.map((r) => r.map(unit));
		const out = (n) => (o.outline === false ? { ...o, out: null } : { ...o, out: n });
		for (let i = 0; i + 1 < R; i++)
			for (let j = 0; j < N - (o.open ? 1 : 0); j++) {
				const k = (j + 1) % N,
					a = un[i][j],
					c = un[i + 1][k],
					n = [a, un[i][k], c],
					m = [a, c, un[i + 1][j]];
				face([rows[i][j], rows[i][k], rows[i + 1][k]], n, out(n));
				face([rows[i][j], rows[i + 1][k], rows[i + 1][j]], m, out(m));
			}
		if (!o.open)
			for (const [i, s] of [
				[0, 1],
				[R - 1, -1],
			]) {
				const c = mid[i],
					r = rows[i];
				if (Math.hypot(...sub(r[0], c)) < 0.05) continue;
				const n = unit([0, -s, 0]);
				for (let j = 0; j < N; j++) face([c, r[j], r[(j + 1) % N]], [n, n, n], o);
			}
	};

	// Cut each corner with a short curve; sharp tips are cut less, so that they stay tips.
	const soften = (q, R) =>
		q.flatMap((p, i) => {
			const a = q[(i + q.length - 1) % q.length],
				b = q[(i + 1) % q.length],
				la = Math.hypot(a[0] - p[0], a[1] - p[1]),
				lb = Math.hypot(b[0] - p[0], b[1] - p[1]);
			if (!R || la < 0.01 || lb < 0.01 || p[1] === 0) return [p];
			const cos = ((a[0] - p[0]) * (b[0] - p[0]) + (a[1] - p[1]) * (b[1] - p[1])) / la / lb;
			if (cos < -0.995) return [p];
			const d = Math.min(R * Math.sqrt((1 - cos) / 2), la * 0.48, lb * 0.48);
			const A = [p[0] + ((a[0] - p[0]) * d) / la, p[1] + ((a[1] - p[1]) * d) / la],
				B = [p[0] + ((b[0] - p[0]) * d) / lb, p[1] + ((b[1] - p[1]) * d) / lb];
			return [0, 0.33, 0.67, 1].map((t) => [0, 1].map((j) => (1 - t) ** 2 * A[j] + 2 * t * (1 - t) * p[j] + t * t * B[j]));
		});
	// Monotone cubic through the points: curved, but never wider than what was drawn.
	const curve = (U, Y, r = round) => {
		const n = U.length,
			D = [],
			M = [];
		if (n === 1) return () => Y[0];
		for (let i = 0; i < n - 1; i++) D.push((Y[i + 1] - Y[i]) / (U[i + 1] - U[i]));
		for (let i = 0; i < n; i++) M.push(i === 0 ? D[0] : i === n - 1 ? D[n - 2] : D[i - 1] * D[i] <= 0 ? 0 : 2 / (1 / D[i - 1] + 1 / D[i]));
		return (u) => {
			u = Math.max(U[0], Math.min(U[n - 1], u));
			let i = 0;
			while (i < n - 2 && u > U[i + 1]) i++;
			const h = U[i + 1] - U[i],
				t = (u - U[i]) / h,
				lin = Y[i] + t * (Y[i + 1] - Y[i]);
			const cub = (1 + 2 * t) * (1 - t) ** 2 * Y[i] + t * (1 - t) ** 2 * h * M[i] + t * t * (3 - 2 * t) * Y[i + 1] + t * t * (t - 1) * h * M[i + 1];
			return lin + (cub - lin) * r;
		};
	};
	const prof = (s) => {
			const p = pairs(s);
			return curve(
				p.map((q) => at(q[0])),
				p.map((q) => q[1] * size),
				Math.max(0.5, round),
			);
		},
		roof = prof(topText),
		belly = prof(botText);

	// Bodies: tubes that follow a width and a height.
	const bodies = [],
		plates = [];
	const loft = (secs, ax, h) => {
		const U = secs.map((s) => s[0]),
			n = U.length,
			a = U[0],
			b = U[n - 1],
			W = curve(
				U,
				secs.map((s) => s[1]),
			),
			big = Math.max(...secs.map((s) => s[1])),
			engine = h && parts.some((e) => e.k === "E" && Math.abs(e.n[0][1] - Math.abs(ax)) < 3.2 && Math.abs(e.n[0][0] - b) < 5);
		const nose = Math.min(secs[0][1] * 1.1 * round, (b - a) * 0.2),
			tail = Math.min(secs[n - 1][1] * (engine ? 0.15 : 0.6) * round, (b - a) * 0.12),
			pow = 2 + (1 - round) * (h ? 0.5 : 1.6);
		const cap = (d, e) => (d >= e ? 1 : Math.sqrt(Math.max(0, 1 - (1 - d / e) ** 2)));
		const sec = (u) => {
			const g = Math.max(0.02, Math.min(cap(u - a, nose), cap(b - u, tail))),
				w = W(u);
			let z, H;
			if (h) {
				z = h[0] + ((h[1] || 0) * (u - a)) / (b - a);
				H = h[2] ? h[2] * Math.sqrt(w / big) : w;
			} else {
				const t = roof(u),
					l = belly(u);
				z = (t + l) / 2;
				H = Math.max(0.4, (t - l) / 2);
			}
			return { w: w * g, z, H: H * g };
		};
		const lift = (k, s) => s.H * Math.max(0, 1 - Math.abs(k) ** pow) ** (1 / pow),
			B = { ax, a, b, big, sec, lift, engine, main: !h };
		bodies.push(B);
		const cuts = [
			...new Set([...U, ...(nose > 0.3 ? [0.06, 0.25, 0.6, 1].map((t) => a + nose * t) : []), ...(tail > 0.3 ? [1, 0.5, 0.15, 0].map((t) => b - tail * t) : [])]),
		].sort((x, y) => x - y);
		const us = cuts
			.flatMap((u, i) => {
				if (!i) return [u];
				const d = u - cuts[i - 1],
					m = Math.max(1, Math.ceil(d / 3.5));
				return Array.from({ length: m }, (_, j) => cuts[i - 1] + (d * (j + 1)) / m);
			})
			.filter((u, i, l) => !i || u - l[i - 1] > 0.05);
		const N = big < 1.6 ? 8 : 16,
			ring = (u, grow = 0) => {
				const s = sec(u);
				return Array.from({ length: N }, (_, i) => {
					const t = (i * 2 * Math.PI) / N,
						c = Math.cos(t),
						d = Math.sin(t),
						f = (x) => Math.sign(x) * Math.abs(x) ** (2 / pow);
					return [ax + f(c) * (s.w + grow), u, s.z + f(d) * (s.H + grow)];
				});
			};
		skin(us.map((u) => ring(u)));
		if (big < 1.6) return;
		const hoop = (u, o) => {
			const r = ring(u, 0.08);
			line([...r, r[0]], o);
		};
		for (const k of [2, 6, 10, 14]) {
			const l = us.filter((u) => u >= a + nose * 0.6 && u <= b - tail * 0.6).map((u) => ring(u, 0.08)[(k * N) / 16]);
			line(l, { al: 0.3 });
		}
		let prev = a;
		for (const s of U.slice(1, -1))
			if (s - prev > 5 && b - s > 4) {
				hoop(s, { al: 0.3 });
				prev = s;
			}
		if (engine) {
			const L = b - a;
			hoop(a + L * 0.1);
			hoop(b - L * 0.16);
			hoop(b - L * 0.09);
		}
	};
	for (const p of solids) {
		if (p.k === "H") loft(p.n, 0);
		else if (p.k === "B") for (const s of +p.opt ? (p.side === ">" ? [1] : p.side === "<" ? [-1] : [1, -1]) : [1]) loft(p.n, s * +p.opt, p.h);
	}

	// Plates: wings and fins. "place" puts a point of the flat outline in space, "half" is half the thickness.
	const ears = (q) => {
		let I = q.map((_, i) => i),
			area = 0;
		q.forEach((p, i) => {
			const b = q[(i + 1) % q.length];
			area += p[0] * b[1] - b[0] * p[1];
		});
		if (area < 0) I.reverse();
		const T = [],
			C = (a, b, c) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
		let guard = 0;
		while (I.length > 3 && guard++ < 999) {
			let ok = false;
			for (let i = 0; i < I.length; i++) {
				const a = I[(i + I.length - 1) % I.length],
					b = I[i],
					c = I[(i + 1) % I.length];
				if (C(q[a], q[b], q[c]) < -1e-9) continue;
				if (I.some((j) => j !== a && j !== b && j !== c && C(q[a], q[b], q[j]) > 1e-9 && C(q[b], q[c], q[j]) > 1e-9 && C(q[c], q[a], q[j]) > 1e-9)) continue;
				T.push([a, b, c]);
				I.splice(i, 1);
				ok = true;
				break;
			}
			if (!ok) break;
		}
		if (I.length === 3) T.push(I);
		return T;
	};
	const plate = (q, place, half, box) => {
		const n = q.length,
			T = ears(q),
			e0 = box === true ? 0.35 : box;
		let area = 0;
		q.forEach((p, i) => {
			const b = q[(i + 1) % n];
			area += p[0] * b[1] - b[0] * p[1];
		});
		const sg = area > 0 ? 1 : -1;
		const inner = q.map((p, i) => {
			const a = q[(i + n - 1) % n],
				b = q[(i + 1) % n],
				e = unit([b[0] - a[0], b[1] - a[1], 0]),
				d = box ? e0 : Math.min(1.3, Math.hypot(b[0] - a[0], b[1] - a[1]) * 0.4);
			return [p[0] - e[1] * d * sg, p[1] + e[0] * d * sg];
		});
		for (const s of [1, -1]) {
			const up = q.map((p) => unit(sub(place(p, s), place(p, -s)))),
				I = inner.map((p, i) => place(p, s * half(p))),
				O = q.map((p, i) => place(p, box ? s * (half(p) - e0) : 0));
			for (const t of T)
				face(
					t.map((i) => I[i]),
					t.map((i) => up[i]),
				);
			for (let i = 0; i < n; i++) {
				const j = (i + 1) % n;
				let m = unit(cross(sub(O[j], O[i]), sub(I[j], I[i])));
				if (dot(m, up[i]) < 0) m = m.map((x) => -x);
				face([O[i], O[j], I[j]], [m, m, m]);
				face([O[i], I[j], I[i]], [m, m, m]);
				if (box && s > 0) {
					const l = place(q[i], e0 - half(q[i])),
						r = place(q[j], e0 - half(q[j])),
						c = [0, 1, 2].map((x) => (O[i][x] + O[j][x]) / 2),
						g = place([(inner[i][0] + inner[j][0]) / 2, (inner[i][1] + inner[j][1]) / 2], 0);
					let w = unit(cross(sub(O[j], O[i]), sub(l, O[i])));
					if (dot(w, sub(c, g)) < 0) w = w.map((x) => -x);
					face([O[i], O[j], r], [w, w, w]);
					face([O[i], r, l], [w, w, w]);
				}
			}
			if (box) line([...O, O[0]], { rim: 1, al: 0.95, w: 1.2 });
		}
		if (!box) {
			const e = q.map((p) => place(p, 0));
			line([...e, e[0]], { rim: 1, al: 1, w: 1.3 });
		}
	};
	const inside = (q, u, v) => {
		let c = false;
		q.forEach((a, i) => {
			const b = q[(i + 1) % q.length];
			if (a[1] > v !== b[1] > v && u < a[0] + ((b[0] - a[0]) * (v - a[1])) / (b[1] - a[1])) c = !c;
		});
		return c;
	};
	const sides = (p, v = 1) => (v ? (p.side === ">" ? [1] : p.side === "<" ? [-1] : [1, -1]) : [1]);
	for (const p of solids) {
		force = p.own;
		if (p.k === "W") {
			const q = soften(p.n, round * 4.5),
				vs = q.map((a) => a[1]),
				uu = q.map((a) => a[0]),
				lo = Math.min(...vs),
				hi = Math.max(...vs),
				a = Math.min(...uu),
				b = Math.max(...uu),
				h = p.h;
			const z = (u, v) => h[0] + (((h[1] ?? h[0]) - h[0]) * (v - lo)) / (hi - lo || 1) + ((h[2] || 0) * (u - a)) / (b - a),
				half = ([, v]) => (h[3] ? h[3] / 2 : 0.95 - (0.6 * (v - lo)) / (hi - lo || 1)),
				box = h[3] > 2.4 * size;
			for (const s of sides(p)) {
				plates.push({ s, q, z, half });
				plate(q, ([u, v], o) => [s * v, u, z(u, v) + o], half, box);
				if (p.opt !== "b") wing(s, q, z, half);
			}
		} else if (p.k === "F") {
			const [v0, lean = 0, th] = p.opt.split(",").map(Number),
				q = soften(
					p.n.map(([t, z]) => [at(t), z * size || 0.001]),
					round * 3,
				),
				zs = q.map((a) => a[1]),
				far = Math.max(...zs.map(Math.abs)),
				half = () => (th ? (th * size) / 2 : 0.45);
			for (const s of sides(p, v0)) plate(q, ([u, z], o) => [s * (v0 + (lean * Math.abs(z)) / far) + o, u, z], half, th > 2.4);
		}
	}
	force = null;

	// Slabs (vehicles): a side profile [u, z] given a width, with rounded edges, slightly bulging sides and a rounded plan.
	// Options: v, half width, taper at the top, edge radius, then the width of the nose and of the tail (1 = full).
	const slabs = [],
		num = (p) => p.opt.split(",").map(Number);
	for (const p of solids)
		if (p.k === "X") {
			const [v0, w, taper = 0, bevel = 1 + round * 5, nose = 1, tail = 1] = num(p),
				q = soften(
					p.n.map(([u, z]) => [u, z || 0.001]),
					0.6 + round * 6,
				),
				U = q.map((a) => a[0]),
				zs = q.map((a) => a[1]),
				lo = Math.min(...zs),
				hi = Math.max(...zs),
				a = Math.min(...U),
				b = Math.max(...U),
				L = b - a,
				rp = Math.min(w * 0.4, L * 0.2, 0.5 + round * 7);
			const span = (u) => {
				u = Math.max(a + 0.002, Math.min(b - 0.002, u));
				let l = 1e9,
					h = -1e9;
				q.forEach((s, i) => {
					const e = q[(i + 1) % q.length];
					if (s[0] > u !== e[0] > u) {
						const z = s[1] + ((e[1] - s[1]) * (u - s[0])) / (e[0] - s[0]);
						l = Math.min(l, z);
						h = Math.max(h, z);
					}
				});
				return h < l ? null : [l, h];
			};
			const ease = (t) => {
					t = Math.max(0, Math.min(1, t));
					return t * (2 - t);
				},
				turnIn = (d) => (d >= rp ? 0 : rp * (1 - Math.sqrt(Math.max(0, 1 - (1 - d / rp) ** 2))) * 0.85);
			const plan = (u) => w * (nose + (1 - nose) * ease((u - a) / L / 0.4)) * (tail + (1 - tail) * ease((b - u) / L / 0.4)) - turnIn(u - a) - turnIn(b - u);
			// Half width at a height, corners included.
			const half = ([u, z]) => {
				const s = span(u);
				if (!s) return 0;
				const [l, h] = s,
					H = h - l,
					W = plan(u),
					e = Math.min(bevel, H * 0.45, W * 0.6),
					f = Math.min(e, 0.5 + e * 0.55);
				z = Math.max(l, Math.min(h, z));
				let x = W - (taper * (z - lo)) / (hi - lo || 1) + W * 0.05 * round * Math.sin((Math.PI * (z - l)) / (H || 1));
				if (e > 0.01 && z > h - e) x -= e * (1 - Math.sqrt(Math.max(0, 1 - ((z - h + e) / e) ** 2)));
				else if (f > 0.01 && z < l + f) x -= f * (1 - Math.sqrt(Math.max(0, 1 - ((l + f - z) / f) ** 2)));
				return Math.max(0.02, x);
			};
			const cuts = [
				...new Set([
					a,
					b,
					...U,
					...[0.04, 0.15, 0.35, 0.65, 1].flatMap((t) => [a + rp * t, b - rp * t]),
					...(nose < 1 || tail < 1 ? [0.1, 0.2, 0.3, 0.4, 0.6, 0.7, 0.8, 0.9].map((t) => a + L * t) : []),
				]),
			]
				.sort((x, y) => x - y)
				.filter((u, i, l) => !i || u - l[i - 1] > 0.04 || u === b);
			const us = cuts.flatMap((u, i) => {
				if (!i) return [u];
				const d = u - cuts[i - 1],
					m = Math.ceil(d / 6);
				return Array.from({ length: m }, (_, j) => cuts[i - 1] + (d * (j + 1)) / m);
			});
			const ring = (u, y, g = 0) => {
				const [l, h] = span(u),
					H = h - l,
					W = plan(u),
					e = Math.min(bevel, H * 0.45, W * 0.6),
					f = Math.min(e, 0.5 + e * 0.55),
					Z = [
						...[0, 0.12, 0.38, 0.7, 1].map((t) => l + f * t),
						l + f + (H - e - f) * 0.33,
						l + f + (H - e - f) * 0.67,
						...[0, 0.3, 0.62, 0.88, 1].map((t) => h - e + e * t),
					],
					S = Z.map((z) => [half([u, z]) + g, z]),
					crown = Math.min(0.6, W * 0.03) * round;
				return [[y, u, l - g], ...S.map(([x, z]) => [y + x, u, z]), [y, u, h + crown + g], ...S.reverse().map(([x, z]) => [y - x, u, z])];
			};
			for (const s of sides(p, v0)) {
				const y = s * v0;
				slabs.push({ v: y, q, half, span, w, taper, crown: (u) => Math.min(0.6, plan(u) * 0.03) * round });
				skin(us.map((u) => ring(u, y)));
				if (w < 3) continue;
				// Fine lines: along the shoulders and the sills, and across where the profile turns.
				const G = us.map((u) => ring(u, y, 0.1));
				for (const i of [3, 10, 16, 23])
					line(
						G.map((r) => r[i]),
						{ al: i === 10 || i === 16 ? 0.62 : 0.3 },
					);
				p.n.forEach((c, i) => {
					const l = p.n[(i + p.n.length - 1) % p.n.length],
						r = p.n[(i + 1) % p.n.length],
						A = unit([c[0] - l[0], c[1] - l[1], 0]),
						B = unit([r[0] - c[0], r[1] - c[1], 0]);
					if (dot(A, B) > 0.96 || c[0] < a + 0.5 || c[0] > b - 0.5) return;
					const s = span(c[0]);
					if (!s || c[1] < (s[0] + s[1]) / 2) return;
					const g = ring(c[0], y, 0.12);
					line(g.slice(8, 19), { al: 0.34 });
				});
			}
		}
	const slabTop = (b, u, v, dir) => {
		const s = b.span(u);
		if (!s || u < b.q.reduce((m, a) => Math.min(m, a[0]), 1e9) || u > b.q.reduce((m, a) => Math.max(m, a[0]), -1e9)) return null;
		const d = Math.abs(v - b.v),
			[l, h] = s,
			m = (l + h) / 2,
			far = dir > 0 ? h : l;
		if (d > b.half([u, m])) return null;
		const flat = b.half([u, far]);
		if (d <= flat) return dir > 0 ? far + b.crown(u) * (1 - d / flat) : far;
		let x = m,
			y = far;
		for (let i = 0; i < 12; i++) {
			const z = (x + y) / 2;
			if (b.half([u, z]) >= d) x = z;
			else y = z;
		}
		return x;
	};
	// Height of the skin above (dir 1) or below (dir -1) a point; null where there is nothing.
	const surf = (u, v, dir) => {
		let r = null;
		const put = (z) => {
			if (r === null || (z - r) * dir > 0) r = z;
		};
		for (const b of bodies)
			if (u >= b.a && u <= b.b) {
				const s = b.sec(u),
					k = (v - b.ax) / s.w;
				if (Math.abs(k) < 1) put(s.z + dir * b.lift(k, s));
			}
		for (const p of plates) if (p.s * v >= 0 && inside(p.q, u, p.s * v)) put(p.z(u, p.s * v) + dir * p.half([u, p.s * v]));
		for (const b of slabs) {
			const z = slabTop(b, u, v, dir);
			if (z !== null) put(z);
		}
		return r;
	};
	const middle = (u, v) => {
		const a = surf(u, v, 1);
		return a === null ? null : (a + surf(u, v, -1)) / 2;
	};
	// Lay a line of [u, v] points on the skin.
	const lay = (pts, dir, o) => {
		let run = [];
		const end = () => {
			if (run.length > 1) line(run, o);
			run = [];
		};
		pts.forEach((p, i) => {
			const q = pts[Math.max(0, i - 1)],
				m = Math.max(1, Math.ceil(Math.hypot(p[0] - q[0], p[1] - q[1]) / 1.6));
			for (let j = i ? 1 : m; j <= m; j++) {
				const u = q[0] + ((p[0] - q[0]) * j) / m,
					v = q[1] + ((p[1] - q[1]) * j) / m,
					z = surf(u, v, dir);
				if (z === null || (run.length && Math.abs(z + dir * 0.12 - run.at(-1)[2]) > 2.5)) end();
				if (z !== null) run.push([v, u, z + dir * 0.12]);
			}
		});
		end();
	};
	const loop = (q) => [...q, q[0]],
		oval = (u, v, a, b, n = 20) => Array.from({ length: n }, (_, i) => [u + a * Math.cos((i * 2 * Math.PI) / n), v + b * Math.sin((i * 2 * Math.PI) / n)]);

	// Wing details on both faces, at a fraction of the chord: leading edge, flap, ribs.
	function wing(s, q, z, half) {
		const vs = q.map((p) => p[1]),
			lo = Math.min(...vs),
			hi = Math.max(...vs);
		if (hi - lo < 7) return;
		const chord = (v) => {
			const x = [];
			q.forEach((a, i) => {
				const b = q[(i + 1) % q.length];
				if (a[1] > v !== b[1] > v) x.push(a[0] + ((b[0] - a[0]) * (v - a[1])) / (b[1] - a[1]));
			});
			return x.length === 2 && Math.abs(x[1] - x[0]) > 3.5 ? [Math.min(...x), Math.max(...x)] : null;
		};
		for (const d of [1, -1]) {
			const pt = (t, f) => {
				const v = lo + (hi - lo) * t,
					c = chord(v);
				if (!c) return null;
				const u = c[0] + (c[1] - c[0]) * f;
				return [s * v, u, z(u, v) + d * (half([u, v]) + 0.12)];
			};
			const run = (f, t0, t1, o) => {
					let r = [];
					for (let i = 0; i <= 8; i++) {
						const p = pt(t0 + ((t1 - t0) * i) / 8, f);
						if (p) r.push(p);
						else {
							if (r.length > 2) line(r, o);
							r = [];
						}
					}
					if (r.length > 2) line(r, o);
				},
				bar = (t, a, b, o) => {
					const x = pt(t, a),
						y = pt(t, b);
					if (x) line([x, y], o);
				};
			run(0.16, 0.08, 0.92, { al: 0.32 });
			run(0.76, 0.2, 0.8);
			for (const t of [0.2, 0.5, 0.8]) bar(t, 0.76, 0.92);
			if (hi - lo > 14) for (const t of [0.35, 0.65]) bar(t, 0.16, 0.76, { al: 0.32 });
		}
	}

	const dome = (c, r, h, o = {}) =>
		skin(
			[1, 0.92, 0.7, 0.4, 0.02].map((k) =>
				Array.from({ length: 18 }, (_, i) => {
					const t = (i * Math.PI) / 9;
					return [c[0] + r * k * Math.cos(t), c[1] + r * k * Math.sin(t), c[2] + h * Math.sqrt(1 - k * k)];
				}),
			),
			{ open: 0, from: [c[0], c[1], c[2] - (o.flip ? -9 : 9)], ...o },
		);
	const tube = (pts, o) =>
		skin(
			pts.map(([u, v, z, r]) =>
				Array.from({ length: 10 }, (_, i) => {
					const t = (i * Math.PI) / 5;
					return [v + r * Math.cos(t), u, z + r * Math.sin(t)];
				}),
			),
			o,
		);
	const round3 = (v, u, z, r) =>
		Array.from({ length: 21 }, (_, i) => {
			const t = (i * Math.PI) / 10;
			return [v + r * Math.cos(t), u + r * Math.sin(t), z];
		});
	for (const { side, k, n, opt, own } of solids) {
		force = own ?? (k === "O" ? 0 : null);
		letter = k;
		const q = n[0];
		if (k === "C") {
			const [a, b, w, v = 0] = q,
				d = b - a,
				X = soften(
					[
						[a, -0.28 * w],
						[a, 0.28 * w],
						[a + 0.22 * d, 0.72 * w],
						[a + 0.55 * d, w],
						[a + 0.88 * d, 0.72 * w],
						[b, 0.45 * w],
						[b, -0.45 * w],
						[a + 0.88 * d, -0.72 * w],
						[a + 0.55 * d, -w],
						[a + 0.22 * d, -0.72 * w],
					],
					3 + round * 4,
				);
			for (const s of sides({ side }, v)) {
				const m = [a + d * 0.52, s * v],
					base = middle(m[0], m[1]) ?? 0,
					put = (u, x, k) => [x, u, (surf(u, x, 1) ?? base) + 0.12 + w * 0.2 * (1 - k * k)],
					rows = [1, 0.8, 0.5, 0.02].map((k) => X.map(([u, x]) => put(m[0] + (u - m[0]) * k, s * v + x * k, k)));
				skin(rows, { gold: 1, tone: 1.2, outline: false, from: [m[1], m[0], -60] });
				line(loop(rows[0]), { rim: 1, gold: 1, al: 1, w: 1.2 });
				if (d < 7) continue;
				const bar = (t, x) =>
					line(
						[-1, -0.5, 0, 0.5, 1].map((e) => {
							const p = put(a + t * d - (1 - e * e) * 0.05 * d, s * v + e * x * w, Math.abs(e) * 0.9);
							p[2] += 0.1;
							return p;
						}),
						{ gold: 1 },
					);
				bar(0.36, 0.84);
				bar(0.7, 0.86);
				line(
					[0.31, 0.5, 0.75, 0.97].map((t) => {
						const p = put(a + t * d, s * v, Math.abs(t - 0.52) * 1.9);
						p[2] += 0.1;
						return p;
					}),
					{ gold: 1 },
				);
			}
		} else if (k === "T") {
			const [u, v, r] = q;
			for (const s of sides({ side }, v)) {
				const top = surf(u, s * v, 1),
					z = top ?? 0;
				if (r > 0.5) {
					dome([s * v, u, z - 0.1], r, r * 0.8, { gold: 1 });
					if (top === null) dome([s * v, u, z], r, -r * 0.8, { gold: 1, flip: 1 });
				}
				line(round3(s * v, u, z + 0.15, r * 1.3), { al: 0.6 });
				for (const b of [-0.35, 0.35])
					tube(
						[
							[u - r * 2, s * v + b * r, z + r * 0.5, Math.max(0.18, r * 0.1)],
							[u, s * v + b * r, z + r * 0.4, Math.max(0.18, r * 0.1)],
						],
						{ gold: 1 },
					);
			}
		} else if (k === "O") {
			const [u, v, r] = q;
			for (const s of sides({ side }, v)) {
				const top = surf(u, s * v, 1),
					lo = top === null ? -r * 1.1 : top - 1,
					hi = top === null ? r : top + Math.min(1.2, r * 0.3),
					R = (z, g) =>
						Array.from({ length: 20 }, (_, i) => {
							const t = (i * Math.PI) / 10;
							return [s * v + g * Math.cos(t), u + g * Math.sin(t), z];
						});
				skin([R(lo, 0.02), R(lo, r * 0.85), R(lo + 0.3, r), R(hi - 0.25, r), R(hi, r * 0.85), R(hi, 0.02)], { open: 0, from: [s * v, u, (lo + hi) / 2] });
				line(round3(s * v, u, hi + 0.05, r * 0.88), { rim: 1, al: 0.8, w: 1 });
				if (r > 1.4) line(round3(s * v, u, hi + 0.1, r * 0.5));
				if (top === null) line(round3(s * v, u, lo - 0.1, r * 0.5));
			}
		}
		// Pylon between two points [u, v, z]: a flat strut, "c" long, that holds a part to the hull.
		else if (k === "S") {
			const [[u1, v1, z1], [u2, v2, z2], [c]] = n;
			for (const s of sides({ side })) {
				const A = [s * v1, u1, z1],
					B = [s * v2, u2, z2],
					d = unit(sub(B, A)),
					f = unit(
						sub(
							[0, 1, 0],
							d.map((x) => x * d[1]),
						),
					),
					w = cross(d, f);
				skin(
					[
						[A, -0.8],
						[B, 0.8],
					].map(([p, e]) =>
						Array.from({ length: 12 }, (_, i) => {
							const t = (i * Math.PI) / 6;
							return [0, 1, 2].map((j) => p[j] + d[j] * e + f[j] * c * Math.cos(t) + w[j] * Math.min(0.9, c * 0.5) * Math.sin(t));
						}),
					),
					{},
				);
			}
		} else if (k === "I") {
			// Flat pane, given by its corners [u, v, z]: I1 a window, I0 a sheet of the hull. Off the axis, one on each side.
			for (const s of n.some((p) => p[1] > 0) && n.every((p) => p[1] >= 0) ? sides({ side }) : [1]) {
				const p = n.map(([u, v, z]) => [s * v, u, z]),
					gold = opt === "1" ? 1 : 0,
					mid = [0, 1, 2].map((j) => p.reduce((t, a) => t + a[j], 0) / p.length);
				let m = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
				if (dot(m, [mid[0], -1.5, 0.5]) < 0) m = m.map((x) => -x);
				for (let i = 1; i + 1 < p.length; i++) face([p[0], p[i], p[i + 1]], [m, m, m], { gold });
				line(
					loop(p).map((a) => a.map((x, j) => x + m[j] * 0.06)),
					{ rim: 1, gold, al: 0.9, w: 1 },
				);
			}
		} else if (k === "J" || k === "U") {
			const [r1, r2] = opt.split(",").map(Number),
				gold = k === "J" ? 1 : 0;
			for (const s of side || n[0][1] || n[1][1] ? sides({ side }) : [1]) {
				const A = [s * n[0][1], n[0][0], n[0][2]],
					B = [s * n[1][1], n[1][0], n[1][2]],
					d = unit(sub(B, A)),
					f = unit(cross(d, Math.abs(d[2]) > 0.8 ? [0, 1, 0] : [0, 0, 1])),
					w = cross(d, f),
					N = r1 > 3 ? 20 : 12,
					R = (p, r) =>
						Array.from({ length: N }, (_, i) => {
							const t = (i * 2 * Math.PI) / N;
							return [0, 1, 2].map((j) => p[j] + r * (f[j] * Math.cos(t) + w[j] * Math.sin(t)));
						}),
					m = [0, 1, 2].map((j) => (A[j] + B[j]) / 2);
				skin([R(A, 0.02), R(A, r1), R(B, r2), R(B, 0.02)], { gold, from: m });
				for (const [p, r] of [
					[A, r1],
					[B, r2],
				])
					if (r > 1.2) {
						const l = R(p, r);
						line([...l, l[0]], { rim: 1, gold, al: 0.8, w: 1 });
					}
			}
		}
		// Wheels: the tyre is solid, the spokes and treads are drawn by the engine because they turn.
		else if (k === "K") {
			const [v0, w] = opt.split(",").map(Number);
			for (const s of sides({ side }, v0))
				for (const [u, z, r] of n) {
					const y = s * v0,
						R = (x, g) =>
							Array.from({ length: 28 }, (_, i) => {
								const t = (i * Math.PI) / 14;
								return [y + x, u + g * Math.cos(t), z + g * Math.sin(t)];
							}),
						b = Math.min(w * 0.62, r * 0.3);
					skin(
						[
							R(-w * 0.8, 0.02),
							R(-w * 0.8, r * 0.58),
							R(-w, r * 0.66),
							...[0, 0.35, 0.65, 0.9, 1].map((t) => R(-w + b * (1 - Math.sqrt(1 - t * t)), r - b + b * t)),
							...[1, 0.9, 0.65, 0.35, 0].map((t) => R(w - b * (1 - Math.sqrt(1 - t * t)), r - b + b * t)),
							R(w, r * 0.66),
							R(w * 0.8, r * 0.58),
							R(w * 0.8, 0.02),
						],
						{ from: [y, u, z], tone: 0.75 },
					);
					for (const d of [-1, 1]) {
						for (const [x, g, al] of [
							[w, r * 0.66, 0.8],
							[w * 0.8, r * 0.18, 0.7],
						]) {
							const l = R(d * (x + 0.08), g);
							line([...l, l[0]], { al, w: 0.9 });
						}
					}
					wheels.push({ at: [y, u, z], r, w });
				}
		}
		// Mudguards: a curved band over a wheel, from one angle to another (degrees, 0 = rear, 90 = up).
		else if (k === "M") {
			const [v0, w] = opt.split(",").map(Number);
			for (const s of sides({ side }, v0))
				for (let i = 0; i + 1 < n.length; i += 2) {
					const [u, z, r] = n[i],
						[g0, g1] = n[i + 1],
						N = 14,
						y = s * v0,
						sec = [
							[-w, -1.4],
							[-w, -0.5],
							[-w * 0.75, 0.35],
							[0, 0.7],
							[w * 0.75, 0.35],
							[w, -0.5],
							[w, -1.4],
							[w * 0.8, -0.7],
							[0, -0.1],
							[-w * 0.8, -0.7],
						],
						rows = Array.from({ length: N + 1 }, (_, j) => {
							const t = ((g0 + ((g1 - g0) * j) / N) * Math.PI) / 180;
							return sec.map(([x, d]) => [y + x, u + (r + d) * Math.cos(t), z + (r + d) * Math.sin(t)]);
						});
					skin(rows, {});
					for (const x of [1, 5])
						line(
							rows.map((a) => a[x]),
							{ al: 0.55 },
						);
				}
		}
		// Glass: a flat pane anywhere, a side window laid on the slab under it, or a windscreen laid on the top.
		else if (k === "N") {
			const P = n.map(([u, v, z]) => [v, u, z]);
			let m = unit(cross(sub(P[1], P[0]), sub(P[2], P[0])));
			for (const g of [m, m.map((x) => -x)]) for (let i = 1; i + 1 < P.length; i++) face([P[0], P[i], P[i + 1]], [g, g, g], { gold: 1 });
			line([...P, P[0]], { rim: 1, gold: 1, al: 1, w: 1.1 });
		} else if (k === "Y") {
			const g = [0, 1].map((j) => n.reduce((t, a) => t + a[j], 0) / n.length),
				on = slabs.filter((b) => inside(b.q, g[0], g[1])).sort((a, b) => b.v + b.half(g) - a.v - a.half(g))[0];
			if (on) {
				const Q = soften(n, 0.8 + round),
					T = ears(Q),
					mid = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
				for (const s of [1, -1]) {
					const put = (a) => [s * (Math.abs(on.v) + on.half(a) + 0.22), ...a],
						cut = (a, b, c, d) => {
							if (!d) {
								const t = [a, b, c].map(put);
								let m = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])));
								if (m[0] * s < 0) m = m.map((x) => -x);
								face(t, [m, m, m], { gold: 1 });
								return;
							}
							const x = mid(a, b),
								y = mid(b, c),
								z = mid(c, a);
							cut(a, x, z, d - 1);
							cut(x, b, y, d - 1);
							cut(z, y, c, d - 1);
							cut(x, y, z, d - 1);
						};
					const rim = loop(Q).flatMap((a, i, l) =>
						i ? [0.25, 0.5, 0.75, 1].map((t) => put([l[i - 1][0] + (a[0] - l[i - 1][0]) * t, l[i - 1][1] + (a[1] - l[i - 1][1]) * t])) : [put(a)],
					);
					if (opt === "0") {
						line(rim, { al: 0.7 });
						continue;
					}
					for (const t of T) cut(...t.map((i) => Q[i]), 2);
					line(rim, { rim: 1, gold: 1, al: 0.9, w: 1 });
				}
			}
		} else if (k === "V") {
			const [a, b, w0, w1] = q,
				N = 14,
				rows = Array.from({ length: N + 1 }, (_, i) => {
					const u = a + ((b - a) * i) / N;
					let w = w0 + ((w1 - w0) * i) / N;
					while (w > 0.5 && surf(u, w, 1) === null) w -= 0.4;
					const top = surf(u, 0, 1) ?? 0;
					while (w > 0.5 && top - (surf(u, w, 1) ?? -99) > 5) w -= 0.4;
					return Array.from({ length: 13 }, (_, j) => {
						const x = (j / 6 - 1) * w;
						return [x, u, (surf(u, x, 1) ?? top) + 0.25];
					});
				});
			skin(rows, { open: 1, gold: 1, outline: false, from: [0, (a + b) / 2, -99] });
			line([...rows.map((r) => r[0]), ...rows.at(-1), ...rows.map((r) => r[12]).reverse(), ...[...rows[0]].reverse()], { rim: 1, gold: 1, al: 1, w: 1.1 });
			line(
				rows.map((r) => r[6]),
				{ gold: 1 },
			);
		} else if (k === "G") {
			const [a, b, v] = q;
			for (const s of sides({ side }, v)) {
				let w = b;
				while (w < b + 16 && surf(w, s * v * 0.97, 1) === null) w++;
				const top = surf(w, s * v * 0.97, 1) ?? 0,
					low = surf(w, s * v * 0.97, -1) ?? 0,
					m = a + (b - a) * 0.55;
				for (const z of top - low > 8 ? [top - 1, low + 1] : [(top + low) / 2]) {
					tube(
						[
							[a, s * v, z, 0.28],
							[m, s * v, z, 0.28],
						],
						{ gold: 1 },
					);
					tube(
						[
							[m, s * v, z, 0.6],
							[Math.min(w + 1, b + 16), s * v, z, 0.6],
						],
						{ gold: 1 },
					);
				}
			}
		} else if (k === "L")
			for (const s of sides({ side }))
				lay(
					n.map(([u, v]) => [u, s * v]),
					1,
					{},
				);
		else if (k === "P") {
			const r = soften(n, 1.5 + round * 4);
			for (const s of sides({ side }))
				lay(
					loop(r).map(([u, v]) => [u, s * v]),
					1,
					{},
				);
		} else if (k === "E") {
			const [u, v, r, len, z0] = q;
			for (const s of sides({ side }, v)) {
				const hit = bodies.filter((b) => Math.abs(b.ax - s * v) < 3.2 && Math.abs(b.b - u) < 5 && (v > 4 || !b.main)),
					zs = z0 !== undefined ? [z0] : hit.length ? hit.map((b) => b.sec(b.b - 0.5).z) : [middle(u - 2, s * v) ?? middle(u - 5, s * v * 0.9) ?? 0];
				for (const z of new Set(zs)) {
					const R = Math.min(r, 5);
					tube(
						[
							[u - 2, s * v, z, R * 0.62],
							[u - 1.2, s * v, z, R * 0.82],
							[u + 0.4, s * v, z, R * 0.7],
						],
						{},
					);
					line(
						round3(0, 0, 0, 1).map(([c, d]) => [s * v + c * R * 0.71, u + 0.42, z + d * R * 0.71]),
						{ rim: 1, al: 0.9, w: 1 },
					);
					plumes.push({ at: [s * v, u + 0.4, z], r, len });
				}
			}
		}
	}

	// What follows belongs to the ship, whatever the last part was.
	force = null;
	letter = "";
	// Underside: keel, cargo door, landing gear doors and small thrusters, sized from the body.
	const under = bodies.filter((b) => b.main).length ? bodies.filter((b) => b.main) : bodies.filter((b) => b.big === Math.max(...bodies.map((x) => x.big))).slice(0, 1);
	under.slice(0, 1).forEach((b) => {
		const L = b.b - b.a,
			U = (t) => b.a + L * t,
			w = (t) => b.sec(U(t)).w,
			box = (t0, t1, v0, v1, o) =>
				lay(
					loop(
						soften(
							[
								[U(t0), v0],
								[U(t0), v1],
								[U(t1), v1],
								[U(t1), v0],
							],
							1 + round * 2,
						),
					),
					-1,
					o,
				);
		const m = Math.min(w(0.32), w(0.56));
		if (m > 1.5) {
			const k = m * 0.42;
			box(0.32, 0.56, b.ax - k, b.ax + k);
			lay(
				[
					[U(0.32), b.ax],
					[U(0.56), b.ax],
				],
				-1,
				{ al: 0.4 },
			);
			for (const t of [0.38, 0.44, 0.5])
				lay(
					[
						[U(t), b.ax - k],
						[U(t), b.ax + k],
					],
					-1,
					{ al: 0.32 },
				);
		}
		const g = w(0.16) * 0.32;
		if (g > 0.5) {
			box(0.12, 0.21, b.ax - g, b.ax + g);
			lay(
				[
					[U(0.12), b.ax],
					[U(0.21), b.ax],
				],
				-1,
				{ al: 0.5 },
			);
		}
		const e = Math.min(w(0.64), w(0.76));
		if (e > 1.5)
			for (const s of [1, -1]) {
				box(0.64, 0.76, b.ax + s * e * 0.34, b.ax + s * e * 0.74);
				lay(
					[
						[U(0.7), b.ax + s * e * 0.34],
						[U(0.7), b.ax + s * e * 0.74],
					],
					-1,
					{ al: 0.5 },
				);
			}
		if (e > 1.5) box(0.82, 0.93, b.ax - w(0.88) * 0.4, b.ax + w(0.88) * 0.4);
		for (const t of [0.26, 0.6])
			for (const s of [1, -1]) {
				const r = Math.min(1.5, w(t) * 0.13),
					v = b.ax + s * w(t) * 0.68;
				if (r < 0.45) continue;
				for (const d of [1, 0.55]) lay(loop(oval(U(t), v, r * d, r * d)), -1, { al: d < 1 ? 0.45 : 0.8 });
			}
	});
	// Vehicles: chassis panels under the first slab.
	if (slabs.length && !bodies.length) {
		const b = slabs[0],
			us = b.q.map((a) => a[0]),
			a = Math.min(...us),
			L = Math.max(...us) - a,
			w = b.w * 0.5;
		for (const [t0, t1] of [
			[0.2, 0.42],
			[0.46, 0.68],
			[0.72, 0.9],
		])
			lay(
				loop(
					soften(
						[
							[a + L * t0, -w],
							[a + L * t0, w],
							[a + L * t1, w],
							[a + L * t1, -w],
						],
						1.4,
					),
				),
				-1,
				{ al: 0.5 },
			);
	}
	// Nacelles: an oval cowling on both faces.
	for (const b of bodies)
		if (b.engine && b.big > 3)
			for (const d of [1, -1]) lay(loop(oval(b.a + (b.b - b.a) * 0.45, b.ax, (b.b - b.a) * 0.25, b.sec(b.a + (b.b - b.a) * 0.45).w * 0.5)), d, {});

	// Fit every ship in the same ring, nose up (y), centred on its middle; very tall ships are drawn a little smaller.
	// Landing gear: each piece is kept apart (2, 3…), with the joint it turns around. It does not count in the size of the ship.
	const rod = (A, B, r1, r2) => {
		const d = unit(sub(B, A)),
			f = unit(cross(d, Math.abs(d[2]) > 0.8 ? [0, 1, 0] : [0, 0, 1])),
			w = cross(d, f),
			R = (p, r) =>
				Array.from({ length: 12 }, (_, i) => {
					const t = (i * Math.PI) / 6;
					return [0, 1, 2].map((j) => p[j] + r * (f[j] * Math.cos(t) + w[j] * Math.sin(t)));
				});
		skin([R(A, 0.02), R(A, r1), R(B, r2), R(B, 0.02)], { from: [0, 1, 2].map((j) => (A[j] + B[j]) / 2) });
		for (const [p, r] of [
			[A, r1],
			[B, r2],
		])
			line(loop(R(p, r)), { rim: 1, al: 0.6, w: 0.8 });
	};
	const gear = [];
	for (const [n, g] of (moves.gear ?? []).entries())
		for (const s of g.both ? [1, -1] : [1]) {
			force = 2 + gear.length;
			gilt = g.foot;
			gear.push({ n, s, on: g.on, from: g.from ?? 0, slide: [s * (g.slide?.[0] ?? 0), 0, g.slide?.[1] ?? 0], roll: !!g.both, turn: ((g.turn ?? 0) * s * Math.PI) / 180, at: [s * g.joint[1], g.joint[0], g.joint[2]] });
			for (const p of g.parts.split(";")) {
				const [, k, opt, rest] = p.trim().match(/^([VAR])(\S+)\s+(.*)$/),
					[a, b] = opt.split(",").map(Number),
					q = pairs(rest);
				if (k === "R") rod([s * q[0][1], q[0][0], q[0][2]], [s * q[1][1], q[1][0], q[1][2]], a, b);
				else for (const o of a ? [a, -a] : [0]) plate(q, k === "V" ? ([u, z], t) => [o + t, u, z] : ([v, z], t) => [s * v, g.joint[0] + o + t, z], () => b, 0.15);
			}
		}
	gilt = false;
	force = null;
	const fits = (i) => owner[(i / 33) | 0] < 2 || owner[(i / 33) | 0] >= WING;
	const mm = (j) => {
			let a = 1e9,
				b = -1e9;
			for (let i = j; i < used; i += 11) {
				if (!fits(i - j)) continue;
				a = Math.min(a, tri[i]);
				b = Math.max(b, tri[i]);
			}
			return (a + b) / 2;
		},
		c = [mm(0), mm(1), mm(2)];
	let flat = 0,
		full = 0;
	for (let i = 0; i < used; i += 11) {
		if (!fits(i)) continue;
		const h = (tri[i] - c[0]) ** 2 + (tri[i + 1] - c[1]) ** 2;
		flat = Math.max(flat, h);
		full = Math.max(full, h + (tri[i + 2] - c[2]) ** 2);
	}
	const f = Math.min(8.3 / Math.sqrt(flat), 9.6 / Math.sqrt(full)),
		fit = (p) => [(p[0] - c[0]) * f, (c[1] - p[1]) * f, (p[2] - c[2]) * f];
	const T = new Float32Array(tri.subarray(0, used)),
		pack = (ls) => {
			const A = new Float32Array(ls.length * 66);
			let i = 0;
			for (const l of ls) {
				const a = fit(l.a),
					b = fit(l.b);
				for (const [e, s] of QUAD) {
					A[i++] = a[0];
					A[i++] = a[1];
					A[i++] = a[2];
					A[i++] = b[0];
					A[i++] = b[1];
					A[i++] = b[2];
					A[i++] = e;
					A[i++] = s;
					A[i++] = l.al;
					A[i++] = l.gold;
					A[i++] = l.w;
				}
			}
			return A;
		};
	for (let i = 0; i < T.length; i += 11) {
		T[i] = (tri[i] - c[0]) * f;
		T[i + 1] = (c[1] - tri[i + 1]) * f;
		T[i + 2] = (tri[i + 2] - c[2]) * f;
		T[i + 4] = -T[i + 4];
		T[i + 7] = -T[i + 7];
	}
	const lettersOf = (g) => ({ kinds: letters.filter((_, i) => owner[i] === g), lineKinds: [rim, fineLines].map((l) => l.filter((e) => e.of === g).map((e) => e.letter)) });
	const pick = (g) => {
		if (!moves.gear && !moves.vtol && !moves.wings) return { ...lettersOf(g), tri: T, rim: pack(rim), fine: pack(fineLines), plumes: g ? [] : plumes.map(out) };
		const A = new Float32Array(owner.filter((o) => o === g).length * 33);
		let n = 0;
		owner.forEach((o, i) => {
			if (o === g) A.set(T.subarray(i * 33, i * 33 + 33), 33 * n++);
		});
		return { ...lettersOf(g), tri: A, rim: pack(rim.filter((l) => l.of === g)), fine: pack(fineLines.filter((l) => l.of === g)), plumes: plumes.filter((e) => (tilts(e.at) ? 1 : 0) === g).map(out) };
	};
	const out = (e) => ({ at: fit(e.at), r: e.r * f, len: e.len * f * 1.15 });
	return {
		...pick(0),
		// Tilting engines turn around `pivot`, pieces of the landing gear around `at`.
		vtol: moves.vtol ? { ...pick(1), pivot: fit([0, moves.vtol.pivot[0], moves.vtol.pivot[1]]) } : null,
		gear: gear.map((g, i) => ({ ...pick(2 + i), ...g, at: fit(g.at), slide: g.slide.map((x) => x * f), on: gear.findIndex((h) => h.n === g.on && (h.s === g.s || !h.roll)) })),
		// Folding wings: each turns around the line at `at`, along the ship (or across it: a canopy).
		wings: (moves.wings ?? []).map((g, i) => ({ ...pick(WING + 1 + i), turn: ((g.turn ?? 0) * Math.PI) / 180, open: ((g.open ?? 0) * Math.PI) / 180, from: g.from ?? 0, to: g.to ?? 1, by: g.by ?? "wings", across: !!g.across, at: fit(g.across ? [0, ...g.hinge] : [g.hinge[0], 0, g.hinge[1]]) })),
		wheels: wheels.map((e) => ({ at: fit(e.at), r: e.r * f, w: e.w * f })),
	};
}
