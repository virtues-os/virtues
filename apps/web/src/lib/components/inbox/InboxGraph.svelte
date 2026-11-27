<script lang="ts">
	/**
	 * The Inbox as a field of points. Each thing in the Inbox is a point in
	 * its thread's color, and the threads are the only color on the page.
	 * The control at the bottom lays the same points out four ways (threads,
	 * time, people, places), and each point moves from where one layout puts
	 * it to where the next one does. The layouts are in lib/inbox/graph.
	 *
	 * Choose a point and a card shows it with the things it is linked to
	 * (lib/inbox/graph-links), with a line drawn to each. A thread in the
	 * list at the top left shows that thread alone. Any point can be dragged
	 * to untangle a knot, and stays there in that layout until you put
	 * everything back.
	 */
	import { untrack } from 'svelte';
	import { Button, IconButton, TextAction } from '$lib';
	import type { ProjectSummary } from '$lib/api/client';
	import Segmented from '$lib/components/Segmented.svelte';
	import { LENSES, LENS_LABEL, NARROW_FIELD, fieldLayout, threadGroups, type Lens, type Point } from '$lib/inbox/graph';
	import { NO_THREAD } from '$lib/inbox/items';
	import { linkedTo } from '$lib/inbox/graph-links';
	import type { InboxItem } from '$lib/inbox/items';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { subjectName } from '$lib/tasks/homes';
	import { fade, fly } from '$lib/utils/transitions';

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
	function setLens(l: Lens) {
		ownLens = l;
		onLens?.(l);
	}
	const lensOptions = LENSES.map((value) => ({ value, label: LENS_LABEL[value] }));

	const threadName = (p: Pick<ProjectSummary, 'name'>) => p.name || 'Untitled thread';
	const threadIdOf = (it: InboxItem) => threadOf(it)?.id ?? null;
	/** Every thread a point is drawn in, active or not, by id. */
	const threadById = $derived.by(() => {
		const map = new Map(threads.map((p) => [p.id, p]));
		for (const it of items) {
			const p = threadOf(it);
			if (p && !map.has(p.id)) map.set(p.id, p);
		}
		return map;
	});
	const colorOf = (id: string | null | undefined) => {
		const p = id ? threadById.get(id) : undefined;
		return p ? projectColor(p) : 'var(--color-foreground-subtle)';
	};

	const groupInput = $derived({
		items,
		threadIdOf,
		threadOrder: threads.map((p) => p.id),
		threadName: (id: string) => {
			const p = threadById.get(id);
			return p ? threadName(p) : NO_THREAD;
		},
	});
	/** The threads that have a point, for the list at the top left. */
	const legend = $derived(
		threadGroups(groupInput)
			.filter((g) => g.thread)
			.map((g) => ({ id: g.thread!, name: g.name, color: colorOf(g.thread) })),
	);
	/** The thread shown alone, or null for all of them. */
	let iso = $state<string | null>(null);
	$effect(() => {
		if (iso && !legend.some((t) => t.id === iso)) iso = null;
	});

	// ── the field and its layout ───────────────────────────────────────────
	let w = $state(0);
	let h = $state(0);
	const chosen = $derived(picked ? (items.find((it) => it.key === picked) ?? null) : null);
	const wideEnough = $derived(w >= 900);
	const legendShown = $derived(wideEnough && legend.length > 0);
	/**
	 * Room kept on each side for what floats over the field. The card lies
	 * over the field, so choosing a point does not lay the field out again.
	 */
	const pad = $derived({ l: legendShown ? 276 : 24, r: 24, t: 32, b: 88 });
	/** The card's left edge on a wide page, and the space kept clear of it. */
	const CARD_EDGE = 364;
	const layout = $derived(
		fieldLayout(lens, {
			...groupInput,
			nameOf: subjectName,
			box: { w: Math.max(0, w - pad.l - pad.r), h: Math.max(0, h - pad.t - pad.b) },
		}),
	);
	/**
	 * How far the field moves left so the chosen point is not under the
	 * card. Only a point the card would cover moves the field.
	 */
	const shift = $derived.by(() => {
		const p = chosen && wideEnough ? layout.points[chosen.key] : undefined;
		const edge = w - CARD_EDGE - 24;
		if (!p || p.x + pad.l <= edge) return 0;
		// Never so far that the leftmost point slides under the legend or off the page.
		const xs = Object.values(layout.points).map((q) => q.x);
		const room = xs.length ? Math.min(...xs) : 0;
		return Math.max(edge - (p.x + pad.l), -room);
	});
	const target = $derived(Object.fromEntries(Object.entries(layout.points).map(([k, p]) => [k, { x: p.x + pad.l + shift, y: p.y + pad.t }])));

	// ── moving between layouts ─────────────────────────────────────────────
	// Each point travels on its own short delay, so the field turns over
	// rather than jumping as one. A new layout takes a little over a second;
	// a resize or a new thing settles in a moment.
	const LENS_MS = 1100;
	const SETTLE_MS = 320;
	const SPREAD = 0.35;
	/** Where each point is drawn now. */
	let shown = $state.raw<Record<string, Point>>({});
	let lastLens: Lens | null = null;
	const delayOf = (key: string) => {
		let n = 0;
		for (let i = 0; i < key.length; i++) n = (n * 31 + key.charCodeAt(i)) | 0;
		return ((n >>> 0) % 1000) / 1000;
	};
	const ease = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

	$effect(() => {
		const to = target;
		const lensChanged = lastLens !== null && lastLens !== lens;
		lastLens = lens;
		let raf = 0;
		untrack(() => {
			const before = shown;
			const first = Object.keys(before).length === 0;
			if (reducedMotion() || Object.keys(to).length === 0) {
				shown = to;
				return;
			}
			// On first draw the points open out from the middle of the field.
			const middle = { x: pad.l + (w - pad.l - pad.r) / 2, y: pad.t + (h - pad.t - pad.b) / 2 };
			const from: Record<string, Point> = {};
			for (const k in to) from[k] = before[k] ?? (first ? middle : to[k]);
			const staggered = first || lensChanged;
			const dur = staggered ? LENS_MS : SETTLE_MS;
			const t0 = performance.now();
			// The points start from where they are, before the first frame is painted.
			shown = from;
			const tick = (t: number) => {
				const k = (t - t0) / dur;
				const next: Record<string, Point> = {};
				for (const key in to) {
					const d = staggered ? delayOf(key) * SPREAD : 0;
					const e = ease(Math.min(1, Math.max(0, (k - d) / (1 - (staggered ? SPREAD : 0)))));
					next[key] = { x: from[key].x + (to[key].x - from[key].x) * e, y: from[key].y + (to[key].y - from[key].y) * e };
				}
				shown = next;
				if (k < 1) raf = requestAnimationFrame(tick);
				else shown = to;
			};
			raf = requestAnimationFrame(tick);
		});
		return () => cancelAnimationFrame(raf);
	});

	/** Where you dragged a point to, by layout and key. It stays there until you put everything back. */
	let moved = $state<Record<string, Point>>({});
	const anyMoved = $derived(Object.keys(moved).some((k) => k.startsWith(`${lens}:`)));
	const at = (key: string): Point | undefined => moved[`${lens}:${key}`] ?? shown[key] ?? target[key];

	// ── what is chosen ─────────────────────────────────────────────────────
	const linked = $derived(chosen ? linkedTo(chosen, items, threadIdOf) : []);
	const near = $derived(new Set(linked.map((l) => l.item.key)));
	let hovered = $state<string | null>(null);

	/**
	 * A pick made in this view moves focus to the card's heading, so the
	 * keyboard reaches the card next and does not fall to the page when the
	 * linked row you pressed leaves the list. A pick made elsewhere leaves
	 * focus where it is.
	 */
	let cardHead = $state<HTMLElement | null>(null);
	let focusCard = false;
	function choose(key: string) {
		// The point already chosen does not change the card, so focus it now.
		if (key === picked) cardHead?.focus({ preventScroll: true });
		else focusCard = true;
		onPick(key);
	}
	$effect(() => {
		void chosen;
		const want = focusCard;
		// The request is for this pick only; a later J or K never pulls focus.
		focusCard = false;
		if (want && cardHead) cardHead.focus({ preventScroll: true });
	});
	const hoveredItem = $derived(hovered && hovered !== picked ? (items.find((it) => it.key === hovered) ?? null) : null);
	const dimmed = (it: InboxItem) => iso !== null && threadIdOf(it) !== iso;
	const clip = (s: string, n = 44) => (s.length > n ? `${s.slice(0, n - 2).trimEnd()}…` : s);
	const kicker = (it: InboxItem) => (it.kind === 'needs' ? it.meta : `${it.kind === 'insight' ? 'Insight' : 'Task'} · ${it.meta}`);

	// ── dragging a point ───────────────────────────────────────────────────
	let field = $state<HTMLElement | null>(null);
	let drag = $state<{ key: string; fromX: number; fromY: number; x: number; y: number; moving: boolean } | null>(null);
	/** A drag ends in a click on whatever is under the pointer. That click is not a choice. */
	let justDragged = false;

	function down(e: PointerEvent) {
		// A new press starts clean, so an old drag that ended without a click cannot swallow this one.
		justDragged = false;
		if (e.button !== 0 || !(e.target instanceof Element)) return;
		const key = e.target.closest<HTMLElement>('[data-key]')?.dataset.key;
		const p = key ? at(key) : undefined;
		if (!key || !p) return;
		drag = { key, fromX: e.clientX, fromY: e.clientY, x: p.x, y: p.y, moving: false };
	}

	function move(e: PointerEvent) {
		if (!drag || !field) return;
		const dx = e.clientX - drag.fromX;
		const dy = e.clientY - drag.fromY;
		// A few pixels of travel is still a click.
		if (!drag.moving && Math.hypot(dx, dy) < 4) return;
		if (!drag.moving) {
			drag.moving = true;
			field.setPointerCapture(e.pointerId);
		}
		const clamp = (v: number, max: number) => Math.min(max - 8, Math.max(8, v));
		moved = { ...moved, [`${lens}:${drag.key}`]: { x: clamp(drag.x + dx, w), y: clamp(drag.y + dy, h) } };
	}

	function up() {
		justDragged = !!drag?.moving;
		drag = null;
	}

	function click(e: MouseEvent) {
		if (justDragged) {
			justDragged = false;
			e.stopPropagation();
			e.preventDefault();
			return;
		}
		// A click on the open field lets go of what is chosen.
		if (e.target instanceof Element && !e.target.closest('[data-key]')) onRest?.();
	}

	function putBack() {
		moved = Object.fromEntries(Object.entries(moved).filter(([k]) => !k.startsWith(`${lens}:`)));
	}
