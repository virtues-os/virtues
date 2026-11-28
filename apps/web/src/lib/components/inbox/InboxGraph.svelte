<script module lang="ts">
	/** Sky weeks being read now, shared by every Graph mounted, so none is asked for twice. */
	const reading = new Set<string>();
</script>

<script lang="ts">
	/**
	 * Your record and your Inbox as one field of points. Every moment your
	 * server read in the last six months (a stay, a calendar entry, a
	 * workout, a night's sleep) is a point in its thread's color, and every
	 * thing in the Inbox is a ring drawn on top. The control at the bottom
	 * lays the same points out four ways (threads, time, people, places),
	 * and the field turns slowly; drag it to turn it yourself. The layouts
	 * are in lib/inbox/graph, the drawing in lib/inbox/graph-render.
	 *
	 * Choose a point and a card shows it with the five points nearest to it
	 * (same thread, then the same person or place, then nearest in time),
	 * with a line drawn to each. A thread in the list at the top left shows
	 * that thread alone. Replay draws the points in the order they happened.
	 *
	 * The sky weeks are kept in calendarState, so the Calendar and the Graph
	 * read each week once between them.
	 */
	import { onMount, untrack } from 'svelte';
	import { Button, TextAction } from '$lib';
	import { getSkyWeek, type ProjectSummary, type SkyWeek } from '$lib/api/client';
	import { weekMonday } from '$lib/components/chat/sky';
	import { calendarState as saved } from '$lib/inbox/calendar-state.svelte';
	import { LENSES, LENS_LABEL, buildField, inboxPoints, nearOf, skyPoints, skyThreads, type Field, type FieldPoint, type FieldThread, type Lens } from '$lib/inbox/graph';
	import { FieldRenderer } from '$lib/inbox/graph-render';
	import { NO_THREAD, type InboxItem } from '$lib/inbox/items';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { fromIsoDay, isoDay } from '$lib/tasks/due';
	import { subjectName } from '$lib/tasks/homes';

	let {
		items,
		picked = null,
		onPick,
		threadOf,
		threads,
		lens: lensProp,
		onLens,
		onRest,
		onOpen,
		onThread,
		onNew,
	}: {
		items: InboxItem[];
		picked?: string | null;
		onPick: (key: string) => void;
		threadOf: (it: InboxItem) => ProjectSummary | null;
		/** The active threads, in the owner's order. */
		threads: ProjectSummary[];
		/** The layout to show. Left unset, the view keeps its own, starting on threads. */
		lens?: Lens;
		onLens?: (lens: Lens) => void;
		/** Let go of the chosen thing. Without it the card has no close button. */
		onRest?: () => void;
		/** Open the chosen thing on its own. Without it the card has no Open button. */
		onOpen?: (key: string) => void;
		/** Open a thread. Without it the card names the thread as plain text. */
		onThread?: (id: string) => void;
		/** Start a new task, from the empty field. */
		onNew?: () => void;
	} = $props();

	let ownLens = $state<Lens>('threads');
	const lens = $derived(lensProp ?? ownLens);
	const lensIndex = $derived(Math.max(0, LENSES.indexOf(lens)));
	function setLens(l: Lens) {
		ownLens = l;
		onLens?.(l);
	}

	// ── the weeks of your record ───────────────────────────────────────────
	const WEEKS = 26;
	/** The week you are in is read again after this long, in ms. */
	const REFRESH_MS = 5 * 60_000;
	/** How many weeks are read at once. */
	const AT_ONCE = 4;
	const thisMonday = weekMonday(isoDay(new Date()));
	const mondays = Array.from({ length: WEEKS }, (_, i) => {
		const d = fromIsoDay(thisMonday);
		d.setDate(d.getDate() - 7 * i);
		return isoDay(d);
	});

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

	// ── threads and their colors ───────────────────────────────────────────
	const threadName = (p: Pick<ProjectSummary, 'name'>) => p.name || 'Untitled thread';
	const threadIdOf = (it: InboxItem) => threadOf(it)?.id ?? null;
	/** Every thread a point may be in: the active ones in your order, then any other an Inbox thing or a moment names. */
	const known = $derived.by(() => {
		const out = new Map<string, { thread: FieldThread; color: string }>();
		const add = (p: ProjectSummary) => {
			if (!out.has(p.id)) out.set(p.id, { thread: { id: p.id, name: threadName(p) }, color: projectColor(p) });
		};
		threads.forEach(add);
		for (const it of items) {
			const p = threadOf(it);
			if (p) add(p);
		}
		const stored = new Map([...projectStore.projects, ...projectStore.archived].map((p) => [p.id, p]));
		for (const t of skyThreads(weeks)) {
			const p = stored.get(t.id);
			if (p) add(p);
			else if (!out.has(t.id)) out.set(t.id, { thread: t, color: projectColor({ id: t.id }) });
		}
		return out;
	});

	// ── the field ──────────────────────────────────────────────────────────
	const monthShort = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: 'short', year: 'numeric' });
	const monthLong = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
	const field = $derived.by(() => {
		const start = weeks.length ? Math.min(...weeks.map((w) => fromIsoDay(w.start).getTime())) : fromIsoDay(mondays[WEEKS - 1]).getTime();
		return buildField({
			points: [...skyPoints(weeks), ...inboxPoints(items, threadIdOf, subjectName)],
			threads: [...known.values()].map((k) => k.thread),
			start,
			end: Date.now(),
			monthName: monthShort,
		});
	});
	/** The field the canvas draws. It follows `field` at most every so often while weeks arrive. */
	let drawn = $state.raw<Field | null>(null);
	const nothing = $derived(items.length === 0 && !loading && field.n === 0);

	let w = $state(0);
	let h = $state(0);
	const wide = $derived(w >= 720);
	const roomy = $derived(w >= 900);

	let host = $state<HTMLElement | null>(null);
	let canvas = $state<HTMLCanvasElement | null>(null);
	let renderer = $state.raw<FieldRenderer | null>(null);

	// ── dark by default, light on request, per browser ─────────────────────
	const APPEARANCE_KEY = 'virtues-inbox-graph-appearance';
	function readDark(): boolean {
		try {
			return localStorage.getItem(APPEARANCE_KEY) !== 'light';
		} catch {
			return true;
		}
	}
	let dark = $state(readDark());
	function toggleDark() {
		dark = !dark;
		try {
			localStorage.setItem(APPEARANCE_KEY, dark ? 'dark' : 'light');
		} catch {
			// The choice lasts until the page reloads.
		}
	}

	// ── what is chosen ─────────────────────────────────────────────────────
	/** A moment you chose. An Inbox thing comes from `picked` instead. */
	let momentKey = $state<string | null>(null);
	$effect(() => {
		if (picked) momentKey = null;
	});
	const selKey = $derived(picked ? `item:${picked}` : momentKey);
	const selIdx = $derived(drawn && selKey ? (drawn.index.get(selKey) ?? -1) : -1);
	const nearIdx = $derived(drawn && selIdx >= 0 ? nearOf(drawn, selIdx, 5) : []);

	/** The thread shown alone, or null for all of them. */
	let iso = $state<string | null>(null);
	const legend = $derived((drawn?.threads ?? []).map((t) => ({ ...t, color: known.get(t.id)?.color ?? 'var(--gf-mut)' })));
	$effect(() => {
		if (iso && drawn && !drawn.threads.some((t) => t.id === iso)) iso = null;
	});

	const itemByKey = $derived(new Map(items.map((it) => [it.key, it])));
	const colorAt = (f: Field, j: number) => (f.th[j] >= 0 ? (known.get(f.threads[f.th[j]].id)?.color ?? 'var(--gf-mut)') : 'var(--gf-mut)');
	const dayOf = (p: FieldPoint, year: boolean) =>
		p.day ? fromIsoDay(p.day).toLocaleDateString(undefined, year ? { month: 'short', day: 'numeric', year: 'numeric' } : { month: 'short', day: 'numeric' }) : 'Today';
	const kicker = (it: InboxItem) => (it.kind === 'needs' ? it.meta : `${it.kind === 'insight' ? 'Insight' : 'Task'} · ${it.meta}`);
	const clip = (s: string, n = 48) => (s.length > n ? `${s.slice(0, n - 2).trimEnd()}…` : s);

	const card = $derived.by(() => {
		const f = drawn;
		if (!f || selIdx < 0) return null;
		const p = f.points[selIdx];
		const it = p.item ? itemByKey.get(p.item) : undefined;
		const k = f.th[selIdx];
		const url = p.url;
		return {
			kicker: it ? kicker(it) : `${p.kind} · ${dayOf(p, true)}`,
			title: it?.title ?? p.label,
			thread: k >= 0 ? f.threads[k] : null,
			color: colorAt(f, selIdx),
			near: nearIdx.map((j) => {
				const q = f.points[j];
				const qi = q.item ? itemByKey.get(q.item) : undefined;
				return { j, key: q.key, label: q.label, date: qi ? qi.meta : dayOf(q, false), color: colorAt(f, j) };
			}),
			open: it ? (onOpen ? () => onOpen?.(it.key) : null) : url ? () => windowShellStore.openTabFromRoute(url, { focusExisting: true }) : null,
		};
	});

	/**
	 * A pick made in this view moves focus to the card's heading, so the
	 * keyboard reaches the card next. A pick made elsewhere leaves focus
	 * where it is.
	 */
	let cardHead = $state<HTMLElement | null>(null);
	let focusCard = false;
	function choosePoint(i: number) {
		const f = drawn;
		if (!f) return;
		if (i < 0) {
			momentKey = null;
			onRest?.();
			return;
		}
		const p = f.points[i];
		if (p.key === selKey) {
			cardHead?.focus({ preventScroll: true });
			return;
		}
		focusCard = true;
		if (p.item) {
			momentKey = null;
			onPick(p.item);
		} else {
			momentKey = p.key;
			if (picked) onRest?.();
		}
	}
	$effect(() => {
		void selKey;
		const want = focusCard;
		// The request is for this pick only; a later J or K never pulls focus.
		focusCard = false;
		if (want && cardHead) cardHead.focus({ preventScroll: true });
	});
	function closeCard() {
		momentKey = null;
		if (picked) onRest?.();
	}
	function onKey(e: KeyboardEvent) {
		if (e.key !== 'Escape' || e.defaultPrevented || !card) return;
		const t = e.target;
		if (t instanceof Element && t !== document.body && (!host?.contains(t) || t.closest('input, textarea, [contenteditable="true"], [role="dialog"], [role="menu"]'))) return;
		e.preventDefault();
		closeCard();
	}

	// ── the canvas ─────────────────────────────────────────────────────────
	$effect(() => {
		if (!canvas || !host) return;
		const r = untrack(() => new FieldRenderer(canvas!, host!, { reduced: reducedMotion(), monthName: monthLong, hooks: { onClick: (i) => choosePoint(i) } }));
		renderer = r;
		return () => {
			r.destroy();
			renderer = null;
			drawn = null;
		};
	});
	// While weeks arrive the field is handed over at most every 600ms, so the points settle instead of restarting.
	let lastHanded = 0;
	$effect(() => {
		const f = field;
		const r = renderer;
		if (!r) return;
		const hand = () => {
			lastHanded = Date.now();
			r.setField(f);
			drawn = f;
		};
		const wait = lastHanded + 600 - Date.now();
		if (wait <= 0) {
			hand();
			return;
		}
		const timer = setTimeout(hand, wait);
		return () => clearTimeout(timer);
	});
	$effect(() => {
		const f = drawn;
		if (!renderer || !f) return;
		renderer.labelOf = (i) => clip(f.points[i]?.label ?? '');
		renderer.setThreadColors(f.threads.map((t) => known.get(t.id)?.color ?? 'var(--gf-mut)'));
	});
	$effect(() => renderer?.setLens(lensIndex));
	$effect(() => renderer?.setIso(drawn && iso ? drawn.threads.findIndex((t) => t.id === iso) : -1));
	$effect(() => renderer?.setSelection(selIdx, nearIdx, selIdx >= 0 && wide));
	$effect(() => renderer?.setDark(dark));
	$effect(() => renderer?.setReduced(reducedMotion()));

	const at = (e: PointerEvent): [number, number] => {
		const b = canvas!.getBoundingClientRect();
		return [e.clientX - b.left, e.clientY - b.top];
	};
	function down(e: PointerEvent) {
		if (e.button !== 0 || !renderer) return;
		canvas?.setPointerCapture(e.pointerId);
		renderer.pointerDown(...at(e));
	}
	function move(e: PointerEvent) {
		renderer?.pointerMove(...at(e));
	}
	function up(e: PointerEvent) {
		renderer?.pointerUp(...at(e));
	}

	const described = $derived(
		`Your moments from the last six months and the things in your Inbox, as points arranged by ${LENS_LABEL[lens].toLowerCase()}.`,
	);
