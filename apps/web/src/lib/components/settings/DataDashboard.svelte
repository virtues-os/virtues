<script lang="ts">
	/**
	 * The Data dashboard: each source as a line into your server, what your
	 * server holds by domain, and the models and links that read from it.
	 *
	 * Every number is one the server counts: arrivals per source and day,
	 * totals per stream, AI calls per model, and shared links. A stop is one
	 * source's records in one domain, and it opens that source's page.
	 *
	 * The 3D view tilts the same drawing and adds time: each stop stands a bar
	 * for each day, and the server becomes a stack with one slab per domain,
	 * as thick as its share of the records. Labels turn back to face you.
	 */
	import { onMount } from 'svelte';
	import SettingsPage from './SettingsPage.svelte';
	import LoadError from './LoadError.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import {
		getStreamHealth,
		listPublications,
		listRuns,
		listSkills,
		listSourceCatalog,
		type Publication,
		type Skill,
		type SkillRun,
		type SourceCatalogItem,
		type StreamDays,
	} from '$lib/api/client';
	import {
		OTHER_LINE,
		RANGES,
		WINDOW_DAYS,
		fold,
		getArrivals,
		getModelCalls,
		lastWrite,
		latestArrivals,
		roleCalls,
		shape,
		stand,
		type Bar,
		type Line,
		type ModelCalls,
		type RangeDays,
		type Stop,
		type StreamHealthRow,
	} from '$lib/data/dashboard';
	import { DEFAULT_ASSISTANT_NAME } from '$lib/settings';
	import { openSettingsPage } from '$lib/settings/focus';
	import { modelSlots } from '$lib/stores/modelSlots.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { relativeTime } from '$lib/skills/palette';

	let range = $state<`${RangeDays}`>('1');
	let dim = $state<'2d' | '3d'>('2d');
	const DIMS = [
		{ value: '2d', label: '2D' },
		{ value: '3d', label: '3D' },
	] as const;
	const days = $derived(Number(range) as RangeDays);
	const phrase = $derived(RANGES.find((r) => r.value === range)?.phrase ?? '');

	let health = $state<StreamHealthRow[]>([]);
	let arrivals = $state<StreamDays[]>([]);
	let catalog = $state<SourceCatalogItem[]>([]);
	let runs = $state<SkillRun[]>([]);
	let skills = $state<Skill[]>([]);
	let links = $state<Publication[]>([]);
	let calls = $state<ModelCalls[] | null>(null);
	let loaded = $state(false);
	let error = $state<string | null>(null);

	const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

	/** The newest run that wrote records, as of the last look at the runs.
	 *  Undefined until the first look, which the first read of the counts covers. */
	let lastSeen: string | null | undefined;

	async function loadCounts() {
		try {
			const [h, d] = await Promise.all([getStreamHealth(), getArrivals()]);
			health = h;
			arrivals = d.streams;
			error = null;
			loaded = true;
		} catch (e) {
			if (!loaded) error = message(e);
		}
	}

	/**
	 * The cheap half of the page: the recent runs. The counts cost the server
	 * a pass over every data table, so they are read again only when a run
	 * has written records since the last read.
	 */
	async function loadRuns() {
		try {
			runs = await listRuns({ limit: 100 });
		} catch {
			// The page stands without its latest arrivals.
			return;
		}
		const mark = lastWrite(runs);
		if (lastSeen !== undefined && mark !== lastSeen) void loadCounts();
		lastSeen = mark;
	}

	async function load() {
		// Each of these fails alone, so a server without one still shows the rest.
		void listSourceCatalog().then((v) => (catalog = v), () => {});
		void listSkills().then((v) => (skills = v), () => {});
		void listPublications().then((v) => (links = v), () => {});
		await Promise.all([loadCounts(), loadRuns()]);
	}

	onMount(() => {
		void load();
		void modelSlots.load();
		void modelSlots.loadPlan();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') void loadRuns();
		}, 30_000);
		return () => clearInterval(timer);
	});

	$effect(() => {
		const d = days;
		calls = null;
		getModelCalls(d)
			.then((v) => {
				if (d === days) calls = v;
			})
			.catch(() => {
				// A server without the route shows the models with no counts.
			});
	});

	const data = $derived(shape(health, arrivals, catalog, days));

	const fmt = (n: number) => n.toLocaleString('en-US');
	const short = (n: number) =>
		n >= 1e6 ? `${(n / 1e6).toFixed(2)}M` : n >= 1e4 ? `${Math.round(n / 1e3)}K` : fmt(n);
	const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

	// Shared links: the ones still open, and the ones made in the range.
	const liveLinks = $derived(
		links.filter((l) => !l.revoked_at && (!l.expires_at || new Date(l.expires_at) > new Date()))
	);
	const linksInRange = $derived.by(() => {
		// Whole days, today included, as the arrivals are counted.
		const since = new Date();
		since.setHours(0, 0, 0, 0);
		since.setDate(since.getDate() - (days - 1));
		return liveLinks.filter((l) => new Date(l.created_at) >= since).length;
	});

	const latest = $derived(latestArrivals(runs, skills));

	const models = $derived.by(() => {
		if (!modelSlots.loaded) return [];
		const roles = modelSlots.slots.map((slot) => ({
			key: slot.key,
			model: modelSlots.inUse(slot.key),
			onPlan: slot.language && modelSlots.plan === 'answering',
		}));
		const counts = calls ? roleCalls(calls, roles) : null;
		return modelSlots.slots.map((slot) => {
			const count = counts?.get(slot.key) ?? null;
			const said = count ? `${fmt(count.calls)} ${count.calls === 1 ? 'call' : 'calls'} ${phrase}` : '';
			return {
				key: slot.key,
				label: slot.label,
				model: modelSlots.nameInUse(slot.key),
				calls: count ? count.calls : null,
				// Two roles on one model show the model's count, and say so.
				count: count?.of === 'model' ? `${said} on this model` : said,
				// The card's line has room for about 28 characters.
				short: count?.of === 'model' ? `This model: ${fmt(count.calls)} ${phrase}` : said,
			};
		});
	});

	function openSource(id: string, name: string) {
		windowShellStore.navigate(`/sources/${id}`, { label: name });
	}
	const openSettings = (route: string) => openSettingsPage(route, DEFAULT_ASSISTANT_NAME);
	/** A line's own page: its source, or every stream for the line that has none. */
	function openLine(id: string, name: string) {
		if (id === OTHER_LINE) openSettings('/virtues/data/streams');
		else openSource(id, name);
	}

	// --- The drawing -------------------------------------------------------

	let width = $state(0);
	/** The least width the drawing's layout needs. */
	const DRAWN_W = 1040;
	// Under 860px the drawing would shrink past reading, so the page is a list.
	const compact = $derived(mobileLayout.isMobile || (width > 0 && width < 860));
	const W = $derived(Math.max(DRAWN_W, width));
	/** A page narrower than the layout shows the drawing smaller, whole. */
	const fit = $derived(width > 0 ? Math.min(1, width / DRAWN_W) : 1);
	const three = $derived(dim === '3d' && !compact);
	/** How many days a stop's bars cover in 3D: the range, and a week for Today. */
	const barDays = $derived(days === 30 ? 30 : 7);

	const X0 = 160;
	const SERVER_W = 208;
	/** The room right of the server: the line out, its one stop and its title. */
	const OUT_W = 340;
	/** The least room a stop's label needs. */
	const STOP_MIN = 84;

	/** `h` is how far the stop's tallest bar stands off the page. */
	type Placed = Stop & { x: number; h: number; bars: Bar[] };

	interface Row {
		id: string;
		name: string;
		status: string;
		count: number;
		y: number;
		path: string;
		weight: number;
		flowing: boolean;
		quiet: boolean;
		stops: Placed[];
		ghosts: { id: string; name: string; x: number }[];
	}

	const weight = (v: number) => clamp(1.3 + 0.75 * Math.log10(v + 1), 1.6, 4.4);


	const g = $derived.by(() => {
		const n = data.lines.length + (data.quiet.length ? 1 : 0);
		const gap = n > 1 ? clamp(Math.floor(440 / (n - 1)), 64, 100) : 0;
		const span = (n - 1) * gap;
		const serverH = 122 + Math.max(data.domains.length, 0) * 22 + (data.domains.length ? 14 : 0);
		const center = Math.max(60 + span / 2, 8 + serverH / 2);
		const top = center - span / 2;
		const sy = center - serverH / 2;
		// One line leaves and many arrive, so the server sits right of center.
		const right = W - OUT_W;
		const left = right - SERVER_W;
		const mid = left + SERVER_W / 2;
		const spread = Math.min(1, (serverH - 56) / Math.max(span, 1));

		const place = (i: number, count: number) => {
			const y0 = top + i * gap;
			const y1 = center + (y0 - center) * spread;
			const dy = Math.abs(y1 - y0);
			const start = X0 + 44;
			const end = left - 36 - dy - 30;
			const fits = Math.max(1, Math.floor((end - start) / STOP_MIN) + 1);
			const shown = Math.min(count, fits);
			const step = shown > 1 ? Math.min((end - start) / (shown - 1), 112) : 0;
			return { y0, path: `M${X0} ${y0}H${left - 36 - dy}L${left - 36} ${y1}H${left}`, start, step, fits };
		};

		const rows: Row[] = data.lines.map((line: Line, i) => {
			const p = place(i, line.stops.length);
			const stops = fold(line.stops, p.fits, line.id);
			return {
				id: line.id,
				name: line.name,
				status: line.count ? `${fmt(line.count)} ${phrase}` : `Nothing ${phrase}`,
				count: line.count,
				y: p.y0,
				path: p.path,
				weight: weight(line.count),
				flowing: line.today > 0,
				quiet: false,
				stops: stops.map((s, j) => ({ ...s, x: p.start + j * p.step, ...stand(s, barDays) })),
				ghosts: [],
			};
		});
		if (data.quiet.length) {
			const fits = place(data.lines.length, data.quiet.length).fits;
			const shown = data.quiet.slice(0, fits);
			const p = place(data.lines.length, shown.length);
			rows.push({
				id: 'more',
				name: data.quiet.length === 1 ? 'One more source' : `${data.quiet.length} more sources`,
				status: `Nothing in ${WINDOW_DAYS} days`,
				count: 0,
				y: p.y0,
				path: p.path,
				weight: 0,
				flowing: false,
				quiet: true,
				stops: [],
				ghosts: shown.map((q, j) => ({ ...q, x: p.start + j * p.step })),
			});
		}

		const lastY = rows.length ? rows[rows.length - 1].y : center;
		const base = Math.max(sy + serverH, lastY + 44);
		const cardTop = base + 96;
		// The cards sit under the server, moved left only as far as the page needs.
		const m = models.length;
		const pitch = Math.min(200, (W - 176) / Math.max(m - 1, 1));
		const reach = (m - 1) / 2;
		const group = clamp(mid, 88 + reach * pitch, W - 88 - reach * pitch);
		const ends = models.map((_, i) => ({ cx: group + (i - reach) * pitch, sx: mid + (i - reach) * 28 }));
		// A wire that runs left turns at a higher level than the wire to its
		// right, and the reverse for one that runs right, so no two cross.
		const level = new Map<number, number>();
		const lefts = ends.map((e, i) => (e.cx < e.sx - 1 ? i : -1)).filter((i) => i >= 0);
		const rights = ends.map((e, i) => (e.cx > e.sx + 1 ? i : -1)).filter((i) => i >= 0).reverse();
		for (const set of [lefts, rights]) set.forEach((i, k) => level.set(i, base + 28 + k * 16));
		const cards = models.map((model, i) => {
			const { cx, sx } = ends[i];
			const lvl = level.get(i);
			const side = Math.sign(cx - sx);
			const turn = Math.min(14, Math.abs(cx - sx) / 2);
			const path =
				lvl === undefined
					? `M${sx} ${sy + serverH}V${cardTop}`
					: `M${sx} ${sy + serverH}V${lvl - turn}L${sx + side * turn} ${lvl}H${cx - side * turn}L${cx} ${lvl + turn}V${cardTop}`;
			return { ...model, x: cx - 88, path, weight: weight(model.calls ?? 0) };
		});

		// The server as a stack: one slab per domain, as thick as its share.
		// A label sits at its slab's middle, and no closer than 13px to the last.
		const kept = data.domains.reduce((a, d) => a + d.total, 0) || 1;
		let z = 0;
		let lastLabel = -99;
		const slabs = data.domains.map((d) => {
			const t = Math.round(4 + (110 * d.total) / kept);
			const lz = Math.max(z + t / 2, lastLabel + 13);
			lastLabel = lz;
			const slab = { id: d.domain.id, name: d.domain.name, color: d.domain.color, amount: short(d.total), t, z, lz };
			z += t;
			return slab;
		});

		return {
			rows,
			cards,
			slabs,
			stackTop: z,
			server: { x: left, y: sy, h: serverH },
			out: { y: center, path: `M${right} ${center}H${W - 150}`, x: right + 76 },
			height: m ? cardTop + 100 : base + 24,
		};
	});

	// The stop under the pointer, and the domain it feeds.
	let hover = $state<{ stop: Placed; row: Row } | null>(null);
	const lit = $derived(hover?.stop.domain?.id ?? null);
	const hoverWeek = $derived(hover ? hover.stop.days.slice(-7) : []);
	const weekMax = $derived(Math.max(...hoverWeek, 1));