</script>

<div class="graph" bind:clientWidth={w} bind:clientHeight={h}>
	{#if items.length === 0}
		<div class="empty">
			<h2 class="h2">Nothing to draw yet.</h2>
			<p class="para">Each task, and each thing your server notices, becomes a point here, grouped by thread.</p>
			<div class="empty-acts">
				{#if onNew}<Button variant="primary" onclick={onNew}>New task</Button>{/if}
				<TextAction onclick={() => windowShellStore.openTabFromRoute('/sources', { focusExisting: true })}>Add a source</TextAction>
			</div>
		</div>
	{:else}
		<svg class="lines" width={w} height={h} aria-hidden="true">
			{#if layout.floor && lens === 'places'}
				<line class="floor" x1={layout.floor.x1 + pad.l + shift} y1={layout.floor.y + pad.t} x2={layout.floor.x2 + pad.l + shift} y2={layout.floor.y + pad.t} in:fade />
			{/if}
			{#if chosen}
				{@const a = at(chosen.key)}
				{#each linked as l (l.item.key)}
					{@const b = at(l.item.key)}
					{#if a && b}<line class="link" x1={a.x} y1={a.y} x2={b.x} y2={b.y} />{/if}
				{/each}
			{/if}
		</svg>

		{#each layout.labels as l (`${lens}:${l.key}`)}
			<span
				class="label {l.tone}"
				class:small={w - pad.l - pad.r < NARROW_FIELD}
				class:faint={iso !== null && l.thread !== iso && lens === 'threads'}
				style:left="{l.x + pad.l + shift}px"
				style:top="{l.y + pad.t}px"
				style:max-width={l.width ? `${l.width}px` : undefined}
				aria-hidden="true"
				in:fade
				out:fade
			>
				{#if l.thread}<span class="sq" style:background={colorOf(l.thread)}></span>{/if}<span class="lt">{l.text}</span>
			</span>
		{/each}

		<!-- The legend and the card come before the points, so the keyboard reaches them first. -->
		{#if legendShown}
			<div class="panel legend" role="group" aria-label="Show one thread">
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

		{#if chosen}
			{@const home = threadOf(chosen)}
			<aside class="panel card" class:over={!wideEnough} aria-label="The chosen thing" in:fly={{ x: 10 }}>
				<div class="kicker">
					<span>{kicker(chosen)}</span>
					{#if onRest}<IconButton icon="mynaui:x" label="Close" size="nested" onclick={onRest} />{/if}
				</div>
				<h3 class="ctitle" tabindex="-1" bind:this={cardHead}>{chosen.title}</h3>
				<div class="cthread">
					<span class="sq" style:background={colorOf(home?.id)}></span>
					{#if home && onThread}
						<button type="button" class="tname link-like" onclick={() => onThread?.(home.id)}>{threadName(home)}</button>
					{:else}
						<span class="tname">{home ? threadName(home) : NO_THREAD}</span>
					{/if}
				</div>
				{#if linked.length}
					<p class="near-h">Linked to this</p>
					<ul class="near-list">
						{#each linked as l (l.item.key)}
							<li>
								<button type="button" class="nb" onclick={() => choose(l.item.key)}>
									<span class="nd" style:background={colorOf(threadIdOf(l.item))}></span>
									<span class="tx">{l.item.title}</span>
									<span class="dt">{l.item.meta}</span>
								</button>
							</li>
						{/each}
					</ul>
				{/if}
				{#if onOpen}
					<div class="card-acts"><Button variant="secondary" onclick={() => chosen && onOpen?.(chosen.key)}>Open</Button></div>
				{/if}
			</aside>
		{/if}

		<!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
		<div
			class="field"
			class:dragging={drag?.moving}
			bind:this={field}
			onpointerdown={down}
			onpointermove={move}
			onpointerup={up}
			onpointercancel={up}
			onclickcapture={click}
		>
			{#each items as it (it.key)}
				{@const p = at(it.key)}
				{#if p}
					<button
						type="button"
						class="pt {it.kind}"
						class:on={it.key === picked}
						class:near={near.has(it.key)}
						class:dim={dimmed(it)}
						style:--c={colorOf(threadIdOf(it))}
						style:transform="translate({p.x}px, {p.y}px) translate(-50%, -50%)"
						data-key={it.key}
						aria-label={it.title}
						aria-pressed={it.key === picked}
						onclick={() => choose(it.key)}
						onmouseenter={() => (hovered = it.key)}
						onmouseleave={() => (hovered = null)}
						onfocus={() => (hovered = it.key)}
						onblur={() => (hovered = null)}
					></button>
				{/if}
			{/each}
		</div>

		{#each [chosen, hoveredItem] as it, i (i)}
			{@const p = it ? at(it.key) : undefined}
			{#if it && p}
				<span class="tag" class:strong={i === 0} style:left="{p.x + 14}px" style:top="{p.y}px" aria-hidden="true">{clip(it.title)}</span>
			{/if}
		{/each}


		<p class="hint">
			{#if anyMoved}
				<TextAction onclick={putBack}>Put everything back</TextAction>
			{:else if wideEnough}
				Drag a point to move it.
			{/if}
		</p>

		{#if wideEnough}
			<div class="key" aria-hidden="true">
				<span><span class="km needs"></span>Ready for you</span>
				<span><span class="km task"></span>Task</span>
				<span><span class="km insight"></span>Insight</span>
			</div>
		{/if}
	{/if}

	<div class="lens">
		<Segmented value={lens} options={lensOptions} label="Arrange by" onchange={setLens} />
	</div>
</div>

<style>
	.graph {
		position: relative;
		flex: 1 1 auto;
		width: 100%;
		height: 100%;
		min-height: 480px;
		overflow: hidden;
		background: var(--color-page);
		color: var(--color-foreground);
	}

	.lines {
		position: absolute;
		inset: 0;
		pointer-events: none;
	}
	.lines .link {
		stroke: var(--color-foreground-subtle);
		stroke-width: 1;
	}
	.lines .floor {
		stroke: var(--color-border-subtle);
		stroke-width: 1;
	}

	/* A group's name, or a heading on the time axis. */
	.label {
		position: absolute;
		z-index: 1;
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 0 4px;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--color-page) 88%, transparent);
		font-family: var(--font-serif);
		font-size: var(--text-label);
		line-height: 20px;
		white-space: nowrap;
		color: var(--color-foreground);
		transform: translate(-50%, -50%);
		pointer-events: none;
		transition: opacity var(--motion-state) var(--ease-premium);
	}
	.label .lt {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.label.axis {
		font-family: var(--font-sans);
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	/* On a narrow field names are drawn smaller, as settleLabels measures them. */
	.label.small {
		font-size: var(--text-small);
		line-height: 18px;
	}
	.label.faint {
		opacity: 0.25;
	}
	.sq {
		flex: none;
		width: 8px;
		height: 8px;
		border-radius: var(--radius-sm);
	}

	.field {
		position: absolute;
		inset: 0;
		z-index: 2;
		touch-action: none;
	}
	.field.dragging {
		cursor: grabbing;
	}

	/* A point. The transform puts its top left corner on its place, then centers it there. */
	.pt {
		position: absolute;
		top: 0;
		left: 0;
		box-sizing: border-box;
		width: 10px;
		height: 10px;
		padding: 0;
		border: 0;
		border-radius: 50%;
		background: var(--c);
		cursor: pointer;
		transition: opacity var(--motion-state) var(--ease-premium);
	}
	/* What your server noticed is a ring in its thread's color. */
	.pt.insight {
		width: 12px;
		height: 12px;
		border: 2px solid var(--c);
		background: var(--color-page);
	}
	/* What waits on you is in the accent, with a slow ring around it. */
	.pt.needs {
		background: var(--color-primary);
	}
	.pt.needs::before {
		content: '';
		position: absolute;
		inset: -1px;
		border: 1px solid var(--color-primary);
		border-radius: 50%;
		animation: ripple 2.4s var(--ease-premium) infinite;
		pointer-events: none;
	}
	.pt::after {
		content: '';
		position: absolute;
		inset: -5px;
		border: 1px solid transparent;
		border-radius: 50%;
		pointer-events: none;
		transition: border-color var(--motion-hover-out) var(--ease-premium);
	}
	.pt:hover::after {
		border-color: var(--color-foreground-muted);
		transition-duration: var(--motion-hover-in);
	}
	.pt.near::after {
		border-color: var(--color-foreground-subtle);
	}
	.pt.on::after {
		inset: -6px;
		border: 1.5px solid var(--color-foreground);
	}
	.pt.dim {
		opacity: 0.15;
		pointer-events: none;
	}
	.field.dragging .pt {
		cursor: grabbing;
	}
	@keyframes ripple {
		from {
			opacity: 0.6;
			transform: scale(1);
		}
		to {
			opacity: 0;
			transform: scale(3);
		}
	}

	/* The name of the point you chose or point at. */
	.tag {
		position: absolute;
		z-index: 3;
		padding: 0 4px;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--color-page) 88%, transparent);
		font-size: var(--text-small);
		line-height: 20px;
		white-space: nowrap;
		color: var(--color-foreground-muted);
		transform: translateY(-50%);
		pointer-events: none;
	}
	.tag.strong {
		color: var(--color-foreground);
	}

	/* What floats over the field. */
	.panel {
		position: absolute;
		z-index: 4;
		box-sizing: border-box;
		border: 1px solid var(--color-border-subtle);
		border-radius: var(--radius-lg);
		background: color-mix(in srgb, var(--color-surface) 92%, transparent);
	}

	.legend {
		top: 20px;
		left: 20px;
		width: 236px;
		max-height: calc(100% - 128px);
		overflow-y: auto;
		padding: 8px 6px;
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
		color: var(--color-foreground);
		text-align: left;
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			opacity var(--motion-state) var(--ease-premium);
	}
	.lgd:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.lgd.on {
		background: var(--active-bg);
	}
	.lgd.off {
		opacity: 0.4;
	}
	.lgd .nm {
		min-width: 0;
		overflow: hidden;
		font-family: var(--font-serif);
		font-size: var(--text-label);
		white-space: nowrap;
		text-overflow: ellipsis;
	}

	.card {
		top: 20px;
		right: 20px;
		width: 320px;
		max-height: calc(100% - 128px);
		overflow-y: auto;
		padding: 16px 16px 16px 20px;
	}
	/* On a narrow page the card lies over the field. */
	.card.over {
		left: 16px;
		right: 16px;
		width: auto;
	}
	.kicker {
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: 20px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.kicker span {
		flex: 1 1 auto;
	}
	.ctitle {
		margin: 8px 0 0;
		font-family: var(--font-serif);
		font-size: var(--md-h2-size);
		font-weight: 400;
		line-height: 1.25;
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
		color: var(--color-foreground-muted);
	}
	.link-like {
		padding: 0;
		border: 0;
		background: none;
		cursor: pointer;
		transition: color var(--motion-hover-out) var(--ease-premium);
	}
	.link-like:hover {
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.near-h {
		margin: 20px 0 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.near-list {
		margin: 0 -8px;
		padding: 0;
		list-style: none;
	}
	.nb {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		height: 32px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground);
		text-align: left;
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.nb:hover {
		background: var(--hover-bg);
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
		color: var(--color-foreground-muted);
	}
	.card-acts {
		margin-top: 16px;
	}

	.lens {
		position: absolute;
		z-index: 4;
		left: 50%;
		bottom: 24px;
		transform: translateX(-50%);
	}
	.hint {
		position: absolute;
		z-index: 4;
		left: 24px;
		bottom: 32px;
		margin: 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.key {
		position: absolute;
		z-index: 4;
		right: 24px;
		bottom: 32px;
		display: flex;
		gap: 16px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.key > span {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.km {
		box-sizing: border-box;
		width: 8px;
		height: 8px;
		border-radius: 50%;
	}
	.km.needs {
		background: var(--color-primary);
	}
	.km.task {
		background: var(--color-foreground-muted);
	}
	.km.insight {
		width: 10px;
		height: 10px;
		border: 2px solid var(--color-foreground-muted);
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
		.pt,
		.pt::after,
		.label,
		.lgd,
		.nb,
		.link-like {
			transition: none;
		}
		.pt.needs::before {
			animation: none;
			opacity: 0;
		}
	}
</style>