</script>

<svelte:window onkeydown={onKey} />

<div class="graph" class:dark class:light={!dark} data-theme={dark ? 'asgard' : 'oxford'} bind:this={host} bind:clientWidth={w} bind:clientHeight={h}>
	{#if nothing}
		<div class="empty">
			<h2 class="h2">Nothing to draw yet.</h2>
			<p class="para">Each task, and each moment your server reads, becomes a point here, grouped by thread.</p>
			<div class="empty-acts">
				{#if onNew}<Button variant="primary" onclick={onNew}>New task</Button>{/if}
				<TextAction onclick={() => windowShellStore.openTabFromRoute('/sources', { focusExisting: true })}>Add a source</TextAction>
			</div>
		</div>
	{:else}
		<!-- The canvas is a picture to a screen reader; the legend, lens, card and Replay are its controls. -->
		<!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role -->
		<canvas
			bind:this={canvas}
			role="img"
			aria-label={described}
			onpointerdown={down}
			onpointermove={move}
			onpointerup={up}
			onpointercancel={() => renderer?.pointerLeave()}
			onpointerleave={() => renderer?.pointerLeave()}
		></canvas>

		{#if wide && legend.length}
			<div class="glass legend" role="group" aria-label="Show one thread">
				{#each legend as t (t.id)}
					<button
						type="button"
						class="lgd"
						class:on={iso === t.id}
						class:off={iso !== null && iso !== t.id}
						aria-pressed={iso === t.id}
						onclick={() => (iso = iso === t.id ? null : t.id)}
					>
						<span class="sq" style:background={t.color}></span>
						<span class="nm">{t.name}</span>
					</button>
				{/each}
			</div>
		{/if}

		{#if card}
			<aside class="glass card" class:over={!wide} aria-label="The chosen point">
				<div class="kicker">
					<span>{card.kicker}</span>
					<button type="button" class="ibtn close" aria-label="Close" title="Close" onclick={closeCard}>
						<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="M3 3l6 6M9 3l-6 6" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" /></svg>
					</button>
				</div>
				<h3 class="ctitle" tabindex="-1" bind:this={cardHead}>{card.title}</h3>
				<div class="cthread">
					<span class="sq" style:background={card.color}></span>
					{#if card.thread && onThread}
						{@const id = card.thread.id}
						<button type="button" class="tname link-like" onclick={() => onThread?.(id)}>{card.thread.name}</button>
					{:else}
						<span class="tname">{card.thread?.name ?? NO_THREAD}</span>
					{/if}
				</div>
				{#if card.near.length}
					<p class="near-h">Near this</p>
					<ul class="near-list">
						{#each card.near as r (r.key)}
							<li>
								<button type="button" class="nb" onclick={() => choosePoint(r.j)}>
									<span class="nd" style:background={r.color}></span>
									<span class="tx">{r.label}</span>
									<span class="dt">{r.date}</span>
								</button>
							</li>
						{/each}
					</ul>
				{/if}
				{#if card.open}
					{@const open = card.open}
					<div class="card-acts"><button type="button" class="obtn" onclick={open}>Open</button></div>
				{/if}
			</aside>
		{:else}
			{#if onNew}
				<!-- The Graph has no bar of its own, so New sits on the field beside the light switch, as the mockup's header has it. -->
				<button type="button" class="glass ibtn appearance new" aria-label="New task" title="New task" onclick={onNew}
					><svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d="M8 3v10M3 8h10" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" /></svg
					></button
				>
			{/if}
			<button type="button" class="glass ibtn appearance" aria-label={dark ? 'Draw the graph light' : 'Draw the graph dark'} title={dark ? 'Draw the graph light' : 'Draw the graph dark'} onclick={toggleDark}>
				{#if dark}
					<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"
						><circle cx="8" cy="8" r="3" fill="none" stroke="currentColor" stroke-width="1.3" /><path
							d="M8 1.5v1.8M8 12.7v1.8M1.5 8h1.8M12.7 8h1.8M3.4 3.4l1.3 1.3M11.3 11.3l1.3 1.3M3.4 12.6l1.3-1.3M11.3 4.7l1.3-1.3"
							stroke="currentColor"
							stroke-width="1.3"
							stroke-linecap="round"
						/></svg
					>
				{:else}
					<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"
						><path d="M13 9.5A5.5 5.5 0 016.5 3a5.5 5.5 0 106.5 6.5z" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" /></svg
					>
				{/if}
			</button>
		{/if}

		<div class="glass lens" role="group" aria-label="Arrange by">
			<span class="thumb" style:transform="translateX({lensIndex * 88}px)"></span>
			{#each LENSES as l (l)}
				<button type="button" class:on={lens === l} aria-pressed={lens === l} onclick={() => setLens(l)}>{LENS_LABEL[l]}</button>
			{/each}
		</div>

		{#if wide}
			<button type="button" class="glass pill" onclick={() => renderer?.replay()}>
				<svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="M3 2l7 4-7 4z" fill="currentColor" /></svg>
				Replay
			</button>
		{/if}

		{#if roomy}
			<div class="key" aria-hidden="true">
				<span><span class="km ready"></span>Ready for you</span>
				<span><span class="km ring"></span>In your Inbox</span>
			</div>
		{/if}
	{/if}
</div>

<style>
	/*
	 * The field paints in its own appearance, Dark unless you ask for Light,
	 * through the theme set on it (data-theme). The bridged `--color-`
	 * tokens resolve on <html>, so the few this view uses are resolved again
	 * here, under the field's own theme. The canvas reads the `--gf-` set.
	 */
	.graph {
		--color-foreground: var(--foreground);
		--color-foreground-muted: var(--foreground-muted);
		--color-foreground-subtle: var(--foreground-subtle);
		--color-page: var(--page);
		--color-surface: var(--surface);
		--color-border: var(--border);
		--color-primary: var(--primary);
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
		transition: background-color var(--motion-layout) var(--ease-premium);
	}
	.graph.dark {
		--gf-bg: var(--desk);
		--gf-bg-center: var(--surface-elevated);
		--gf-mut: var(--foreground-muted);
		--gf-dust: var(--foreground-muted);
		--gf-panel: color-mix(in srgb, var(--surface) 74%, transparent);
		--gf-bd: color-mix(in srgb, var(--foreground) 10%, transparent);
		--gf-wash: var(--active-bg);
		--gf-thumb: color-mix(in srgb, var(--foreground) 14%, transparent);
		--gf-thumb-bd: transparent;
	}
	.graph.light {
		--gf-bg: var(--surface);
		--gf-bg-center: var(--surface);
		--gf-mut: var(--foreground-subtle);
		--gf-dust: var(--foreground);
		--gf-panel: color-mix(in srgb, var(--surface) 80%, transparent);
		--gf-bd: var(--border);
		--gf-wash: var(--fill-bg);
		--gf-thumb: var(--surface);
		--gf-thumb-bd: var(--border);
	}

	canvas {
		position: absolute;
		inset: 0;
		display: block;
		width: 100%;
		height: 100%;
		cursor: grab;
		touch-action: none;
	}

	/* What floats over the field. */
	.glass {
		box-sizing: border-box;
		border: 1px solid var(--gf-bd);
		background: var(--gf-panel);
		-webkit-backdrop-filter: blur(18px) saturate(1.2);
		backdrop-filter: blur(18px) saturate(1.2);
	}
	.ibtn {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--gf-mut);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.ibtn:hover {
		background: var(--gf-wash);
		transition-duration: var(--motion-hover-in);
	}
	.appearance {
		position: absolute;
		top: 20px;
		right: 20px;
		border: 1px solid var(--gf-bd);
		background: var(--gf-panel);
	}
	.appearance.new {
		right: 64px;
	}

	.legend {
		position: absolute;
		top: 20px;
		left: 20px;
		width: 236px;
		max-height: calc(100% - 120px);
		overflow-y: auto;
		padding: 8px 6px;
		border-radius: var(--radius-xl);
	}
	.lgd {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		height: 28px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		color: var(--gf-fg);
		text-align: left;
		cursor: pointer;
		transition:
			opacity 220ms ease,
			background-color var(--motion-hover-out) var(--ease-premium);
	}
	.lgd:hover,
	.lgd.on {
		background: var(--gf-wash);
	}
	.lgd.off {
		opacity: 0.38;
	}
	.lgd .nm {
		min-width: 0;
		overflow: hidden;
		font-family: var(--font-serif);
		font-size: var(--text-label);
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.sq {
		flex: none;
		width: 8px;
		height: 8px;
		border-radius: var(--radius-xs);
	}

	.card {
		position: absolute;
		top: 20px;
		right: 20px;
		width: 320px;
		max-height: calc(100% - 120px);
		overflow-y: auto;
		padding: 20px 20px 16px;
		border-radius: var(--radius-xl);
		color: var(--gf-fg);
		animation: card-in 260ms var(--ease-premium);
	}
	/* On a narrow page the card lies across the field. */
	.card.over {
		left: 16px;
		right: 16px;
		width: auto;
	}
	@keyframes card-in {
		from {
			opacity: 0;
			transform: translateX(10px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.kicker {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}
	.kicker span {
		flex: 1 1 auto;
	}
	.close {
		width: 24px;
		height: 24px;
		margin: -4px -6px -4px 0;
	}
	.ctitle {
		margin: 8px 0 0;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		font-weight: 400;
		line-height: 1.2;
	}
	.cthread {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 12px;
	}
	.tname {
		font-family: var(--font-serif);
		font-size: var(--text-label);
		color: var(--gf-mut);
	}
	.link-like {
		padding: 0;
		border: 0;
		background: none;
		cursor: pointer;
		transition: color var(--motion-hover-out) var(--ease-premium);
	}
	.link-like:hover {
		color: var(--gf-fg);
		transition-duration: var(--motion-hover-in);
	}
	.near-h {
		margin: 16px 0 4px;
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}
	.near-list {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.nb {
		display: flex;
		align-items: center;
		gap: 8px;
		box-sizing: content-box;
		width: 100%;
		height: 30px;
		padding: 0 8px;
		margin: 0 -8px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		font-size: var(--text-small);
		color: var(--gf-fg);
		text-align: left;
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.nb:hover {
		background: var(--gf-wash);
		transition-duration: var(--motion-hover-in);
	}
	.nd {
		flex: none;
		width: 6px;
		height: 6px;
		border-radius: 50%;
	}
	.nb .tx {
		flex: 1 1 auto;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.nb .dt {
		flex: none;
		font-size: var(--text-caption);
		color: var(--gf-mut);
	}
	.card-acts {
		margin-top: 16px;
	}
	.obtn {
		height: 32px;
		padding: 0 16px;
		border: 1px solid var(--gf-bd);
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--gf-fg);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.obtn:hover {
		background: var(--gf-wash);
		transition-duration: var(--motion-hover-in);
	}

	/* One field, four ways to lay it out. */
	.lens {
		position: absolute;
		left: 50%;
		bottom: 22px;
		display: flex;
		padding: 4px;
		border-radius: var(--radius-xl);
		transform: translateX(-50%);
	}
	.lens button {
		position: relative;
		z-index: 1;
		width: 88px;
		height: 30px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--gf-mut);
		cursor: pointer;
		transition: color var(--motion-hover-out) var(--ease-premium);
	}
	.lens button.on {
		color: var(--gf-fg);
	}
	.lens .thumb {
		position: absolute;
		top: 4px;
		left: 4px;
		box-sizing: border-box;
		width: 88px;
		height: 30px;
		border: 1px solid var(--gf-thumb-bd);
		border-radius: var(--radius-md);
		background: var(--gf-thumb);
		transition: transform 320ms var(--ease-premium);
	}

	.pill {
		position: absolute;
		left: 20px;
		bottom: 22px;
		display: flex;
		align-items: center;
		gap: 8px;
		height: 34px;
		padding: 0 16px 0 12px;
		border-radius: var(--radius-lg);
		font: inherit;
		font-size: var(--text-small);
		color: var(--gf-fg);
		cursor: pointer;
	}

	.key {
		position: absolute;
		right: 22px;
		bottom: 30px;
		display: flex;
		gap: 16px;
		font-size: var(--text-caption);
		color: var(--gf-mut);
		pointer-events: none;
	}
	.key > span {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.km {
		box-sizing: border-box;
		border-radius: 50%;
	}
	.km.ready {
		width: 8px;
		height: 8px;
		background: var(--gf-acc);
	}
	.km.ring {
		width: 9px;
		height: 9px;
		border: 1.3px solid var(--gf-fg);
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

	@media (prefers-reduced-motion: reduce) {
		.graph,
		.ibtn,
		.lgd,
		.nb,
		.obtn,
		.link-like,
		.lens button,
		.lens .thumb {
			transition: none;
		}
		.card {
			animation: none;
		}
	}
</style>