</script>

<SettingsPage
	title="Data dashboard"
	lede="What arrives on your server, what it holds, and what reads from it."
	back={{ route: '/virtues/data', label: 'Your data' }}
	width="full"
>
	{#snippet actions()}
		<div class="controls">
			{#if !compact}
				<Segmented value={dim} options={DIMS} label="View" onchange={(v) => (dim = v)} />
			{/if}
			<Segmented value={range} options={RANGES} label="Range" onchange={(v) => (range = v)} />
		</div>
	{/snippet}

	{#if error}
		<LoadError message={`Your server didn't send its counts. ${error}`} onretry={load} />
	{:else if !loaded}
		<p class="status loading">Reading your server's counts…</p>
	{:else}
		<dl class="stats">
			<div><dt>records</dt><dd>{fmt(data.total)}</dd></div>
			<div><dt>{phrase}</dt><dd>{fmt(data.inRange)}</dd></div>
			<div><dt>{data.sources === 1 ? 'source' : 'sources'}</dt><dd>{data.sources}</dd></div>
		</dl>

		<div class="fit" bind:clientWidth={width} style:height={compact ? undefined : `${Math.ceil(g.height * fit)}px`}>
			{#if compact}
				<section class="list" aria-label="Sources">
					{#each data.lines as line (line.id)}
						<button type="button" class="list-line" onclick={() => openLine(line.id, line.name)}>
							<span class="list-name">{line.name}</span>
							<span class="list-count">{line.count ? fmt(line.count) : 'Nothing'} {phrase}</span>
						</button>
						<ul class="list-stops">
							{#each line.stops as stop (stop.key)}
								<li>
									<span class="key" style:background={stop.domain?.color ?? 'var(--color-border-strong)'}></span>
									<span>{stop.label}</span><span class="n" class:none={stop.count === 0}>{stop.count ? fmt(stop.count) : 'None'}</span>
								</li>
							{/each}
						</ul>
					{/each}
				</section>
				{#if data.domains.length}
					<section class="list" aria-label="What your server holds">
						<div class="list-line"><span class="list-name">Your server</span><span class="list-count">{fmt(data.total)} records</span></div>
						<ul class="list-stops">
							{#each data.domains as d (d.domain.id)}
								<li><span class="key" style:background={d.domain.color}></span><span>{d.domain.name}</span><span class="n">{fmt(d.total)}</span></li>
							{/each}
						</ul>
					</section>
				{/if}
				{#if models.length}
					<section class="list" aria-label="Models">
						{#each models as m (m.key)}
							<button type="button" class="list-line" onclick={() => openSettings('/virtues/assistant/spending')}>
								<span class="list-name">{m.label}</span>
								<span class="list-count">{m.model}{m.count ? `, ${m.count}` : ''}</span>
							</button>
						{/each}
					</section>
				{/if}
			{:else}
				<div class="scene" class:three style:width="{W}px" style:height="{g.height}px" style:transform={fit < 1 ? `scale(${fit})` : undefined}>
				{#if latest.length}
					<div class="latest">
						<span class="status">Latest arrivals</span>
						{#each latest as a (a.id)}
							<div class="arrival"><span class="who">{a.name}</span><span class="n">{fmt(a.records)}</span><span class="when">{relativeTime(a.at)}</span></div>
						{/each}
					</div>
				{/if}
				<div class="stage">
					<span class="sheet" aria-hidden="true"></span>
					<svg class="wires" width={W} height={g.height} aria-hidden="true">
						{#each g.rows as row (row.id)}
							<path d={row.path} class="rail" class:ghost={row.quiet} />
							{#if row.count > 0}
								<path d={row.path} class="dots in" class:flow={row.flowing} style:stroke-width="{row.weight}px" />
							{/if}
						{/each}
						<path d={g.out.path} class="rail" class:ghost={!liveLinks.length} />
						{#if liveLinks.length}
							<path d={g.out.path} class="dots out" style:stroke-width="{weight(liveLinks.length)}px" />
						{/if}
						{#each g.cards as card (card.key)}
							<path d={card.path} class="rail" />
							{#if card.calls}
								<path d={card.path} class="dots model flow" style:stroke-width="{card.weight}px" />
							{/if}
						{/each}
					</svg>

					{#each g.rows as row (row.id)}
						<div class="title" style:top="{row.y - 22}px">
							{#if row.quiet}
								<button type="button" class="name link" onclick={() => windowShellStore.navigate('/sources', { label: 'Sources' })}>{row.name}</button>
							{:else}
								<button type="button" class="name link" onclick={() => openLine(row.id, row.name)}>{row.name}</button>
							{/if}
							<span class="status">{row.status}</span>
						</div>
						<span class="end" class:ghost={row.quiet} style:left="{X0}px" style:top="{row.y}px"></span>
						{#each row.stops as stop (stop.key)}
							<button
								type="button"
								class="stop"
								class:empty={stop.count === 0}
								style:left="{stop.x}px"
								style:top="{row.y}px"
								aria-label="{stop.label} from {row.name}, {fmt(stop.count)} {phrase}"
								onmouseenter={() => (hover = { stop, row })}
								onmouseleave={() => (hover = null)}
								onfocus={() => (hover = { stop, row })}
								onblur={() => (hover = null)}
								onclick={() => openLine(row.id, row.name)}
							>
								<span class="ring"></span>
							</button>
							<span class="label" style:left="{stop.x}px" style:top="{row.y}px">
								<span class="what">{stop.label}</span>
								<span class="n" class:none={stop.count === 0}>{stop.count ? fmt(stop.count) : 'None'}</span>
							</span>
							<span class="bars" style:left="{stop.x}px" style:top="{row.y}px" aria-hidden="true">
								{#each stop.bars as b, k (k)}
									<span class="bar" class:empty={b.empty} class:today={b.today} style:left="{b.x - b.w / 2}px" style:width="{b.w}px" style:height="{three ? b.h : 0}px"></span>
								{/each}
							</span>
							<span class="tip" style:left="{stop.x}px" style:top="{row.y}px" style:--z="{stop.h + 4}px" aria-hidden="true">
								<span class="tip-in">
									<span class="what">{stop.label}</span>
									<span class="n" class:none={stop.count === 0}>{stop.count ? fmt(stop.count) : 'None'}</span>
								</span>
							</span>
						{/each}
						{#each row.ghosts as q (q.id)}
							<button type="button" class="stop ghost" style:left="{q.x}px" style:top="{row.y}px" aria-label="Open {q.name}" onclick={() => openSource(q.id, q.name)}>
								<span class="ring"></span>
							</button>
							<span class="label" style:left="{q.x}px" style:top="{row.y}px"><span class="what quiet">{q.name}</span></span>
							<span class="tip" style:left="{q.x}px" style:top="{row.y}px" style:--z="12px" aria-hidden="true">
								<span class="tip-in"><span class="what">{q.name}</span></span>
							</span>
						{/each}
					{/each}

					<div class="stack" style:left="{g.server.x}px" style:top="{g.server.y}px" style:width="{SERVER_W}px" style:height="{g.server.h}px" aria-hidden="true">
						{#each g.slabs as s (s.id)}
							{@const t = three ? s.t : 0}
							{@const z = three ? s.z : 0}
							<span class="face front" style:height="{t}px" style:background="color-mix(in srgb, {s.color} 40%, var(--color-surface))" style:transform="translateZ({z}px) rotateX(90deg)"></span>
							<span class="face side" style:width="{t}px" style:background="color-mix(in srgb, {s.color} 58%, var(--color-surface))" style:transform="translateZ({z}px) rotateY(-90deg)"></span>
							<span class="face top" style:transform="translateZ({z + t}px)"></span>
							<span class="slab-label" class:dim={lit !== null && lit !== s.id} style:--z="{s.lz}px">
								<span class="slab-in"><span class="key" style:background={s.color}></span><span>{s.name}</span><span class="n">{s.amount}</span></span>
							</span>
						{/each}
					</div>

					<div class="server" style:left="{g.server.x}px" style:top="{g.server.y}px" style:width="{SERVER_W}px" style:height="{g.server.h}px" style:--z="{three ? g.stackTop : 0}px">
						<span class="server-name">Your server</span>
						<span class="server-total">{fmt(data.total)}</span>
						<span class="server-unit">records</span>
						{#if data.domains.length}
							<ul class="domains">
								{#each data.domains as d (d.domain.id)}
									<li class:dim={lit !== null && lit !== d.domain.id}>
										<span class="key" style:background={d.domain.color}></span>
										<span class="domain-name">{d.domain.name}</span>
										<span class="n">{short(d.total)}</span>
									</li>
								{/each}
							</ul>
						{/if}
					</div>

					<div class="title right" style:top="{g.out.y - 22}px">
						<button type="button" class="name link" onclick={() => openSettings('/virtues/data/shared')}>The web</button>
						<span class="status">{liveLinks.length ? `${fmt(liveLinks.length)} shared ${liveLinks.length === 1 ? 'link' : 'links'}` : 'Nothing shared'}</span>
					</div>
					<span class="end out" class:ghost={!liveLinks.length} style:left="{W - 150}px" style:top="{g.out.y}px"></span>
					{#if liveLinks.length}
						<button type="button" class="stop out" style:left="{g.out.x}px" style:top="{g.out.y}px" aria-label="Shared links, {linksInRange} new {phrase}" onclick={() => openSettings('/virtues/data/shared')}>
							<span class="ring"></span>
						</button>
						<span class="label" style:left="{g.out.x}px" style:top="{g.out.y}px">
							<span class="what">Shared</span>
							<span class="n" class:none={linksInRange === 0}>{linksInRange ? fmt(linksInRange) : 'None'}</span>
						</span>
						<span class="tip" style:left="{g.out.x}px" style:top="{g.out.y}px" style:--z="4px" aria-hidden="true">
							<span class="tip-in">
								<span class="what">Shared</span>
								<span class="n" class:none={linksInRange === 0}>{linksInRange ? fmt(linksInRange) : 'None'}</span>
							</span>
						</span>
					{/if}

					{#each g.cards as card (card.key)}
						<button type="button" class="model" style:left="{card.x}px" style:top="{g.height - 100}px" onclick={() => openSettings('/virtues/assistant/spending')}>
							<span class="model-slot">{card.label}</span>
							<span class="model-name">{card.model}</span>
							{#if card.short}<span class="status">{card.short}</span>{/if}
						</button>
					{/each}

					{#if hover}
						<div class="card-at" style:left="{hover.stop.x}px" style:top="{hover.row.y}px" style:--z="{hover.stop.h + 14}px">
						<div class="card" class:up={hover.row.y > g.height / 2} style:--dx="{clamp(hover.stop.x - 112, 0, W - 224) - hover.stop.x}px">
							<div class="card-head"><span>{hover.stop.label}</span>{#if hover.stop.domain && hover.stop.domain.name !== hover.stop.label}<span class="status">{hover.stop.domain.name}</span>{/if}</div>
							<div class="card-count"><span class="big">{fmt(hover.stop.count)}</span><span class="status">{phrase}</span></div>
							<div class="week" aria-hidden="true">
								{#each hoverWeek as n, i (i)}
									<span class:today={i === 6} class:zero={n === 0} style:height="{n ? Math.max(3, Math.round((28 * n) / weekMax)) : 1}px"></span>
								{/each}
							</div>
							<div class="week-axis"><span>6 days ago</span><span>Today</span></div>
							{#if hover.stop.streams.length > 1}
								<ul class="card-streams">
									{#each hover.stop.streams.slice(0, 8) as s (s.name)}
										<li><span>{s.label}</span><span class="n">{fmt(s.count)}</span></li>
									{/each}
								</ul>
							{/if}
							{#if hover.row.id !== OTHER_LINE}<span class="status">From {hover.row.name}.</span>{/if}
						</div>
						</div>
					{/if}
				</div>
				<p class="caption" aria-hidden={!three}>Each bar is one day of arrivals. The last {barDays} days are shown, with today on the right.</p>
				</div>
			{/if}
		</div>
	{/if}
</SettingsPage>

<style>
	.stats {
		display: flex;
		gap: 40px;
		margin: 24px 0 8px;
	}
	.stats div {
		display: flex;
		flex-direction: column-reverse;
		gap: 2px;
	}
	.stats dt {
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.stats dd {
		margin: 0;
		font-family: var(--font-serif);
		font-size: 30px;
		line-height: 1;
		font-variant-numeric: lining-nums tabular-nums;
	}

	/* The drawing is cut at this box. It reaches 120px above the drawing, so
	   a top row's card in 3D has room to stand. */
	.fit {
		box-sizing: content-box;
		margin-top: -104px;
		padding-top: 120px;
		overflow: hidden;
		pointer-events: none;
	}
	.fit > :global(*) {
		pointer-events: auto;
	}
	.loading {
		margin-top: 24px;
	}
	.controls {
		display: flex;
		gap: 12px;
	}

	/* The 3D view. The page tilts as one plane; what should stay readable
	   (titles, counts, the hover card) turns back by the same angles, in the
	   same time, so it faces you all the way through the turn. */
	.scene {
		--turn: 0.9s cubic-bezier(0.2, 0.7, 0.2, 1);
		--face: rotateZ(0deg) rotateX(0deg);
		--lift: 0px;
		position: relative;
		transform-origin: 0 0;
		perspective: 2600px;
		perspective-origin: 50% 30%;
	}
	.scene.three {
		--face: rotateZ(24deg) rotateX(-47deg);
		/* A title turns about its middle, so it rises by half its height to
		   keep its second line above the page. */
		--lift: 22px;
	}
	.stage {
		position: absolute;
		inset: 0;
		transform-style: preserve-3d;
		transform-origin: 50% 55%;
		transform: translateY(0) rotateX(0deg) rotateZ(0deg) scale(1);
		transition: transform var(--turn);
	}
	.three .stage {
		transform: translateY(-100px) rotateX(47deg) rotateZ(-24deg) scale(0.8);
	}
	.sheet {
		position: absolute;
		inset: -8px -24px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background:
			radial-gradient(circle, var(--color-border) 1px, transparent 1.4px) 0 0 / 24px 24px,
			var(--color-surface);
		opacity: 0;
		transition: opacity 0.6s;
		pointer-events: none;
	}
	.three .sheet {
		opacity: 1;
	}
	.caption {
		position: absolute;
		left: 0;
		bottom: 0;
		margin: 0;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
		opacity: 0;
		transition: opacity 0.6s;
	}
	.three .caption {
		opacity: 1;
	}

	.bars {
		position: absolute;
		width: 0;
		height: 0;
		transform-style: preserve-3d;
		pointer-events: none;
	}
	.bar {
		position: absolute;
		bottom: 0;
		background: var(--color-primary);
		opacity: 0.42;
		transform-origin: 50% 100%;
		transform: rotateX(-90deg);
		transition: height var(--turn);
	}
	.bar.today {
		opacity: 1;
	}
	/* A day with nothing is a dot on the page. */
	.bar.empty {
		bottom: -2px;
		border-radius: 50%;
		background: var(--color-border-strong);
		opacity: 1;
		transform: none;
	}

	.tip {
		position: absolute;
		width: 0;
		height: 0;
		transform-origin: 0 0;
		transform: translateX(22px) translateZ(0) var(--face);
		opacity: 0;
		pointer-events: none;
		transition:
			transform var(--turn),
			opacity 0.6s;
	}
	.three .tip {
		transform: translateX(22px) translateZ(var(--z)) var(--face);
		opacity: 1;
	}
	.tip-in {
		position: absolute;
		left: 8px;
		bottom: 2px;
		display: flex;
		flex-direction: column;
		line-height: 1.1;
		white-space: nowrap;
	}

	.stack {
		position: absolute;
		transform-style: preserve-3d;
		opacity: 0;
		pointer-events: none;
		transition: opacity 0.6s;
	}
	.three .stack {
		opacity: 1;
	}
	.face {
		position: absolute;
		box-sizing: border-box;
		border: 1px solid color-mix(in srgb, var(--color-foreground) 10%, transparent);
		transition:
			transform var(--turn),
			height var(--turn),
			width var(--turn);
	}
	.face.front {
		left: 0;
		top: 100%;
		width: 100%;
		transform-origin: 50% 0;
	}
	.face.side {
		left: 100%;
		top: 0;
		height: 100%;
		transform-origin: 0 50%;
	}
	.face.top {
		inset: 0;
		background: var(--color-surface);
	}
	.slab-label {
		position: absolute;
		left: calc(100% + 8px);
		top: 100%;
		width: 0;
		height: 0;
		transform-origin: 0 0;
		transform: translateZ(0) var(--face);
		transition:
			transform var(--turn),
			opacity 0.2s;
	}
	.three .slab-label {
		transform: translateZ(var(--z)) var(--face);
	}
	.slab-label.dim {
		opacity: 0.35;
	}
	.slab-in {
		position: absolute;
		left: 0;
		bottom: -8px;
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 11px;
		white-space: nowrap;
	}
	.slab-in .n {
		font-size: 13px;
	}
	.wires {
		position: absolute;
		left: 0;
		top: 0;
		pointer-events: none;
	}
	.wires path {
		fill: none;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.rail {
		stroke: var(--color-border-strong);
		stroke-width: 1px;
	}
	.rail.ghost {
		stroke-dasharray: 4 5;
	}
	.dots {
		stroke-dasharray: 0 10;
	}
	.dots.in {
		stroke: var(--color-primary);
	}
	.dots.out {
		stroke: var(--cat-yellow);
	}
	.dots.model {
		stroke: var(--color-foreground-muted);
	}
	/* Dots move along a line only while records are arriving on it today. */
	.dots.flow {
		animation: flow 2.6s linear infinite;
	}
	@keyframes flow {
		to {
			stroke-dashoffset: -20;
		}
	}

	.title {
		position: absolute;
		left: 0;
		width: 148px;
		display: flex;
		flex-direction: column;
		gap: 2px;
		line-height: 1.2;
	}
	.title {
		transform-origin: 100% 50%;
		transform: translateZ(var(--lift)) var(--face);
		transition: transform var(--turn);
	}
	.three .title {
		align-items: flex-end;
	}
	.title.right {
		left: auto;
		right: 0;
		width: 134px;
		transform-origin: 0 50%;
		align-items: flex-start;
	}
	.name {
		font-family: var(--font-serif);
		font-size: 20px;
		color: var(--color-foreground);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.link {
		padding: 0;
		border: none;
		background: none;
		text-align: left;
		cursor: pointer;
	}
	.status {
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}

	.end {
		position: absolute;
		width: 8px;
		height: 8px;
		margin: -4px 0 0 -4px;
		box-sizing: border-box;
		border-radius: 50%;
		background: var(--color-primary);
	}
	.end.out {
		background: var(--cat-yellow);
	}
	.end.ghost {
		background: var(--color-surface);
		border: 1px dashed var(--color-border-strong);
	}

	.stop {
		position: absolute;
		width: 44px;
		height: 44px;
		margin: -22px 0 0 -22px;
		padding: 0;
		border: none;
		background: none;
		cursor: pointer;
	}
	.ring {
		position: absolute;
		left: 17px;
		top: 17px;
		width: 10px;
		height: 10px;
		box-sizing: border-box;
		border-radius: 50%;
		background: var(--color-surface);
		border: 1.5px solid var(--color-primary);
		transition: transform 0.2s;
	}
	.stop:hover .ring,
	.stop:focus-visible .ring {
		transform: scale(1.25);
	}
	.stop.out .ring {
		border-color: var(--cat-yellow);
	}
	.stop.empty .ring,
	.stop.ghost .ring {
		border: 1.5px dashed var(--color-border-strong);
	}

	.label {
		position: absolute;
		display: flex;
		flex-direction: column;
		align-items: center;
		transform: translate(-50%, -46px);
		line-height: 1.2;
		white-space: nowrap;
		pointer-events: none;
		transition: opacity 0.4s;
	}
	.three .label {
		opacity: 0;
	}
	.what {
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.what.quiet {
		transform: translateY(14px);
	}
	.n {
		font-family: var(--font-serif);
		font-size: 15px;
		font-variant-numeric: lining-nums tabular-nums;
		color: var(--color-foreground);
	}
	.n.none {
		color: var(--color-foreground-muted);
	}

	.server {
		position: absolute;
		box-sizing: border-box;
		padding: 20px 18px 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-surface);
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		transform: translateZ(var(--z));
		transition:
			transform var(--turn),
			border-radius var(--turn);
	}
	.three .server {
		border-radius: var(--radius-sm);
	}
	.server-name {
		font-family: var(--font-serif);
		font-size: 21px;
		line-height: 1.1;
	}
	.server-total {
		margin-top: 12px;
		font-family: var(--font-serif);
		font-size: 30px;
		line-height: 1;
		font-variant-numeric: lining-nums tabular-nums;
	}
	.server-unit {
		margin-top: 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.domains {
		align-self: stretch;
		max-height: 220px;
		margin: 14px 0 0;
		padding: 0;
		list-style: none;
		overflow: hidden;
		transition:
			max-height var(--turn),
			margin var(--turn),
			opacity 0.4s;
	}
	/* In 3D the stack's own labels name the domains. */
	.three .domains {
		max-height: 0;
		margin-top: 0;
		opacity: 0;
	}
	.domains li {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 22px;
		font-size: var(--text-caption);
		transition: opacity 0.2s;
	}
	.domains li.dim {
		opacity: 0.35;
	}
	.domain-name {
		flex: 1;
		white-space: nowrap;
	}
	.domains .n {
		font-size: 14px;
	}
	.key {
		flex: none;
		width: 7px;
		height: 7px;
	}

	.latest {
		position: absolute;
		right: 0;
		top: 0;
		width: 250px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	/* The tilted page's far corner comes up under the top right, and leaves
	   the top left clear. */
	.three .latest {
		right: auto;
		left: 0;
	}
	.arrival {
		display: flex;
		align-items: baseline;
		gap: 8px;
		font-size: var(--text-small);
	}
	.who {
		flex: 1;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.when {
		width: 64px;
		text-align: right;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}

	.model {
		position: absolute;
		width: 176px;
		height: 84px;
		box-sizing: border-box;
		padding: 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-surface);
		display: flex;
		flex-direction: column;
		gap: 3px;
		text-align: left;
		cursor: pointer;
	}
	.model:hover {
		border-color: var(--color-border-strong);
	}
	.model-slot {
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.model-name {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.card-at {
		position: absolute;
		z-index: 5;
		width: 0;
		height: 0;
		transform-origin: 0 0;
		pointer-events: none;
	}
	/* In 3D the card faces you and stands over the stop's bars. Anything
	   that faces you and reaches below its stop is under the page, so the
	   card stands above on every row. */
	.three .card-at {
		transform: translateZ(var(--z)) var(--face);
	}
	.card {
		position: absolute;
		left: var(--dx);
		top: 0;
		width: 224px;
		box-sizing: border-box;
		margin-top: 30px;
		padding: 12px 14px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-surface-elevated);
		box-shadow: var(--shadow-float);
		display: flex;
		flex-direction: column;
		gap: 6px;
		pointer-events: none;
	}
	.card.up {
		margin-top: 0;
		transform: translateY(calc(-100% - 54px));
	}
	.three .card,
	.three .card.up {
		left: -112px;
		margin-top: 0;
		transform: translateY(-100%);
	}
	.card-head,
	.card-count,
	.week-axis,
	.card-streams li {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 8px;
	}
	.card-head {
		font-size: var(--text-label);
	}
	.card-count {
		justify-content: flex-start;
	}
	.big {
		font-family: var(--font-serif);
		font-size: 24px;
		line-height: 1;
		font-variant-numeric: lining-nums tabular-nums;
	}
	.week {
		display: flex;
		align-items: flex-end;
		gap: 3px;
		height: 28px;
	}
	.week span {
		flex: 1;
		border-radius: var(--radius-xs);
		background: color-mix(in srgb, var(--color-primary) 30%, transparent);
	}
	.week span.today {
		background: var(--color-primary);
	}
	.week span.zero {
		background: var(--color-border-strong);
	}
	.week-axis {
		font-size: 11px;
		color: var(--color-foreground-muted);
	}
	.card-streams {
		margin: 2px 0;
		padding: 0;
		list-style: none;
		font-size: var(--text-small);
	}

	.list {
		margin-bottom: 24px;
		border-top: 1px solid var(--color-border);
	}
	.list-line {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 12px;
		width: 100%;
		padding: 12px 0 4px;
		border: none;
		background: none;
		text-align: left;
		font: inherit;
		color: inherit;
	}
	button.list-line {
		cursor: pointer;
	}
	.list-name {
		font-family: var(--font-serif);
		font-size: 20px;
	}
	.list-count {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		text-align: right;
	}
	.list-stops {
		margin: 0 0 8px;
		padding: 0;
		list-style: none;
	}
	.list-stops li {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 28px;
		font-size: var(--text-label);
	}
	.list-stops li span:nth-child(2) {
		flex: 1;
	}

	@media (prefers-reduced-motion: reduce) {
		.dots.flow {
			animation: none;
		}
		.ring,
		.domains li,
		.domains,
		.stage,
		.title,
		.tip,
		.bar,
		.face,
		.slab-label,
		.server {
			transition: none;
		}
	}
</style>
