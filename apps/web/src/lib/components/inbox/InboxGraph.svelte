<script module lang="ts">
	/** Sky weeks being read now, shared by every Graph mounted, so none is asked for twice. */
	const reading = new Set<string>();
</script>

<script lang="ts">
	/**
	 * Your life as a field of points. Each project is a cluster of its
	 * moments from a four week window, sized by how many there are, and what
	 * is in no project sits as stars between the clusters, near the projects
	 * it shares a person or a place with. The things in your Inbox are marks
	 * inside their project, and the person each project is most often with
	 * stands beside it. The layout is in lib/inbox/life, the drawing in
	 * lib/inbox/life-render.
	 *
	 * Hover a project's name for its weeks; choose it and the field flies to
	 * it and a panel shows what is open in it. The time bar moves the window
	 * through the last twelve weeks, and Play walks it from the start.
	 *
	 * What happened since you last marked the field seen twinkles, and the
	 * top of the field says how many. That count opens a digest of what is
	 * new by project, with Mark all as seen. The mark is kept on your server
	 * (`ui_preferences.inbox_seen_at`), so it follows you between devices.
	 *
	 * 3D tips the field back so height is time; it turns slowly on its own,
	 * dragging turns it, and W, A, S, D, Space and Shift fly. Share shows the
	 * field as a titled picture, with people's names hidden at first, to copy
	 * or save as an image.
	 *
	 * The sky weeks are kept in calendarState, so the Calendar and the Graph
	 * read each week once between them.
	 */
	import { onMount } from 'svelte';
	import { Button, TextAction } from '$lib';
	import Segmented from '$lib/components/Segmented.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import { getAssistantProfile, getSkyWeek, updateUiPreferences, type ProjectSummary, type SkyWeek } from '$lib/api/client';
	import { weekMonday } from '$lib/components/chat/sky';
	import { calendarState as saved } from '$lib/inbox/calendar-state.svelte';
	import { inboxPoints, skyPoints, skyProjects } from '$lib/inbox/graph';
	import { FIELD_H, FIELD_W, WEEKS, WINDOW, digest, inWindow, layoutLife, newSince, pointMs, sinceWords, trend, weekOf, type LifeProject } from '$lib/inbox/life';
	import { LifeRenderer, rgbOf, type DrawDot } from '$lib/inbox/life-render';
	import { NO_PROJECT, type InboxItem } from '$lib/inbox/items';
	import { isDarkTheme, projectColor } from '$lib/sidebar/pin-colors';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { fromIsoDay, isoDay } from '$lib/tasks/due';
	import { subjectName } from '$lib/tasks/homes';

	let {
		items,
		picked = null,
		onPick,
		projectOf,
		projects,
		onOpen,
		onProject,
		onFocus,
		onNew,
		newOnField = false,
		dockInset = 0,
		openRows = false,
	}: {
		items: InboxItem[];
		picked?: string | null;
		onPick: (key: string) => void;
		projectOf: (it: InboxItem) => ProjectSummary | null;
		/** The active projects, in the owner's order. */
		projects: ProjectSummary[];
		/** Open an Inbox thing on its own. */
		onOpen?: (key: string) => void;
		/** Open a project's page. Without it the panel has no Open project button. */
		onProject?: (id: string) => void;
		/** The project the field is on, or null, so the page can show only its things. */
		onFocus?: (id: string | null) => void;
		/** Start a new task, from the empty field. */
		onNew?: () => void;
		/** Put New on the field. The Inbox does this when it hides its own bar. */
		newOnField?: boolean;
		/** Room the page's own task box takes at the bottom, in px. The time bar sits above it. */
		dockInset?: number;
		/** A click on a task in the project's panel opens it. Set where no side shows what you chose. */
		openRows?: boolean;
	} = $props();

	// ── the weeks of your record ───────────────────────────────────────────
	/** The week you are in is read again after this long, in ms. */
	const REFRESH_MS = 5 * 60_000;
	/** How many weeks are read at once. */
	const AT_ONCE = 4;
	const thisMonday = weekMonday(isoDay(new Date()));
	/** The time bar's Mondays, newest first. */
	const mondays = Array.from({ length: WEEKS }, (_, i) => {
		const d = fromIsoDay(thisMonday);
		d.setDate(d.getDate() - 7 * i);
		return isoDay(d);
	});
	const start = fromIsoDay(mondays[WEEKS - 1]).getTime();

	onMount(() => {
		let alive = true;
		const want = mondays.filter((m) => {
			const w = saved.weeks[m];
			return !w || w === 'error' || (m === thisMonday && Date.now() - (saved.readAt[m] ?? 0) > REFRESH_MS);
		});
		let next = 0;
		let running = 0;
		const pump = () => {
			while (alive && running < AT_ONCE && next < want.length) {
				const m = want[next++];
				if (reading.has(m)) continue;
				reading.add(m);
				running++;
				getSkyWeek(m)
					.then(
						(w) => {
							saved.weeks[m] = w;
							saved.readAt[m] = Date.now();
						},
						(e) => {
							console.error('[InboxGraph] week failed:', m, e);
							// A week read before stays; the field draws what loaded.
							if (!(m in saved.weeks) || saved.weeks[m] === 'error') saved.weeks[m] = 'error';
						},
					)
					.finally(() => {
						reading.delete(m);
						running--;
						pump();
					});
			}
		};
		pump();
		return () => {
			alive = false;
		};
	});

	const weeks = $derived(mondays.map((m) => saved.weeks[m]).filter((w): w is SkyWeek => !!w && w !== 'error'));
	const loading = $derived(mondays.some((m) => !(m in saved.weeks)));

	// ── projects and their colors ───────────────────────────────────────────
	const projectIdOf = (it: InboxItem) => projectOf(it)?.id ?? null;
	/** Every project a point may be in: the active ones in your order, then any other an Inbox thing or a moment names. */
	const known = $derived.by(() => {
		const out = new Map<string, LifeProject>();
		const add = (p: ProjectSummary, active = false) => {
			if (!out.has(p.id)) out.set(p.id, { id: p.id, name: p.name || 'Untitled project', color: projectColor(p), active });
		};
		projects.forEach((p) => add(p, true));
		for (const it of items) {
			const p = projectOf(it);
			if (p) add(p);
		}
		const stored = new Map([...projectStore.projects, ...projectStore.archived].map((p) => [p.id, p]));
		for (const t of skyProjects(weeks)) {
			const p = stored.get(t.id);
			if (p) add(p);
			else if (!out.has(t.id)) out.set(t.id, { id: t.id, name: t.name, color: projectColor({ id: t.id }) });
		}
		return out;
	});

	// ── the layout ─────────────────────────────────────────────────────────
	let week = $state(WEEKS - 1);
	const points = $derived(skyPoints(weeks));
	const marksIn = $derived(inboxPoints(items, projectIdOf, subjectName));
	const life = $derived(layoutLife({ points, items: marksIn, projects: [...known.values()], start, week }));
	const clusterOf = $derived(new Map(life.clusters.map((c) => [c.id, c])));
	const weekOfPoint = $derived(points.map((p) => weekOf(p, start)));
	const nothing = $derived(items.length === 0 && !loading && life.clusters.length === 0 && life.unfiled === 0);

	const dayName = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
	const weekStart = (k: number) => start + k * 7 * 86_400_000;
	const windowLabel = $derived(week === WEEKS - 1 ? `Last ${WINDOW} weeks` : `${dayName(weekStart(week - WINDOW + 1))} to ${dayName(weekStart(week) + 6 * 86_400_000)}`);

	// ── new since you last looked ──────────────────────────────────────────
	/** When you last marked the field seen, in ms; undefined until read. */
	let seenAt = $state<number | null | undefined>(undefined);
	onMount(() => {
		getAssistantProfile<{ ui_preferences?: Record<string, unknown> }>()
			.then((p) => {
				const v = p?.ui_preferences?.inbox_seen_at;
				const t = typeof v === 'string' ? Date.parse(v) : NaN;
				if (Number.isFinite(t)) {
					seenAt = t;
					return;
				}
				// The first visit sets the mark, so nothing counts as new yet.
				markSeen();
			})
			.catch((e) => {
				console.error('[InboxGraph] reading when you last looked failed:', e);
				seenAt = null;
			});
	});
	function markSeen() {
		const now = Date.now();
		seenAt = now;
		newOnly = false;
		updateUiPreferences({ inbox_seen_at: new Date(now).toISOString() }).catch((e) => console.error('[InboxGraph] saving when you last looked failed:', e));
	}
	/** New points by index. Only the window that ends this week shows them. */
	const fresh = $derived(week === WEEKS - 1 && seenAt ? newSince(points, seenAt) : new Set<number>());
	let newOnly = $state(false);
	$effect(() => {
		if (newOnly && fresh.size === 0) newOnly = false;
	});
	const freshProjects = $derived(new Set([...fresh].map((i) => points[i].project)));
	const news = $derived(newOnly ? digest(points, fresh) : []);
	function toggleNew() {
		if (!fresh.size) return;
		newOnly = !newOnly;
		if (newOnly) {
			open = null;
			zoom = 1;
			panX = 0;
			panY = 0;
		}
	}

	// ── 3D and Share ───────────────────────────────────────────────────────
	let is3d = $state(false);
	let share = $state(false);
	/** In Share, people's names are hidden until you show them. */
	let hideNames = $state(true);
	const namesHidden = $derived(share && hideNames);
	/** How far the field sits lower in 3D, so its top is not lost to the tilt, in px. */
	const LIFT_3D = 120;
	/** The tallest a point stands in 3D, for this week. */
	const HEIGHT = 190;
	/** A point's height in 3D: its time across the twelve weeks. */
	function heightOf(i: number) {
		const t = pointMs(points[i]);
		if (t == null) return 0;
		return Math.max(0, Math.min(HEIGHT, ((t - start) / (WEEKS * 7 * 86_400_000)) * HEIGHT));
	}
	const AXIS = [
		{ t: 'Time', z: HEIGHT + 34, acc: true },
		{ t: 'Today', z: HEIGHT + 2, acc: false },
		{ t: new Date(start).toLocaleDateString(undefined, { month: 'short', day: 'numeric' }), z: 8, acc: false },
	];
	function setDim(v: '2d' | '3d') {
		is3d = v === '3d';
		hover = null;
		hoverC = null;
		if (is3d) {
			open = null;
			newOnly = false;
		}
	}
	function toggleShare() {
		share = !share;
		hover = null;
		hoverC = null;
		if (share) {
			open = null;
			newOnly = false;
			hideNames = true;
		}
	}

	const DIMS = [
		{ value: '2d', label: '2D' },
		{ value: '3d', label: '3D' },
	] as const;
	const shareSub = $derived.by(() => {
		const n = life.clusters.filter((c) => c.n > 0).length;
		const m = life.clusters.reduce((a, c) => a + c.n, 0) + life.unfiled;
		const k = life.people.length;
		const people = k ? ` · ${k} ${k === 1 ? 'person' : 'people'}` : '';
		return `${n} ${n === 1 ? 'project' : 'projects'}${people} · ${m.toLocaleString()} ${m === 1 ? 'moment' : 'moments'} in ${WINDOW} weeks`;
	});
	let copied = $state(false);
	let shareError = $state('');

	/**
	 * The field as a picture: its points from the renderer, then the names,
	 * the title and the mark drawn from where the page has them, so the
	 * picture is what you see.
	 */
	async function picture(): Promise<Blob> {
		const f = field;
		const shot = renderer?.snapshot();
		const g = f?.closest('.graph');
		if (!f || !shot || !g) throw new Error('the field is not drawn');
		const box = f.getBoundingClientRect();
		const ratio = shot.width / box.width;
		const height = box.height - BAR + 8;
		const out = document.createElement('canvas');
		out.width = shot.width;
		out.height = Math.round(height * ratio);
		const ctx = out.getContext('2d');
		if (!ctx) throw new Error('no 2D canvas');
		ctx.fillStyle = getComputedStyle(g).backgroundColor;
		ctx.fillRect(0, 0, out.width, out.height);
		ctx.drawImage(shot, 0, 0);
		ctx.scale(ratio, ratio);
		const rel = (el: Element) => {
			const r = el.getBoundingClientRect();
			return { x: r.left - box.left, y: r.top - box.top, w: r.width, h: r.height };
		};
		const text = (el: Element, x: number) => {
			const cs = getComputedStyle(el);
			const r = rel(el);
			// Built from its parts: WebKit can give the shorthand as an empty string.
			ctx.font = `${cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
			ctx.fillStyle = cs.color;
			ctx.textBaseline = 'middle';
			const t = [...el.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.textContent).join('').trim();
			if (t) ctx.fillText(t, x, r.y + r.h / 2);
		};
		for (const el of f.querySelectorAll('.lbl, .person')) {
			const cs = getComputedStyle(el);
			const r = rel(el);
			if (!r.w || r.y < 0 || r.y > height) continue;
			const op = parseFloat(cs.opacity);
			ctx.globalAlpha = Number.isFinite(op) ? op : 1;
			if (el.classList.contains('lbl')) {
				ctx.beginPath();
				ctx.roundRect(r.x, r.y, r.w, r.h, r.h / 2);
				ctx.fillStyle = cs.backgroundColor;
				ctx.fill();
				ctx.strokeStyle = cs.borderTopColor;
				ctx.stroke();
			}
			const mark = el.querySelector('.dot, .pring');
			if (mark) {
				const m = rel(mark);
				const ms = getComputedStyle(mark);
				ctx.beginPath();
				ctx.arc(m.x + m.w / 2, m.y + m.h / 2, m.w / 2 - (mark.classList.contains('pring') ? 0.75 : 0), 0, Math.PI * 2);
				if (mark.classList.contains('pring')) {
					ctx.lineWidth = 1.5;
					ctx.strokeStyle = ms.borderTopColor;
					ctx.stroke();
					ctx.lineWidth = 1;
				} else {
					ctx.fillStyle = ms.backgroundColor;
					ctx.fill();
				}
				text(el, m.x + m.w + 6);
			} else text(el, r.x);
		}
		ctx.globalAlpha = 1;
		const root = f.parentElement!;
		for (const el of root.querySelectorAll('.stitle .big, .stitle .sub')) text(el, rel(el).x);
		const th = root.querySelector('.smark .th');
		const sm = root.querySelector('.smark');
		if (th && sm) {
			text(th, rel(th).x);
			text(sm, rel(th).x + rel(th).w + 7);
		}
		return new Promise((resolve, reject) => out.toBlob((b) => (b ? resolve(b) : reject(new Error('the picture is empty'))), 'image/png'));
	}
	async function copyImage() {
		shareError = '';
		try {
			// The promise goes into the item at once, so the browser still counts it as your click.
			await navigator.clipboard.write([new ClipboardItem({ 'image/png': picture() })]);
			copied = true;
			setTimeout(() => (copied = false), 2000);
		} catch (e) {
			console.error('[InboxGraph] copying the picture failed:', e);
			shareError = "Your browser didn't allow copying the picture. Save it instead.";
		}
	}
	async function saveImage() {
		shareError = '';
		try {
			const url = URL.createObjectURL(await picture());
			const a = document.createElement('a');
			a.href = url;
			a.download = 'what-my-life-is-about.png';
			a.click();
			setTimeout(() => URL.revokeObjectURL(url), 1000);
		} catch (e) {
			console.error('[InboxGraph] saving the picture failed:', e);
			shareError = "The picture couldn't be made. Try again.";
		}
	}

	// ── what you are looking at ────────────────────────────────────────────
	/** The project shown in the panel. */
	let open = $state<string | null>(null);
	/** The project whose name the pointer is on. */
	let hoverC = $state<string | null>(null);
	type Hover = { t: 'dot' | 'mark' | 'person'; i: number };
	let hover = $state<Hover | null>(null);
	const lens = $derived(hoverC ?? open);
	/** Faded: another project is in view, or only what is new is shown and this has none. */
	const faded = (pid: string | null) => (lens !== null && pid !== lens) || (newOnly && !freshProjects.has(pid));
	$effect(() => {
		if (open && !clusterOf.has(open)) open = null;
	});
	$effect(() => onFocus?.(open));

	// ── the camera ─────────────────────────────────────────────────────────
	let w = $state(0);
	let h = $state(0);
	const wide = $derived(w >= 720);
	/** The field's room: the time bar takes the bottom. */
	const BAR = $derived(64 + dockInset);
	const fit = $derived(w && h ? Math.min(1.25, (w - 40) / FIELD_W, (h - BAR - 24) / FIELD_H) : 1);
	let zoom = $state(1);
	let panX = $state(0);
	let panY = $state(0);
	let dragging = $state(false);
	const scale = $derived(fit * zoom);
	const moved = $derived(zoom !== 1 || panX !== 0 || panY !== 0);

	function home() {
		renderer?.resetFlight();
		open = null;
		zoom = 1;
		panX = 0;
		panY = 0;
	}
	/** Fly to a project: centered in the room the panel leaves, at about a third of the field. */
	function openCluster(id: string) {
		const c = clusterOf.get(id);
		// The picture in Share is to look at; its names open nothing.
		if (!c || share) return;
		if (open === id) return home();
		// A project opens on the flat field.
		is3d = false;
		share = false;
		open = id;
		newOnly = false;
		hover = null;
		hoverC = null;
		zoom = Math.max(1.3, Math.min(2.6, 130 / c.r));
		panX = -(c.x - FIELD_W / 2) * fit * zoom - (wide ? 150 : 0);
		panY = -(c.y - FIELD_H / 2) * fit * zoom;
	}
	function zoomBy(f: number) {
		const nz = Math.max(0.6, Math.min(4, zoom * f));
		panX *= nz / zoom;
		panY *= nz / zoom;
		zoom = nz;
	}

	// ── the drawing ────────────────────────────────────────────────────────
	let field = $state<HTMLElement | null>(null);
	let canvas = $state<HTMLCanvasElement | null>(null);
	let overlay = $state<HTMLElement | null>(null);
	let turner = $state<HTMLElement | null>(null);
	let probe = $state<HTMLElement | null>(null);
	let renderer = $state.raw<LifeRenderer | null>(null);
	let noGl = $state(false);

	let dark = $state(isDarkTheme());
	$effect(() => {
		const read = () => (dark = isDarkTheme());
		window.addEventListener('themechange', read);
		return () => window.removeEventListener('themechange', read);
	});

	/** Each project's color and the stars' color as RGB, read through the page so `var()` resolves. */
	const rgb = $derived.by(() => {
		void dark;
		const out = new Map<string, [number, number, number]>();
		if (!probe) return { projects: out, star: [0.79, 0.8, 0.82] as [number, number, number], fresh: [0.75, 0.89, 0.93] as [number, number, number] };
		for (const p of known.values()) out.set(p.id, rgbOf(probe, p.color));
		return { projects: out, star: rgbOf(probe, dark ? 'var(--foreground)' : 'var(--foreground-muted)'), fresh: rgbOf(probe, 'var(--primary)') };
	});

	const drawn = $derived<DrawDot[]>(
		life.dots.map((d) => {
			const p = points[d.i];
			const pid = d.star ? null : p.project;
			const isNew = fresh.has(d.i);
			const col = isNew ? rgb.fresh : pid ? (rgb.projects.get(pid) ?? rgb.star) : rgb.star;
			const dim = lens !== null && pid !== lens;
			const alpha = !d.on ? 0 : newOnly ? (isNew ? 0.95 : 0.05) : dim ? (d.star ? 0.06 : 0.1) : isNew ? 0.85 : d.star ? 0.34 + d.j * 0.3 : 0.6;
			return { x: d.x, y: d.y, z: is3d ? heightOf(d.i) : 0, rgb: col, alpha, size: d.star ? 0.62 + d.j * 0.34 : 1, fresh: isNew };
		}),
	);

	$effect(() => {
		if (!canvas) return;
		const r = new LifeRenderer(canvas, overlay, turner, reducedMotion());
		if (!r.ok) {
			noGl = true;
			return;
		}
		renderer = r;
		return () => {
			r.destroy();
			renderer = null;
		};
	});
	$effect(() => renderer?.setDots(drawn));
	// In 3D the near edge comes toward you, so the field is drawn smaller to keep it, and the time axis, in view.
	$effect(() => renderer?.setCamera({ scale: scale * (is3d ? 0.78 : 1), panX, panY: panY - BAR / 2 + (is3d ? LIFT_3D : 0) }, dragging));
	$effect(() => renderer?.set3d(is3d));
	$effect(() => {
		void w;
		void h;
		renderer?.redraw();
	});
	$effect(() => renderer?.setReduced(reducedMotion()));

	// ── pointing ───────────────────────────────────────────────────────────
	/** The field's point under a screen point. */
	function at(e: PointerEvent | MouseEvent | WheelEvent): [number, number] {
		const b = field!.getBoundingClientRect();
		return [(e.clientX - b.left - b.width / 2 - panX) / scale + FIELD_W / 2, (e.clientY - b.top - b.height / 2 - (panY - BAR / 2)) / scale + FIELD_H / 2];
	}
	function nearest(x: number, y: number): Hover | null {
		let best = null as Hover | null;
		let bd = 11 / zoom;
		life.marks.forEach((m) => {
			const d = Math.hypot(m.x - x, m.y - y);
			if (d < bd) {
				bd = d;
				best = { t: 'mark', i: m.i };
			}
		});
		if (best) return best;
		bd = 6 / zoom;
		life.dots.forEach((p) => {
			if (!p.on) return;
			const d = Math.hypot(p.x - x, p.y - y);
			if (d < bd) {
				bd = d;
				best = { t: 'dot', i: p.i };
			}
		});
		return best;
	}

	let drag: { x: number; y: number; lx: number; ly: number; px: number; py: number; moved: boolean } | null = null;
	let justDragged = false;
	function down(e: PointerEvent) {
		if (e.button !== 0 || (e.target as Element).closest('button, a, .panel, .tip')) return;
		drag = { x: e.clientX, y: e.clientY, lx: e.clientX, ly: e.clientY, px: panX, py: panY, moved: false };
		field?.setPointerCapture(e.pointerId);
	}
	function move(e: PointerEvent) {
		if (drag) {
			const dx = e.clientX - drag.x;
			const dy = e.clientY - drag.y;
			if (!drag.moved && Math.hypot(dx, dy) > 4) drag.moved = true;
			if (drag.moved && is3d) {
				// In 3D a drag turns the field.
				renderer?.turn(e.clientX - drag.lx, e.clientY - drag.ly);
				drag.lx = e.clientX;
				drag.ly = e.clientY;
				return;
			}
			if (drag.moved) {
				dragging = true;
				hover = null;
				panX = drag.px + dx;
				panY = drag.py + dy;
				return;
			}
		}
		if (is3d || share) return;
		if (hover?.t === 'person' || (e.target as Element).closest('.panel, .tip, .lbl')) return;
		const n = nearest(...at(e));
		if (n?.t !== hover?.t || n?.i !== hover?.i) hover = n;
	}
	function up() {
		if (drag?.moved) justDragged = true;
		drag = null;
		dragging = false;
	}
	function leave() {
		renderer?.setArmed(false);
		if (!drag) hover = null;
	}
	function click(e: MouseEvent) {
		if (justDragged) {
			justDragged = false;
			return;
		}
		if ((e.target as Element).closest('button, a, .panel') || is3d || share) return;
		const n = nearest(...at(e));
		if (n?.t === 'mark') {
			onPick(items[n.i].key);
			return;
		}
		if (n?.t === 'dot') {
			const p = points[n.i];
			const d = life.dots[n.i];
			if (!d.star && p.project && open !== p.project) openCluster(p.project);
			else if (p.url) windowShellStore.open(p.url, { focusExisting: true });
			return;
		}
		if (open) home();
		else if (newOnly) newOnly = false;
	}
	function wheel(e: WheelEvent) {
		e.preventDefault();
		const nz = Math.max(0.6, Math.min(4, zoom * Math.exp(-e.deltaY * (e.ctrlKey ? 0.012 : 0.004))));
		if (nz === zoom) return;
		if (is3d) {
			// The tilted field has no flat point under the pointer to hold still, so 3D zooms about its middle.
			zoomBy(nz / zoom);
			return;
		}
		const b = field!.getBoundingClientRect();
		const cx = e.clientX - (b.left + b.width / 2 + panX);
		const cy = e.clientY - (b.top + b.height / 2 + panY - BAR / 2);
		panX += cx * (1 - nz / zoom);
		panY += cy * (1 - nz / zoom);
		zoom = nz;
		dragging = true;
		clearTimeout(wheelEnd);
		wheelEnd = setTimeout(() => (dragging = false), 120);
	}
	let wheelEnd: ReturnType<typeof setTimeout> | undefined;
	function onKey(e: KeyboardEvent) {
		if (e.key !== 'Escape' || e.defaultPrevented || (!open && !newOnly && !share)) return;
		// A kept tab stays mounted, hidden: its field takes no keys from the tab on screen.
		if (!field?.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true })) return;
		const t = e.target;
		if (t instanceof Element && t.closest('input, textarea, [contenteditable="true"], [role="dialog"], [role="menu"]')) return;
		e.preventDefault();
		if (share) share = false;
		else if (open) home();
		else newOnly = false;
	}

	// ── the time bar ───────────────────────────────────────────────────────
	let timer: ReturnType<typeof setInterval> | null = null;
	let playing = $state(false);
	function play() {
		if (timer) {
			clearInterval(timer);
			timer = null;
			playing = false;
			return;
		}
		let k = week >= WEEKS - 1 ? WINDOW - 1 : week;
		week = k;
		newOnly = false;
		playing = true;
		timer = setInterval(() => {
			k += 1;
			week = k;
			if (k >= WEEKS - 1 && timer) {
				clearInterval(timer);
				timer = null;
				playing = false;
			}
		}, 1100);
	}
	$effect(() => () => {
		if (timer) clearInterval(timer);
		clearTimeout(wheelEnd);
	});

	// ── what floats over the field ─────────────────────────────────────────
	const itemKind = (it: InboxItem) => (it.change ? 'Suggested by Virtues' : it.kind === 'task' ? 'Task' : it.kind === 'insight' ? 'Insight' : 'For you');
	const markOf = (it: InboxItem) => (it.change ? 'star' : it.done ? 'done' : it.ring <= 1 ? 'now' : 'later');
	const openCount = (id: string) => items.filter((it) => projectIdOf(it) === id && !it.done).length;
	const counts = (id: string) => {
		const c = clusterOf.get(id)!;
		const o = openCount(id);
		return `${trend(c.weekly, week)} · ${c.n.toLocaleString()} ${c.n === 1 ? 'moment' : 'moments'} in ${WINDOW} weeks${o ? ` · ${o} open` : ''}`;
	};
	const bars = (id: string, tall: number) => {
		const c = clusterOf.get(id)!;
		const mx = Math.max(1, ...c.weekly);
		return c.weekly.map((n, k) => ({ h: Math.max(2, Math.round((n / mx) * tall)), on: inWindow(k, week) }));
	};

	/** The thing the pointer is on, as a tip beside it. */
	const tip = $derived.by(() => {
		if (!hover) return null;
		if (hover.t === 'mark') {
			const m = life.marks[hover.i];
			const it = items[hover.i];
			const pid = projectIdOf(it);
			return { x: m.x, y: m.y, kind: itemKind(it), title: it.title, line: it.meta, project: pid ? known.get(pid) : undefined, ring: true };
		}
		if (hover.t === 'person') {
			const p = life.people[hover.i];
			return { x: p.x, y: p.y, kind: 'Person', title: p.name, line: `${p.n} moments together in ${WINDOW} weeks`, project: known.get(p.project), ring: false };
		}
		const d = life.dots[hover.i];
		const p = points[hover.i];
		const k = weekOfPoint[hover.i];
		return {
			x: d.x,
			y: d.y,
			kind: p.kind,
			title: p.label,
			line: `Week of ${dayName(weekStart(k))}${d.star ? ` · ${NO_PROJECT}` : ''}`,
			project: d.star || !p.project ? undefined : known.get(p.project),
			ring: true,
		};
	});

	const panel = $derived.by(() => {
		if (!open) return null;
		const c = clusterOf.get(open);
		if (!c) return null;
		return {
			c,
			counts: counts(open),
			bars: bars(open, 30),
			tasks: items.filter((it) => projectIdOf(it) === open && !it.done).slice(0, 6),
			people: life.people.filter((p) => p.project === open),
		};
	});
	const card = $derived(hoverC && !open && wide ? clusterOf.get(hoverC) : null);

	const described = $derived(
		`Your moments from the last ${WINDOW} weeks as points grouped by project, ${life.clusters.length} projects and ${life.unfiled} moments in no project, with the things in your Inbox.`,
	);
	const px = (n: number) => `${n.toFixed(1)}px`;
</script>

<svelte:window onkeydown={onKey} />

<div class="graph" class:dark class:light={!dark} bind:clientWidth={w} bind:clientHeight={h}>
	<span class="probe" bind:this={probe} aria-hidden="true"></span>
	{#if nothing}
		<div class="empty">
			<h2 class="h2">Nothing to draw yet.</h2>
			<p class="para">Each moment your server reads becomes a point here, grouped by project, and each thing in your Inbox sits in its project.</p>
			<div class="empty-acts">
				{#if onNew}<Button variant="primary" onclick={onNew}>New task</Button>{/if}
				<TextAction onclick={() => windowShellStore.open('/sources', { focusExisting: true })}>Add a source</TextAction>
			</div>
		</div>
	{:else if noGl}
		<div class="empty">
			<h2 class="h2">This view needs WebGL.</h2>
			<p class="para">Your browser has it turned off. Turn it on in the browser's settings, or use the List.</p>
		</div>
	{:else}
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<!-- svelte-ignore a11y_click_events_have_key_events -->
		<div
			class="field"
			class:grab={!hover}
			class:grabbing={dragging}
			bind:this={field}
			onpointerdown={down}
			onpointermove={move}
			onpointerup={up}
			onpointercancel={up}
			onpointerenter={() => renderer?.setArmed(true)}
			onpointerleave={leave}
			onclick={click}
			onwheel={wheel}
		>
			<!-- The canvas is a picture to a screen reader; the names, the panel and the time bar are its controls. -->
			<!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role -->
			<canvas bind:this={canvas} role="img" aria-label={described}></canvas>
			<div class="over" bind:this={overlay} style:width="{FIELD_W}px" style:height="{FIELD_H}px">
				<div class="turn" bind:this={turner}>
					<!-- In 3D, height is time: a line up from one corner, and its words. -->
					<span class="zline" class:on={is3d}></span>
					{#each AXIS as ax (ax.t)}
						<div class="at" class:hidden={!is3d} style:left="50px" style:top="600px" style:--z="{ax.z}px">
							<div class="keep"><span class="axis" class:acc={ax.acc}>{ax.t}</span></div>
						</div>
					{/each}

					{#each share ? [] : life.marks as m (items[m.i].key)}
						{@const it = items[m.i]}
						{@const kind = markOf(it)}
						{@const pid = projectIdOf(it)}
						<div class="at" style:left={px(m.x)} style:top={px(m.y)} style:--z="{is3d ? 200 : 0}px">
							<div class="keep">
								<span class="mark {kind}" class:picked={picked === it.key} class:dim={faded(pid)} style:--d="{(m.i % 7) * 0.04}s">
									{#if kind === 'now'}<span class="pulse" style:--p="{(m.i % 6) * 0.43}s"></span>{/if}
									{#if kind === 'star'}
										<svg width="13" height="13" viewBox="0 0 12 12" aria-hidden="true"><path d="M6 .5l1.4 4.1L11.5 6 7.4 7.4 6 11.5 4.6 7.4.5 6l4.1-1.4z" /></svg>
									{:else if kind === 'done'}
										<svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true"><path d="M2.5 6.3l2.4 2.4 4.6-5" /></svg>
									{/if}
								</span>
							</div>
						</div>
					{/each}

					{#each life.people as p, i (p.key)}
						<div class="at" style:left={px(p.x)} style:top={px(p.y)} style:--z="{is3d ? 150 : 0}px">
							<div class="keep">
								<button
									type="button"
									class="person"
									class:dim={faded(p.project)}
									class:on={hover?.t === 'person' && hover.i === i}
									aria-label={namesHidden ? 'A person' : undefined}
									onpointerenter={() => !is3d && !share && (hover = { t: 'person', i })}
									onpointerleave={() => (hover = null)}
									onclick={() => openCluster(p.project)}
								>
									<span class="pring"></span>{namesHidden ? '' : p.name}
								</button>
							</div>
						</div>
					{/each}

					{#each life.clusters as c (c.id)}
						<div class="at" style:left={px(c.x)} style:top={px(c.y - c.r - 18)} style:--z="{is3d ? 210 : 0}px">
							<div class="keep">
								<button
									type="button"
									class="lbl"
									class:dim={faded(c.id) || c.n === 0}
									onclick={() => openCluster(c.id)}
									onpointerenter={() => !open && !is3d && !share && (hoverC = c.id)}
									onpointerleave={() => (hoverC = null)}
									aria-pressed={open === c.id}
								>
									<span class="dot" style:background={c.color}></span>{c.name}
								</button>
							</div>
						</div>
					{/each}
				</div>
			</div>

			{#if tip && wide && !is3d && !share}
				{@const sx = w / 2 + panX + (tip.x - FIELD_W / 2) * scale}
				{@const sy = h / 2 + panY - BAR / 2 + (tip.y - FIELD_H / 2) * scale}
				{#if tip.ring}<span class="hring" style:left={px(sx)} style:top={px(sy)}></span>{/if}
				<div class="glass tip" style:left={px(sx > w - 290 ? sx - 268 : sx + 18)} style:top={px(Math.max(8, Math.min(sy - 24, h - BAR - 120)))}>
					<span class="tkind">{tip.kind}</span>
					<span class="ttitle">{tip.title}</span>
					<span class="tline">
						{tip.line}
						{#if tip.project}<span class="tproj"><span class="dot" style:background={tip.project.color}></span>{tip.project.name}</span>{/if}
					</span>
				</div>
			{/if}

			{#if card && !is3d && !share}
				{@const sx = w / 2 + panX + (card.x - FIELD_W / 2) * scale}
				{@const sy = h / 2 + panY - BAR / 2 + (card.y - FIELD_H / 2) * scale}
				<!-- Beside the cluster and its name, whichever is wider. -->
				{@const side = Math.max(card.r * scale, (card.name.length * 6.8 + 34) / 2) + 18}
				<div class="glass card" style:left={px(sx > w * 0.62 ? sx - side - 250 : sx + side)} style:top={px(Math.max(8, Math.min(sy - 70, h - BAR - 170)))}>
					<span class="cname">{card.name}</span>
					<span class="tline">{counts(card.id)}</span>
					<div class="bars">
						{#each bars(card.id, 28) as b, k (k)}<span style:height="{b.h}px" style:background={b.on ? card.color : undefined}></span>{/each}
					</div>
					<span class="tkind">{dayName(start)} to {dayName(weekStart(WEEKS) - 86_400_000)}, by week</span>
				</div>
			{/if}
		</div>

		{#if seenAt !== undefined && seenAt !== null && !share}
			{#if fresh.size}
				<button type="button" class="newbtn" class:on={newOnly} aria-pressed={newOnly} onclick={toggleNew}>
					<span class="nd"></span>{fresh.size.toLocaleString()} new {sinceWords(seenAt, Date.now())}
				</button>
			{:else if week === WEEKS - 1}
				<span class="newbtn quiet">You're up to date</span>
			{/if}
		{/if}

		{#if newOnly}
			<aside class="glass panel" class:over={!wide} aria-label="New since you last looked">
				<div class="pkind">
					<span>New {sinceWords(seenAt ?? Date.now(), Date.now())}</span>
					<IconButton class="close" icon="mynaui:x" label="Close" shortcut="Esc" size="nested" onclick={() => (newOnly = false)} />
				</div>
				<div class="pacts top"><Button variant="secondary" onclick={markSeen}>Mark all as seen</Button></div>
				{#each news as g (g.project ?? '')}
					{@const pr = g.project ? known.get(g.project) : undefined}
					<span class="tkind sec gh">
						<span class="dot" style:background={pr?.color ?? 'var(--gf-mut)'}></span>{pr?.name ?? NO_PROJECT} · {g.n.toLocaleString()} new
					</span>
					{#each g.rows as r (r.i)}
						{@const p = points[r.i]}
						<button
							type="button"
							class="prow"
							onpointerenter={() => g.project && (hoverC = g.project)}
							onpointerleave={() => (hoverC = null)}
							onclick={() => {
								hoverC = null;
								if (g.project && clusterOf.has(g.project)) openCluster(g.project);
								else if (p.url) windowShellStore.open(p.url, { focusExisting: true });
							}}
						>
							<span class="ptitle">{r.label}</span>
							<span class="tkind">{r.kind} · {p.day ? dayName(fromIsoDay(p.day).getTime()) : ''}{r.like > 1 ? ` · ${r.like} like this` : ''}</span>
						</button>
					{/each}
				{/each}
			</aside>
		{/if}

		<div class="ctrl" class:shifted={onNew && newOnField}>
			{#if !share}<Segmented label="View" value={is3d ? '3d' : '2d'} options={DIMS} onchange={setDim} />{/if}
			<Button variant="secondary" icon={share ? undefined : 'mynaui:share'} onclick={toggleShare}>{share ? 'Done' : 'Share'}</Button>
		</div>
		<div class="legend" class:gone={share} aria-hidden="true">
			<span><span class="lk now"></span>Now</span>
			<span><span class="lk later"></span>Later</span>
			<span><svg width="10" height="10" viewBox="0 0 12 12"><path d="M6 .5l1.4 4.1L11.5 6 7.4 7.4 6 11.5 4.6 7.4.5 6l4.1-1.4z" fill="var(--primary)" /></svg>Suggested</span>
			<span><span class="lk person"></span>Person</span>
			<span><span class="lk star"></span>{NO_PROJECT}</span>
		</div>
		{#if onNew && newOnField}
			<IconButton class="new" icon="mynaui:plus" label="New task" variant="secondary" onclick={onNew} />
		{/if}

		{#if !share}
			<div class="glass zoom" style:bottom="{72 + dockInset}px">
				<IconButton icon="mynaui:plus" label="Zoom in" size="nested" onclick={() => zoomBy(1.4)} />
				<IconButton icon="mynaui:minus" label="Zoom out" size="nested" onclick={() => zoomBy(1 / 1.4)} />
				<IconButton icon="mynaui:center-focus" label="Fit everything" size="nested" disabled={!moved && !is3d} onclick={home} />
			</div>
		{/if}
		{#if is3d && !share}
			<p class="hint" style:bottom="{72 + dockInset}px">
				<span class="keys"><kbd>W</kbd><kbd>A</kbd><kbd>S</kbd><kbd>D</kbd></span>to fly. Space and Shift to rise and sink. Drag to turn.
			</p>
		{/if}
		{#if share}
			<div class="stitle">
				<span class="big">What my life is about</span>
				<span class="sub">{shareSub}</span>
			</div>
			<span class="smark" style:bottom="{78 + dockInset}px"><span class="th">∴</span>virtues</span>
			<div class="glass sbar" style:bottom="{72 + dockInset}px">
				<button type="button" class="chk" aria-pressed={hideNames} onclick={() => (hideNames = !hideNames)}>
					<span class="box">{#if hideNames}<svg width="9" height="9" viewBox="0 0 12 12" fill="none" aria-hidden="true"><path d="M2.5 6.3l2.4 2.4 4.6-5" /></svg>{/if}</span>
					Hide people's names
				</button>
				<Button variant="ghost" icon="mynaui:copy" onclick={copyImage}>{copied ? 'Copied' : 'Copy image'}</Button>
				<Button variant="primary" icon="mynaui:download" onclick={saveImage}>Save image</Button>
			</div>
			{#if shareError}<p class="serr" style:bottom="{124 + dockInset}px">{shareError}</p>{/if}
		{/if}

		{#if panel && !newOnly && !share}
			{@const c = panel.c}
			<aside class="glass panel" class:over={!wide} aria-label={c.name}>
				<div class="pkind">
					<span class="dot" style:background={c.color}></span>
					<span>Project</span>
					<IconButton class="close" icon="mynaui:x" label="Close" shortcut="Esc" size="nested" onclick={home} />
				</div>
				<h3 class="pname">{c.name}</h3>
				<span class="tline">{panel.counts}</span>
				<div class="bars tall">
					{#each panel.bars as b, k (k)}<span style:height="{b.h}px" style:background={b.on ? c.color : undefined}></span>{/each}
				</div>
				{#if panel.tasks.length}
					<span class="tkind sec">Open</span>
					{#each panel.tasks as it (it.key)}
						<button type="button" class="prow" class:on={picked === it.key} onclick={() => (openRows && onOpen ? onOpen(it.key) : onPick(it.key))} ondblclick={() => onOpen?.(it.key)}>
							<span class="ptitle">{it.title}</span>
							<span class="tkind">{it.meta}</span>
						</button>
					{/each}
				{/if}
				{#if panel.people.length}
					<span class="tkind sec">People</span>
					<span class="chips">
						{#each panel.people as p (p.key)}<span class="chip"><span class="pring"></span>{p.name}</span>{/each}
					</span>
				{/if}
				{#if onProject}
					<div class="pacts"><Button variant="primary" onclick={() => onProject?.(c.id)}>Open project</Button></div>
				{/if}
			</aside>
		{/if}

		<div class="timebar" style:bottom="{12 + dockInset}px">
			<IconButton icon={playing ? 'mynaui:pause' : 'mynaui:play'} label={playing ? 'Pause' : 'Play the last 12 weeks'} variant="secondary" onclick={play} />
			<div class="track">
				<span class="rail"></span>
				<span class="band" style:left="{((week - WINDOW + 1) / WEEKS) * 100}%" style:width="{(WINDOW / WEEKS) * 100}%"></span>
				{#each mondays.slice().reverse() as m, k (m)}
					<button
						type="button"
						class="wk"
						class:on={inWindow(k, week)}
						style:left="{(k / WEEKS) * 100}%"
						style:width="{100 / WEEKS}%"
						aria-label="Show the {WINDOW} weeks to {dayName(weekStart(k))}"
						onclick={() => (week = Math.max(WINDOW - 1, k))}
					>
						{#if k % 2 === 0}<span>{dayName(weekStart(k))}</span>{/if}
					</button>
				{/each}
			</div>
			<span class="wlabel">{windowLabel}</span>
		</div>
	{/if}
</div>

<style>
	/*
	 * The field follows the app's theme. The points read their colors from
	 * the page through the probe, so a project's `var(--cat-*)` resolves.
	 */
	.graph {
		--gf-fg: var(--foreground);
		--gf-acc: var(--primary);

		position: relative;
		flex: 1 1 auto;
		width: 100%;
		height: 100%;
		min-height: 480px;
		overflow: hidden;
		background: var(--gf-bg);
		color: var(--gf-fg);
		font-family: var(--font-sans);
	}
	.graph.dark {
		--gf-bg: var(--desk);
		--gf-mut: var(--foreground-muted);
		--gf-sub: var(--foreground-subtle);
		--gf-panel: color-mix(in srgb, var(--surface-elevated) 92%, transparent);
		--gf-chip: var(--surface-elevated);
		--gf-bd: color-mix(in srgb, var(--foreground) 10%, transparent);
		--gf-bar: color-mix(in srgb, var(--foreground) 16%, transparent);
		--gf-wash: var(--active-bg);
	}
	.graph.light {
		--gf-bg: var(--surface);
		--gf-mut: var(--foreground-muted);
		--gf-sub: var(--foreground-subtle);
		--gf-panel: color-mix(in srgb, var(--surface) 92%, transparent);
		--gf-chip: var(--surface);
		--gf-bd: var(--border);
		--gf-bar: var(--border);
		--gf-wash: var(--fill-bg);
	}
	.probe {
		position: absolute;
		width: 0;
		height: 0;
		overflow: hidden;
	}

	.field {
		position: absolute;
		inset: 0;
		touch-action: none;
		user-select: none;
		-webkit-user-select: none;
	}
	.field.grab {
		cursor: grab;
	}
	.field:not(.grab) {
		cursor: pointer;
	}
	.field.grabbing {
		cursor: grabbing;
	}
	canvas {
		position: absolute;
		inset: 0;
		display: block;
		width: 100%;
		height: 100%;
		pointer-events: none;
	}
	/* The labels move with the points: the renderer writes --px, --py and --zm each frame. */
	.over {
		position: absolute;
		left: 50%;
		top: 50%;
		transform: translate(-50%, -50%) translate(calc(var(--px, 0) * 1px), calc(var(--py, 0) * 1px)) scale(var(--zm, 1));
		pointer-events: none;
	}
	.at {
		position: absolute;
		width: 0;
		height: 0;
		transition:
			left 0.9s cubic-bezier(0.65, 0, 0.35, 1),
			top 0.9s cubic-bezier(0.65, 0, 0.35, 1);
	}
	/* A name keeps its size while the field zooms. */
	/* A name faces you and keeps its size while the field turns and zooms. */
	.keep {
		transform-style: preserve-3d;
		transform: rotateZ(calc(var(--yaw, 0) * -1deg)) rotateX(calc(var(--tilt, 0) * -1deg)) scale(calc(1 / var(--zm, 1)));
	}

	.mark {
		position: absolute;
		left: 0;
		top: 0;
		display: grid;
		place-items: center;
		width: 16px;
		height: 16px;
		transform: translate(-50%, -50%);
		transition: opacity 0.45s ease;
		animation: bloom 0.7s cubic-bezier(0.34, 1.56, 0.64, 1) calc(0.6s + var(--d)) both;
	}
	.mark.dim {
		opacity: 0.15;
	}
	.mark.now::after,
	.mark.later::after {
		content: '';
		width: 8px;
		height: 8px;
		box-sizing: border-box;
		border-radius: 50%;
	}
	.mark.now::after {
		background: var(--gf-acc);
	}
	.mark.later::after {
		border: 1.5px solid var(--gf-acc);
		background: var(--gf-bg);
	}
	.mark.star path {
		fill: var(--gf-acc);
	}
	.mark.done path {
		stroke: var(--gf-mut);
		stroke-width: 1.6;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.mark.picked {
		outline: 1.5px solid var(--gf-fg);
		outline-offset: 2px;
		border-radius: 50%;
	}
	.pulse {
		position: absolute;
		left: 4px;
		top: 4px;
		width: 8px;
		height: 8px;
		box-sizing: border-box;
		border-radius: 50%;
		border: 1px solid var(--gf-acc);
		animation: pulse 2.6s cubic-bezier(0.2, 0.8, 0.2, 1) var(--p) infinite;
	}

	.lbl,
	.person {
		position: absolute;
		left: 0;
		top: 0;
		display: flex;
		align-items: center;
		white-space: nowrap;
		border: 0;
		font: inherit;
		font-size: var(--text-caption);
		pointer-events: auto;
		cursor: pointer;
		transition:
			opacity 0.4s ease,
			transform 0.2s cubic-bezier(0.2, 0.8, 0.2, 1);
		animation: fade 0.6s ease 0.8s both;
	}
	.lbl {
		gap: 6px;
		padding: 4px 12px;
		border-radius: var(--radius-full);
		border: 1px solid var(--gf-bd);
		background: var(--gf-chip);
		color: var(--gf-fg);
		box-shadow: var(--shadow-float);
		transform: translate(-50%, -50%);
	}
	.lbl:hover {
		transform: translate(-50%, -50%) scale(1.06);
	}
	.lbl:active {
		transform: translate(-50%, -50%) scale(0.96);
	}
	.dim {
		opacity: 0.35;
	}
	.dot {
		flex: none;
		width: 6px;
		height: 6px;
		border-radius: 50%;
	}
	.person {
		gap: 8px;
		padding: 0;
		background: none;
		color: var(--gf-mut);
		transform: translate(-5px, -50%);
		text-shadow: 0 1px 6px var(--gf-bg);
	}
	.person.on,
	.person:hover {
		color: var(--gf-fg);
	}
	.pring {
		flex: none;
		width: 9px;
		height: 9px;
		box-sizing: border-box;
		border-radius: 50%;
		border: 1.5px solid var(--gf-fg);
		background: var(--gf-bg);
	}
	.person.on .pring {
		background: var(--gf-fg);
	}

	.glass {
		box-sizing: border-box;
		border: 1px solid var(--gf-bd);
		background: var(--gf-panel);
		-webkit-backdrop-filter: blur(14px);
		backdrop-filter: blur(14px);
		box-shadow: var(--shadow-float);
	}
	.hring {
		position: absolute;
		width: 24px;
		height: 24px;
		margin: -12px 0 0 -12px;
		box-sizing: border-box;
		border-radius: 50%;
		border: 1.5px solid var(--gf-acc);
		pointer-events: none;
		animation: rise 0.2s ease both;
	}
	.tip,
	.card {
		position: absolute;
		display: flex;
		flex-direction: column;
		width: 250px;
		padding: 12px;
		border-radius: var(--radius-lg);
		pointer-events: none;
		animation: rise 0.18s ease both;
	}
	.tip {
		gap: 4px;
	}
	.card {
		gap: 6px;
		padding: 12px 16px;
	}
	.tkind {
		font-size: var(--text-caption);
		color: var(--gf-sub);
	}
	.ttitle {
		font-size: var(--text-body);
		line-height: 1.4;
	}
	.tline {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}
	.tproj {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.cname,
	.pname {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		line-height: 1.15;
	}
	.cname {
		font-size: var(--text-heading);
	}
	.bars {
		display: flex;
		align-items: flex-end;
		gap: 4px;
		height: 28px;
	}
	.bars.tall {
		height: 30px;
		margin-top: 4px;
	}
	.bars span {
		flex: 1;
		border-radius: var(--radius-xs);
		background: var(--gf-bar);
	}

	.newbtn {
		position: absolute;
		top: 8px;
		left: 16px;
		display: flex;
		align-items: center;
		gap: 8px;
		height: 28px;
		padding: 0 12px;
		border: 1px solid transparent;
		border-radius: var(--radius-full);
		background: none;
		font: inherit;
		font-size: var(--text-caption);
		color: var(--gf-mut);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}
	.newbtn:hover {
		color: var(--gf-fg);
	}
	.newbtn.on {
		color: var(--gf-fg);
		background: color-mix(in srgb, var(--gf-acc) 12%, transparent);
		border-color: color-mix(in srgb, var(--gf-acc) 35%, transparent);
	}
	.newbtn.quiet {
		cursor: default;
	}
	.newbtn .nd {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--gf-acc);
	}
	.gh {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.pacts.top {
		margin: 0 0 4px;
	}
	.ctrl {
		position: absolute;
		top: 8px;
		right: 16px;
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.ctrl.shifted {
		right: 60px;
	}
	.legend.gone {
		opacity: 0;
	}
	.legend {
		position: absolute;
		top: 52px;
		right: 18px;
		transition: opacity 0.3s;
		display: flex;
		align-items: center;
		gap: 12px;
		font-size: var(--text-caption);
		color: var(--gf-mut);
		pointer-events: none;
	}
	.legend > span {
		display: flex;
		align-items: center;
		gap: 4px;
	}
	.lk {
		width: 7px;
		height: 7px;
		box-sizing: border-box;
		border-radius: 50%;
	}
	.lk.now {
		background: var(--gf-acc);
	}
	.lk.later {
		border: 1.5px solid var(--gf-acc);
	}
	.lk.person {
		width: 8px;
		height: 8px;
		border: 1.5px solid var(--gf-fg);
	}
	.lk.star {
		width: 3px;
		height: 3px;
		background: var(--gf-mut);
	}
	/* On the view controls' line. */
	.graph :global(.v-iconbtn.new) {
		position: absolute;
		top: 8px;
		right: 16px;
	}

	.zoom {
		position: absolute;
		right: 20px;
		bottom: 72px;
		display: flex;
		flex-direction: column;
		padding: 4px;
		border-radius: var(--radius-lg);
	}

	.panel {
		position: absolute;
		top: 44px;
		right: 16px;
		display: flex;
		flex-direction: column;
		gap: 8px;
		width: 292px;
		max-height: calc(100% - 132px);
		overflow-y: auto;
		padding: 16px;
		border-radius: var(--radius-xl);
		animation: rise 0.35s cubic-bezier(0.2, 0.8, 0.2, 1) both;
	}
	.panel.over {
		left: 12px;
		right: 12px;
		width: auto;
	}
	.pkind {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: var(--text-caption);
		color: var(--gf-sub);
	}
	.pkind > span:nth-child(2) {
		flex: 1;
	}
	.pname {
		font-size: var(--text-heading);
	}
	.sec {
		margin-top: 6px;
	}
	.prow {
		display: flex;
		flex-direction: column;
		gap: 0;
		margin: 0 -8px;
		padding: 6px 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		color: var(--gf-fg);
		text-align: left;
		cursor: pointer;
	}
	.prow:hover,
	.prow.on {
		background: var(--gf-wash);
	}
	.ptitle {
		font-size: var(--text-label);
		line-height: 1.4;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.chip {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 24px;
		padding: 0 8px;
		border-radius: var(--radius-full);
		border: 1px solid var(--gf-bd);
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}
	.chip .pring {
		width: 7px;
		height: 7px;
	}
	.pacts {
		margin-top: 8px;
	}

	.timebar {
		position: absolute;
		left: 20px;
		right: 20px;
		bottom: 12px;
		display: flex;
		align-items: center;
		gap: 12px;
		height: 44px;
	}
	.track {
		position: relative;
		flex: 1;
		height: 32px;
	}
	.rail {
		position: absolute;
		left: 0;
		right: 0;
		top: 15px;
		height: 2px;
		border-radius: var(--radius-xs);
		background: var(--gf-bar);
	}
	.band {
		position: absolute;
		top: 12px;
		height: 8px;
		box-sizing: border-box;
		border-radius: var(--radius-full);
		background: color-mix(in srgb, var(--gf-acc) 25%, transparent);
		border: 1px solid color-mix(in srgb, var(--gf-acc) 55%, transparent);
		transition: left 0.5s cubic-bezier(0.2, 0.8, 0.2, 1);
	}
	.wk {
		position: absolute;
		top: 0;
		height: 32px;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		cursor: pointer;
	}
	.wk span {
		position: absolute;
		left: 50%;
		top: 22px;
		transform: translateX(-50%);
		font-size: 11px;
		color: var(--gf-sub);
		white-space: nowrap;
	}
	.wk.on span {
		color: var(--gf-fg);
	}
	.wlabel {
		flex: 0 0 120px;
		text-align: right;
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}

	/* The field turns in 3D under a CSS perspective that matches the shader's (life-render). */
	.field {
		perspective: 1500px;
		perspective-origin: 50% 40%;
	}
	.over {
		transform-style: preserve-3d;
	}
	.turn {
		position: absolute;
		inset: 0;
		transform-style: preserve-3d;
		transform-origin: 50% 50%;
		transform: rotateX(calc(var(--tilt, 0) * 1deg)) rotateZ(calc(var(--yaw, 0) * 1deg))
			translate3d(calc(var(--wx, 0) * 1px), calc(var(--wy, 0) * 1px), calc(var(--wz, 0) * 1px));
	}
	.turn .at {
		transform-style: preserve-3d;
		transform: translateZ(var(--z, 0));
		transition:
			left 0.9s cubic-bezier(0.65, 0, 0.35, 1),
			top 0.9s cubic-bezier(0.65, 0, 0.35, 1),
			transform 1.1s cubic-bezier(0.65, 0, 0.35, 1),
			opacity 0.5s ease;
	}
	.at.hidden {
		opacity: 0;
	}
	.zline {
		position: absolute;
		left: 40px;
		top: 600px;
		width: 1px;
		height: 210px;
		background: linear-gradient(color-mix(in srgb, var(--gf-acc) 15%, transparent), color-mix(in srgb, var(--gf-acc) 60%, transparent));
		transform-origin: 0 0;
		transform: rotateX(90deg);
		opacity: 0;
		transition: opacity 0.6s ease;
		pointer-events: none;
	}
	.zline.on {
		opacity: 1;
	}
	.axis {
		position: absolute;
		left: 0;
		top: 0;
		transform: translateY(-50%);
		font-size: 11px;
		color: var(--gf-sub);
		white-space: nowrap;
	}
	.axis.acc {
		color: var(--gf-acc);
	}
	.hint {
		position: absolute;
		left: 20px;
		display: flex;
		align-items: center;
		gap: 6px;
		margin: 0;
		font-size: var(--text-caption);
		color: var(--gf-sub);
		animation: rise 0.4s ease both;
	}
	.keys {
		display: flex;
		gap: 4px;
	}
	kbd {
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		box-sizing: border-box;
		border: 1px solid var(--gf-bd);
		border-radius: var(--radius-sm);
		font: inherit;
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}

	.stitle {
		position: absolute;
		top: 18px;
		left: 28px;
		display: flex;
		flex-direction: column;
		gap: 6px;
		pointer-events: none;
		animation: rise 0.5s ease both;
	}
	.big {
		font-family: var(--font-serif);
		font-size: 40px;
		line-height: 1.05;
		color: var(--gf-fg);
	}
	.sub {
		font-size: var(--text-label);
		color: var(--gf-mut);
	}
	.smark {
		position: absolute;
		right: 22px;
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: var(--text-label);
		color: var(--gf-mut);
		pointer-events: none;
	}
	.smark .th {
		font-size: 18px;
		color: var(--gf-fg);
	}
	.sbar {
		position: absolute;
		left: 50%;
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px;
		border-radius: var(--radius-full);
		transform: translateX(-50%);
		animation: rise 0.35s cubic-bezier(0.2, 0.8, 0.2, 1) both;
	}
	.chk {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 30px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--gf-fg);
		white-space: nowrap;
		cursor: pointer;
	}
	.chk:hover {
		background: var(--gf-wash);
	}
	.chk .box {
		display: grid;
		place-items: center;
		width: 13px;
		height: 13px;
		box-sizing: border-box;
		border: 1px solid var(--gf-mut);
		border-radius: var(--radius-xs);
	}
	.chk path {
		stroke: var(--gf-fg);
		stroke-width: 1.8;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.serr {
		position: absolute;
		left: 50%;
		margin: 0;
		transform: translateX(-50%);
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}

	.empty {
		position: absolute;
		top: 50%;
		left: 50%;
		display: flex;
		flex-direction: column;
		gap: 12px;
		width: min(420px, calc(100% - 32px));
		transform: translate(-50%, -60%);
	}
	.empty .h2,
	.empty .para {
		margin: 0;
	}
	.empty-acts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
		margin-top: 12px;
	}

	@keyframes bloom {
		from {
			opacity: 0;
			transform: translate(-50%, -50%) scale(0);
		}
	}
	@keyframes pulse {
		0% {
			transform: scale(1);
			opacity: 0.6;
		}
		100% {
			transform: scale(3.2);
			opacity: 0;
		}
	}
	@keyframes fade {
		from {
			opacity: 0;
		}
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.at,
		.mark,
		.lbl,
		.person,
		.band {
			transition: none;
			animation: none;
		}
		.pulse,
		.hring,
		.tip,
		.card,
		.panel,
		.hint,
		.stitle,
		.sbar {
			animation: none;
		}
		/* More specific than `.at` above, so it is named again. */
		.turn .at,
		.newbtn,
		.zline,
		.legend {
			transition: none;
		}
	}
</style>
