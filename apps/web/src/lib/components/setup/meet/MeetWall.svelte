<!--
	Meet yourself, the wall. Glass cards on one plane you can drag, after the
	designers' Glass wall (virtues-design prototype
	`onboarding/GlassWall.svelte`), drawn with the app's tokens and only what
	your server has. A card you click without dragging opens what it rests
	on.

	"Meet yourself" stands in the middle with two sentences under it: your
	life right now, and what has run through it for years (`now_line`,
	`always_line`, from the compose step). Above it are the two weeks a day
	at a time, and below it the first read. The left side is "Over the
	years": favorite photos from any year, the places your calendar goes
	back to, the people you have messaged for years, and the findings, which
	compare years of nights. The right side is "These two weeks": each
	night's sleep beside your usual range, where you went, what your server
	noticed (the skill's cards fade in when they arrive), the threads you're
	in the middle of, a line from a day page, what's coming up, and who the
	days name. Welcome's answer sets which cards stand first on each side
	(`YEARS_ORDER`, `WEEKS_ORDER`).

	Nothing on it counts or ranks anything you did: people are in name order
	with the year they first wrote, places say when in words, and sleep
	stands beside your own usual range.

	Below 900px the wall is one column: the title, the first read, the days,
	then each side under its heading, and the page scrolls.
-->
<script lang="ts">
	import { onMount, tick } from "svelte";
	import type {
		SetupDiscovery,
		SetupFinding,
		SetupMeet,
		SetupMeetDay,
		SetupMeetPhoto,
		SetupMeetWall,
		SetupMeetYears,
		ThreadSuggestion,
	} from "$lib/api/client";
	import type { StartWith } from "$lib/settings/startWith";
	import { parseDateSlug } from "$lib/utils/dateUtils";

	interface Props {
		meet: SetupMeet;
		ordinary: ThreadSuggestion[];
		startWith: StartWith | null;
		/** Get started: on to the threads, or into the app when there are none. */
		onstart: () => void;
		startLabel: string;
		/** Open a card's route, through the Setup gate's release. */
		onopen: (route: string) => void;
		/** A quiet line under the title: why some days come later. */
		note?: string | null;
		entering?: boolean;
	}

	let { meet, ordinary, startWith, onstart, startLabel, onopen, note = null, entering = false }: Props = $props();

	type Sleep = NonNullable<SetupMeetWall["sleep"]>;
	type Item =
		| { kind: "favorites"; key: string; photos: SetupMeetPhoto[] }
		| { kind: "places_back"; key: string; places: SetupMeetYears["places"] }
		| { kind: "people_years"; key: string; people: SetupMeetYears["people"] }
		| { kind: "finding"; key: string; finding: SetupFinding }
		| { kind: "sleep"; key: string; sleep: Sleep }
		| { kind: "map"; key: string; places: SetupMeetWall["places"] }
		| { kind: "discovery"; key: string; discovery: SetupDiscovery }
		| { kind: "thread"; key: string; thread: ThreadSuggestion }
		| { kind: "quote"; key: string; text: string; route: string; label: string }
		| { kind: "coming_up"; key: string; events: SetupMeetWall["coming_up"] }
		| { kind: "people"; key: string; people: SetupMeetWall["people"] };
	type Kind = Item["kind"];
	type Answer = StartWith | "none";

	/** Which cards stand first on each side, by Welcome's answer. */
	const YEARS_ORDER: Record<Answer, Kind[]> = {
		insights: ["finding", "favorites", "people_years", "places_back"],
		numbers: ["finding", "favorites", "places_back", "people_years"],
		days: ["favorites", "people_years", "places_back", "finding"],
		threads: ["people_years", "favorites", "places_back", "finding"],
		ownership: ["favorites", "people_years", "places_back", "finding"],
		none: ["favorites", "people_years", "places_back", "finding"],
	};
	const WEEKS_ORDER: Record<Answer, Kind[]> = {
		insights: ["discovery", "sleep", "thread", "map", "quote", "coming_up", "people"],
		numbers: ["sleep", "map", "discovery", "thread", "quote", "coming_up", "people"],
		days: ["quote", "map", "sleep", "discovery", "thread", "coming_up", "people"],
		threads: ["thread", "coming_up", "discovery", "sleep", "map", "quote", "people"],
		ownership: ["sleep", "discovery", "map", "thread", "quote", "coming_up", "people"],
		none: ["sleep", "discovery", "map", "thread", "quote", "coming_up", "people"],
	};
	const answer = $derived<Answer>(startWith ?? "none");

	/** Stable: cards of one kind keep their order. */
	function ordered(items: Item[], order: Kind[]): Item[] {
		return items.map((it, i) => ({ it, i })).sort((a, b) => order.indexOf(a.it.kind) - order.indexOf(b.it.kind) || a.i - b.i).map((x) => x.it);
	}

	const compose = $derived(meet.compose);
	const wall = $derived(meet.wall);

	const yearsItems = $derived.by((): Item[] => {
		const out: Item[] = [];
		const photos = wall?.photos ?? [];
		if (photos.length) out.push({ kind: "favorites", key: "favorites", photos: photos.slice(0, 4) });
		const years = compose?.years;
		if (years?.places.length) out.push({ kind: "places_back", key: "places-back", places: years.places });
		if (years?.people.length) out.push({ kind: "people_years", key: "people-years", people: years.people });
		for (const f of meet.findings) out.push({ kind: "finding", key: `f-${f.id}`, finding: f });
		return ordered(out, YEARS_ORDER[answer]);
	});

	const weeksItems = $derived.by((): Item[] => {
		const out: Item[] = [];
		if (wall?.sleep?.nights.length) out.push({ kind: "sleep", key: "sleep", sleep: wall.sleep });
		if (wall?.places.length) out.push({ kind: "map", key: "map", places: wall.places });
		for (const x of compose?.discoveries ?? []) out.push({ kind: "discovery", key: `x-${x.id}`, discovery: x });
		for (const t of ordinary) out.push({ kind: "thread", key: `t-${t.id}`, thread: t });
		if (compose?.quote) out.push({ kind: "quote", key: "quote", ...compose.quote });
		if (wall?.coming_up.length) out.push({ kind: "coming_up", key: "coming-up", events: wall.coming_up.slice(0, 3) });
		if (wall?.people.length) out.push({ kind: "people", key: "people", people: wall.people });
		return ordered(out, WEEKS_ORDER[answer]);
	});

	/** The two weeks, oldest first: written days open their page. */
	const days = $derived([...meet.days].reverse());
	const firstRead = $derived(compose?.first_read ?? null);
	const nowLine = $derived(compose?.now_line ?? null);
	const alwaysLine = $derived(compose?.always_line ?? null);
	const empty = $derived(!yearsItems.length && !weeksItems.length && !days.length && !firstRead);

	// ── the plane ─────────────────────────────────────────────────────────
	let width = $state(1280);
	let height = $state(800);
	const narrow = $derived(width < 900);
	const roomy = $derived(width >= 1240);
	/** Columns each side of the middle: two on a wide window. */
	const sideCols = $derived(width >= 1760 ? 2 : 1);
	const COL = $derived(roomy ? 296 : 248);
	const CENTER = $derived(roomy ? 576 : 472);
	const GAP = 24;
	const sideW = $derived(sideCols * (COL + GAP));
	const planeW = $derived(2 * sideW + CENTER);

	/** Cards into `n` columns, the first column nearest the middle. */
	function spread(items: Item[], n: number): Item[][] {
		const out: Item[][] = Array.from({ length: n }, () => []);
		items.forEach((it, i) => out[i % n].push(it));
		return out;
	}
	const leftCols = $derived(spread(yearsItems, sideCols).reverse());
	const rightCols = $derived(spread(weeksItems, sideCols));

	let x = $state(0);
	let y = $state(0);
	let placed = false;
	let plane = $state<HTMLElement | null>(null);
	let titleEl = $state<HTMLElement | null>(null);

	/** Centre "Meet yourself" in the window once the plane is laid out. */
	$effect(() => {
		if (narrow || placed || !titleEl || !width) return;
		placed = true;
		void tick().then(() => {
			if (!titleEl) return;
			x = width / 2 - (sideW + CENTER / 2);
			y = height / 2 - (titleEl.offsetTop + titleEl.offsetHeight / 2);
		});
	});

	let drag: { px: number; py: number; x: number; y: number; moved: boolean } | null = null;
	let suppressClick = false;
	function down(e: PointerEvent) {
		if (narrow || e.button !== 0) return;
		drag = { px: e.clientX, py: e.clientY, x, y, moved: false };
	}
	function move(e: PointerEvent) {
		if (!drag) return;
		const dx = e.clientX - drag.px;
		const dy = e.clientY - drag.py;
		if (!drag.moved && Math.hypot(dx, dy) < 5) return;
		if (!drag.moved) (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
		drag.moved = true;
		const h = plane?.offsetHeight ?? height;
		x = clamp(drag.x + dx, Math.min(0, width - planeW) - 120, Math.max(0, width - planeW) + 120);
		y = clamp(drag.y + dy, Math.min(-120, height - h - 160), 200);
	}
	function up() {
		suppressClick = !!drag?.moved;
		drag = null;
	}
	function clamp(v: number, lo: number, hi: number) {
		return Math.max(lo, Math.min(hi, v));
	}
	function open(e: MouseEvent, route: string) {
		e.preventDefault();
		if (suppressClick) {
			suppressClick = false;
			return;
		}
		if (route) onopen(route);
	}

	// ── words ─────────────────────────────────────────────────────────────
	function tileDate(date: string) {
		const d = parseDateSlug(date);
		return `${d.toLocaleDateString("en-US", { weekday: "short" })} ${d.getDate()}`;
	}
	function shortDate(date: string) {
		return parseDateSlug(date).toLocaleDateString("en-US", { month: "short", day: "numeric" });
	}
	function when(iso: string, allDay: boolean) {
		const d = new Date(iso);
		const day = d.toLocaleDateString("en-US", { weekday: "short" });
		return allDay ? day : `${day} ${d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" }).toLowerCase()}`;
	}
	function andList(items: string[]) {
		return items.length <= 1 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
	}
	function initials(name: string) {
		const words = name.trim().split(/\s+/);
		return words.length > 1 ? `${words[0][0]}${words[words.length - 1][0]}`.toUpperCase() : name.slice(0, 1).toUpperCase();
	}
	/** The newest favorite's line: what it shows, or where, and when. */
	function heroLine(p: SetupMeetPhoto) {
		return [p.caption ?? p.place, p.when].filter(Boolean).join(" · ");
	}
	/** An older favorite's line: where, and when; else what it shows. */
	function thumbLine(p: SetupMeetPhoto) {
		if (p.place) return [p.place, p.when].filter(Boolean).join(" · ");
		return p.when ?? p.caption ?? "";
	}
	function widths(f: SetupFinding): number[] {
		const series = f.chart?.series ?? [];
		const max = Math.max(0, ...series.map((s) => s.value));
		return series.map((s) => (max > 0 ? (Math.max(0, s.value) / max) * 100 : 0));
	}
	function measure(value: number, unit: string) {
		const n = value.toLocaleString("en-US", { maximumFractionDigits: 1 });
		return unit ? `${n} ${unit}` : n;
	}

	/** Each night as a bar over a fixed range of hours, with your usual
	 *  range as a band behind them. */
	const SLEEP_W = 272;
	const SLEEP_H = 84;
	function sleepChart(s: Sleep) {
		const values = s.nights.map((n) => n.hours);
		const lo = Math.min(4, Math.floor(Math.min(...values) - 0.5));
		const hi = Math.max(9, Math.ceil(Math.max(...values) + 0.5));
		const yOf = (v: number) => SLEEP_H - 2 - ((v - lo) / (hi - lo)) * (SLEEP_H - 8);
		const n = s.nights.length;
		const gap = n > 10 ? 5 : 8;
		const w = (SLEEP_W - (n - 1) * gap) / n;
		return {
			bars: s.nights.map((night, i) => ({ key: night.date, x: i * (w + gap), y: yOf(night.hours), w, h: SLEEP_H - 2 - yOf(night.hours) })),
			band: s.usual ? { y: yOf(s.usual.high), h: yOf(s.usual.low) - yOf(s.usual.high) } : null,
			first: shortDate(s.nights[0].date),
			last: shortDate(s.nights[n - 1].date),
		};
	}

	/** Places on a small drawn map: their spread, fitted into the card. */
	function dots(places: SetupMeetWall["places"]) {
		const shown = places.slice(0, 5);
		const lats = shown.map((p) => p.lat);
		const lons = shown.map((p) => p.lon);
		const [a, b, c, d] = [Math.min(...lats), Math.max(...lats), Math.min(...lons), Math.max(...lons)];
		const h = Math.max(b - a, 1e-4);
		const w = Math.max(d - c, 1e-4);
		return shown.map((p) => {
			const cx = 18 + ((p.lon - c) / w) * 196;
			return { name: p.name, cx, cy: 104 - ((p.lat - a) / h) * 84, anchor: cx > 150 ? "end" : "start" };
		});
	}

	onMount(() => {
		const up2 = () => up();
		window.addEventListener("pointerup", up2);
		return () => window.removeEventListener("pointerup", up2);
	});
</script>

<svelte:window bind:innerWidth={width} bind:innerHeight={height} />

{#snippet card(it: Item)}
	{#if it.kind === "favorites"}
		<section class="lq g g-photos" aria-label="From your favorites">
			<span class="k pad">From your favorites</span>
			<a class="hero" href={it.photos[0].route} onclick={(e) => open(e, it.photos[0].route)}>
				<img src={it.photos[0].src} alt={it.photos[0].caption ?? it.photos[0].place ?? "A favorite photo"} loading="lazy" decoding="async" draggable="false" />
				<span class="k pad">{heroLine(it.photos[0])}</span>
			</a>
			{#if it.photos.length > 1}
				<span class="thumbs">
					{#each it.photos.slice(1) as p (p.route)}
						<a href={p.route} onclick={(e) => open(e, p.route)}>
							<img src={p.src} alt={p.caption ?? p.place ?? "A favorite photo"} loading="lazy" decoding="async" draggable="false" />
							<span class="k">{thumbLine(p)}</span>
						</a>
					{/each}
				</span>
			{/if}
		</section>
	{:else if it.kind === "places_back"}
		<section class="lq g" aria-label="Places you go back to">
			<span class="k">Places you go back to</span>
			<ul class="rows">
				{#each it.places as p (p.name)}<li><span class="s s-row">{p.name}</span><span class="t">{p.when}</span></li>{/each}
			</ul>
			<span class="k">From your calendar</span>
		</section>
	{:else if it.kind === "people_years"}
		<section class="lq g" aria-label="People who've been around">
			<span class="k">People who've been around</span>
			<span class="people">
				{#each it.people as p (p.route)}
					<a class="who" href={p.route} onclick={(e) => open(e, p.route)}>
						<span class="av" aria-hidden="true">{initials(p.name)}</span>
						<span class="who-name">{p.name}</span>
						<span class="k">since {p.since}</span>
					</a>
				{/each}
			</span>
		</section>
	{:else if it.kind === "finding"}
		<div class="lq g">
			<span class="k">From your own history</span>
			<span class="s">{it.finding.sentence}</span>
			{#if it.finding.chart?.series.length}
				{@const w = widths(it.finding)}
				<span class="bars" aria-hidden="true">
					{#each it.finding.chart.series as bar, i (i)}
						<span class="bar-row"><span class="t">{bar.label}</span><span class="t">{measure(bar.value, it.finding.chart.unit)}</span></span>
						<span class="bar" style:width="{w[i]}%"></span>
					{/each}
				</span>
			{/if}
		</div>
	{:else if it.kind === "sleep"}
		{@const c = sleepChart(it.sleep)}
		<section class="lq g" aria-label="Sleep each night">
			<span class="sleep-head"><span class="t ink">Sleep each night</span>{#if c.band}<span class="k legend"><span class="swatch"></span>Your usual</span>{/if}</span>
			<svg class="sleep" viewBox="0 0 {SLEEP_W} {SLEEP_H}" role="img" aria-label="Hours asleep each night for two weeks{c.band ? ', beside your usual range' : ''}">
				{#if c.band}<rect class="band" x="0" y={c.band.y} width={SLEEP_W} height={c.band.h} />{/if}
				{#each c.bars as b (b.key)}<rect class="night" x={b.x} y={b.y} width={b.w} height={b.h} rx="1.5" />{/each}
				<line class="base" x1="0" x2={SLEEP_W} y1={SLEEP_H - 1.5} y2={SLEEP_H - 1.5} />
			</svg>
			<span class="k ends"><span>{c.first}</span><span>{c.last}</span></span>
		</section>
	{:else if it.kind === "map"}
		<section class="lq g g-tight" aria-label="Where you went">
			<svg class="map" viewBox="0 0 284 124" role="img" aria-label="Where you went these two weeks: {andList(it.places.slice(0, 5).map((p) => p.name))}">
				<rect width="284" height="124" rx="7" />
				{#each dots(it.places) as dot (dot.name)}
					<circle cx={dot.cx} cy={dot.cy} r="5" />
					<text x={dot.anchor === "end" ? dot.cx - 9 : dot.cx + 9} y={dot.cy + 3.5} text-anchor={dot.anchor}>{dot.name}</text>
				{/each}
			</svg>
			<span class="k pad">Where you went</span>
			<span class="t pad">{andList(it.places.slice(0, 4).map((p) => p.name))}</span>
		</section>
	{:else if it.kind === "discovery"}
		<a class="lq g g-link g-new" href={it.discovery.routes[0] ?? "#"} onclick={(e) => open(e, it.discovery.routes[0] ?? "")}>
			<span class="k">Your server noticed</span>
			<span class="s">{it.discovery.title}</span>
			<span class="t">{it.discovery.line}</span>
		</a>
	{:else if it.kind === "thread"}
		<div class="lq g">
			<span class="k">You're in the middle of</span>
			<span class="s">{it.thread.name}</span>
			<span class="t clamp">{it.thread.brief}</span>
		</div>
	{:else if it.kind === "quote"}
		<a class="lq g g-link" href={it.route} onclick={(e) => open(e, it.route)}>
			<span class="s s-quote">{it.text}</span>
			<span class="k">{it.label}</span>
		</a>
	{:else if it.kind === "coming_up"}
		<div class="lq g">
			<span class="k">Coming up</span>
			{#each it.events as ev (ev.route)}
				<a class="s s-line" href={ev.route} onclick={(e) => open(e, ev.route)}>{when(ev.starts_at, ev.all_day)} · {ev.title}</a>
			{/each}
		</div>
	{:else if it.kind === "people"}
		<div class="lq g">
			<span class="k">Around your two weeks</span>
			<span class="s">
				{#each it.people as p, i (p.route)}<a href={p.route} onclick={(e) => open(e, p.route)}>{p.name}</a>{i < it.people.length - 2 ? ", " : i === it.people.length - 2 ? " and " : ""}{/each}
			</span>
		</div>
	{/if}
{/snippet}

{#snippet strip(list: SetupMeetDay[])}
	<section class="strip" aria-label="Your two weeks, a day at a time">
		<span class="k">Your two weeks</span>
		<span class="tiles">
			{#each list as d (d.date)}
				{#if d.state === "written" && d.route}
					<a class="day" href={d.route} onclick={(e) => open(e, d.route ?? "")}>
						<span class="d">{tileDate(d.date)}</span>
						<span class="n">{d.title ?? ""}</span>
					</a>
				{:else if d.state === "writing"}
					<span class="day wait" aria-current="step">
						<span class="d">{tileDate(d.date)}</span>
						<span class="n writing"><svg class="spin" aria-hidden="true" width="11" height="11" viewBox="0 0 20 20"><circle cx="10" cy="10" r="8" /><path d="M10 2 A8 8 0 0 1 18 10" /></svg>Writing</span>
					</span>
				{:else}
					<span class="day wait"><span class="d">{tileDate(d.date)}</span></span>
				{/if}
			{/each}
		</span>
	</section>
{/snippet}

{#snippet titleBlock()}
	<div class="title" bind:this={titleEl}>
		<span class="brand"
			><svg aria-hidden="true" width="18" height="16" viewBox="0 0 34 30"
				><circle cx="17" cy="6" r="4.5" /><circle cx="7" cy="23" r="4.5" /><circle cx="27" cy="23" r="4.5" /></svg
			>Virtues</span
		>
		<h1>Meet yourself</h1>
		{#if nowLine}
			<p class="now">{nowLine}</p>
		{:else}
			<p class="lead">Your server read your last two weeks. This is what it found, and it keeps reading.</p>
		{/if}
		{#if alwaysLine}<p class="always">{alwaysLine}</p>{/if}
		<button type="button" class="start" onclick={onstart} disabled={entering}>{startLabel}</button>
		{#if note}
			<p class="lead quiet">{note}</p>
		{:else if empty}
			<p class="lead quiet">More arrives as your devices send it.</p>
		{/if}
	</div>
{/snippet}

{#snippet read()}
	{#if firstRead}
		<a class="lq g g-link g-read" href={firstRead.route} onclick={(e) => open(e, firstRead.route)}>
			<span class="k">Your first read</span>
			<span class="read-title">{firstRead.title}</span>
			<span class="read-text">{firstRead.lede}</span>
			<span class="more">Read all of it</span>
		</a>
	{/if}
{/snippet}

<div class="wall" class:narrow role="presentation" onpointerdown={down} onpointermove={move}>
	{#if narrow}
		{@render titleBlock()}
		<div class="stack">
			{@render read()}
			{#if days.length}{@render strip(days)}{/if}
			{#if yearsItems.length}
				<h2 class="side">Over the years</h2>
				{#each yearsItems as it, i (it.key)}<div class="cell" style:--i={i}>{@render card(it)}</div>{/each}
			{/if}
			{#if weeksItems.length}
				<h2 class="side">These two weeks</h2>
				{#each weeksItems as it, i (it.key)}<div class="cell" style:--i={i}>{@render card(it)}</div>{/each}
			{/if}
		</div>
	{:else}
		<div class="plane" bind:this={plane} style:width="{planeW}px" style:transform="translate({x}px, {y}px)">
			<div class="row" style:column-gap="{GAP}px">
				{#each leftCols as col, c (c)}
					<div class="col" style:width="{COL}px">
						{#if c === leftCols.length - 1 && yearsItems.length}<h2 class="side">Over the years</h2>{:else}<span class="side-space"></span>{/if}
						{#each col as it, i (it.key)}<div class="cell" style:--i={i + c}>{@render card(it)}</div>{/each}
					</div>
				{/each}
				<div class="center" style:width="{CENTER}px">
					{#if days.length}{@render strip(days)}{/if}
					{@render titleBlock()}
					{@render read()}
				</div>
				{#each rightCols as col, c (c)}
					<div class="col" style:width="{COL}px">
						{#if c === 0 && weeksItems.length}<h2 class="side">These two weeks</h2>{:else}<span class="side-space"></span>{/if}
						{#each col as it, i (it.key)}<div class="cell" style:--i={i + c}>{@render card(it)}</div>{/each}
					</div>
				{/each}
			</div>
		</div>
	{/if}
</div>

<style>
	.wall {
		--glass: color-mix(in srgb, var(--color-surface) 66%, transparent);
		--glass-edge: color-mix(in srgb, var(--color-surface) 86%, transparent);
		--hair: color-mix(in srgb, var(--color-foreground) 9%, transparent);
		--wash: color-mix(in srgb, var(--color-primary) 14%, transparent);
		position: relative;
		width: 100%;
		height: 100vh;
		overflow: hidden;
		cursor: grab;
		touch-action: none;
		user-select: none;
		color: var(--color-foreground);
	}
	.wall:active {
		cursor: grabbing;
	}
	.wall.narrow {
		height: auto;
		min-height: 100vh;
		overflow: visible;
		cursor: auto;
		touch-action: auto;
		user-select: auto;
		padding: max(48px, calc(env(safe-area-inset-top) + 16px)) 16px 40px;
		box-sizing: border-box;
	}
	.plane {
		position: absolute;
		left: 0;
		top: 0;
		will-change: transform;
	}
	.row {
		display: flex;
		align-items: flex-start;
	}
	.col {
		display: flex;
		flex: none;
		flex-direction: column;
		gap: 16px;
	}
	.center {
		display: flex;
		flex: none;
		flex-direction: column;
		align-items: center;
		gap: 36px;
		padding-top: 56px;
	}
	.side,
	.side-space {
		display: block;
		height: 24px;
		margin: 0;
	}
	.side {
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 17px;
		line-height: 24px;
		color: var(--color-foreground-subtle);
	}
	.narrow .side {
		margin-top: 16px;
	}
	.cell {
		animation: rise 0.6s var(--ease-premium) backwards;
		animation-delay: calc(var(--i) * 60ms + 200ms);
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(10px);
		}
	}

	/* The middle. */
	.title {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
		width: 100%;
		text-align: center;
	}
	.brand {
		display: flex;
		align-items: center;
		gap: 8px;
		font-family: var(--font-serif);
		font-size: 20px;
	}
	.brand svg {
		fill: var(--color-foreground);
	}
	.title h1 {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 68px;
		line-height: 72px;
		letter-spacing: -0.5px;
	}
	.now {
		max-width: 540px;
		margin: 4px 0 0;
		font-family: var(--font-serif);
		font-size: 22px;
		line-height: 30px;
	}
	.always {
		max-width: 520px;
		margin: -4px 0 0;
		font-family: var(--font-serif);
		font-size: 17px;
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.lead {
		max-width: 440px;
		margin: 0;
		font-size: var(--text-label);
		line-height: 21px;
		color: var(--color-foreground-subtle);
	}
	.quiet {
		font-size: var(--text-small);
	}
	.start {
		min-width: 180px;
		min-height: 46px;
		margin-top: 6px;
		padding: 0 22px;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--color-foreground);
		color: var(--color-surface);
		font: inherit;
		font-size: 15px;
		cursor: pointer;
	}
	.start:disabled {
		opacity: 0.6;
	}
	.strip {
		display: flex;
		flex-direction: column;
		gap: 6px;
		width: 100%;
	}
	.tiles {
		display: grid;
		grid-template-columns: repeat(7, minmax(0, 1fr));
		gap: 6px;
	}
	.day {
		display: flex;
		flex-direction: column;
		gap: 4px;
		box-sizing: border-box;
		height: 54px;
		padding: 6px 8px;
		overflow: hidden;
		border-radius: var(--radius-md);
		background: var(--glass);
		border: 1px solid var(--glass-edge);
		color: inherit;
		text-decoration: none;
	}
	.day.wait {
		background: transparent;
		border: 1px dashed color-mix(in srgb, var(--color-foreground) 22%, transparent);
	}
	.day .d {
		font-size: 10px;
		line-height: 12px;
		color: var(--color-foreground-subtle);
	}
	.day .n {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		font-size: 11px;
		line-height: 14px;
	}
	.writing {
		display: flex !important;
		align-items: center;
		gap: 4px;
		color: var(--color-foreground-muted);
	}
	.spin {
		fill: none;
		animation: turn 1s linear infinite;
	}
	.spin circle {
		stroke: color-mix(in srgb, var(--color-foreground) 15%, transparent);
		stroke-width: 3;
	}
	.spin path {
		stroke: var(--color-foreground);
		stroke-width: 3;
		stroke-linecap: round;
	}
	@keyframes turn {
		to {
			transform: rotate(360deg);
		}
	}
	.g-read {
		width: 100%;
		padding: 20px 24px;
	}
	.read-title {
		font-family: var(--font-serif);
		font-size: 27px;
		line-height: 32px;
	}
	.read-text {
		margin-top: 8px;
		font-family: var(--font-serif);
		font-size: 17px;
		line-height: 26px;
	}
	.more {
		margin-top: 8px;
		font-size: var(--text-small);
		color: var(--color-primary);
	}

	/* Cards. */
	.g {
		display: flex;
		flex-direction: column;
		gap: 4px;
		box-sizing: border-box;
		padding: 12px 16px;
		border-radius: var(--radius-xl);
		color: inherit;
		text-decoration: none;
	}
	.g-link {
		transition: transform var(--motion-hover-out) var(--ease-premium);
	}
	.g-link:hover {
		transform: translateY(-2px);
		transition-duration: var(--motion-hover-in);
	}
	.g-new {
		animation: rise 0.8s var(--ease-premium) backwards;
	}
	.g-tight,
	.g-photos {
		padding: 8px;
	}
	.pad {
		padding: 0 4px;
	}
	.hero,
	.thumbs a {
		display: flex;
		flex-direction: column;
		gap: 4px;
		color: inherit;
		text-decoration: none;
	}
	.hero img,
	.thumbs img {
		display: block;
		width: 100%;
		object-fit: cover;
		border-radius: var(--radius-md);
		background: color-mix(in srgb, var(--color-foreground) 6%, transparent);
		-webkit-user-drag: none;
	}
	.hero img {
		aspect-ratio: 16 / 9;
	}
	.thumbs {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 6px;
		margin-top: 6px;
	}
	.thumbs img {
		aspect-ratio: 4 / 3;
		border-radius: var(--radius-md);
	}
	.thumbs .k {
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.rows {
		margin: 4px 0;
		padding: 0;
		list-style: none;
	}
	.rows li {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: 8px;
		padding: 6px 0;
		border-top: 1px solid var(--hair);
	}
	.s-row {
		font-size: 17px;
		line-height: 22px;
	}
	.people {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		margin-top: 8px;
	}
	.who {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 4px;
		width: 58px;
		color: inherit;
		text-decoration: none;
		text-align: center;
	}
	.av {
		display: flex;
		align-items: center;
		justify-content: center;
		width: 40px;
		height: 40px;
		border-radius: 50%;
		background: color-mix(in srgb, var(--color-foreground) 9%, transparent);
		font-size: 12px;
	}
	.who-name {
		font-size: 11px;
		line-height: 14px;
	}
	.who .k {
		white-space: nowrap;
	}
	.k {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.s {
		font-family: var(--font-serif);
		font-size: 19px;
		line-height: 25px;
		color: var(--color-foreground);
	}
	.s a,
	.s-line {
		color: inherit;
		text-decoration: none;
	}
	.s-quote {
		font-size: 20px;
		line-height: 27px;
	}
	.t {
		font-size: var(--text-small);
		line-height: 19px;
		color: var(--color-foreground-muted);
	}
	.ink {
		color: var(--color-foreground);
	}
	.clamp {
		display: -webkit-box;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.bars {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin-top: 6px;
	}
	.bar-row {
		display: flex;
		justify-content: space-between;
		gap: 8px;
	}
	.bar {
		display: block;
		height: 6px;
		border-radius: var(--radius-xs);
		background: var(--color-foreground);
	}
	.sleep-head,
	.ends {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
	}
	.legend {
		display: flex;
		align-items: center;
		gap: 4px;
	}
	.swatch {
		display: inline-block;
		width: 14px;
		height: 8px;
		background: var(--wash);
	}
	.sleep {
		display: block;
		width: 100%;
		height: auto;
		margin-top: 6px;
	}
	.sleep .band {
		fill: var(--wash);
	}
	.sleep .night {
		fill: var(--color-foreground);
	}
	.sleep .base {
		stroke: color-mix(in srgb, var(--color-foreground) 25%, transparent);
	}
	.map {
		display: block;
		width: 100%;
		height: auto;
	}
	.map rect {
		fill: color-mix(in srgb, var(--color-foreground) 5%, transparent);
	}
	.map circle {
		fill: var(--color-primary);
		stroke: var(--color-surface);
		stroke-width: 2;
	}
	.map text {
		font-size: 10px;
		fill: var(--color-foreground);
		stroke: var(--color-surface);
		stroke-width: 3px;
		paint-order: stroke;
	}
	.stack {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 12px;
		max-width: 560px;
		margin: 28px auto 0;
	}
	.narrow .title h1 {
		font-size: 48px;
		line-height: 56px;
	}
	.narrow .now {
		font-size: 20px;
		line-height: 28px;
	}
	.narrow .tiles {
		grid-template-columns: repeat(4, minmax(0, 1fr));
	}
	@media (prefers-reduced-motion: reduce) {
		.cell,
		.g-new,
		.spin {
			animation: none;
		}
		.g-link {
			transition: none;
		}
	}
</style>
