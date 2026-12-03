<!--
	Meet yourself, the wall. Glass cards on one plane you can drag, after the
	designers' Glass wall (virtues-design prototype
	`onboarding/GlassWall.svelte`), drawn with the app's tokens and only what
	your server has. A card you click without dragging opens what it rests
	on.

	Every line a model wrote stands beside the record it rests on, so it can
	be checked at a glance. "Meet yourself" is in the middle with the
	sentence about now (`now_line`) and its records as chips under it
	(`now_receipts`), the sentence about the years, and the first read below.

	The left side is your week as pictures, read in code: the calendar as
	blocks a day (`wall.week`), who you talked with and their latest message
	(`wall.talked`), each night's sleep beside your usual range, the hours
	you write (`wall.hours`), where you went, and what's coming up. With
	nothing from an iPhone, a card says what your server can't see yet. The
	right side is what you're in the middle of, each project with its
	records, what your server noticed (only finds that name a record), a
	line from a day page, your favorites, and what runs back for years.
	Welcome's answer orders each side (`WEEK_ORDER`, `REST_ORDER`). When one
	side has nothing, the other's cards spread across both.

	Nothing on it counts or ranks anything you did: people are in name
	order, places say when in words, sleep stands beside your own usual
	range, and the hours you write are shade with no numbers.

	Below 900px the wall is one column: the title, the first read, then the
	cards, and the page scrolls.
-->
<script lang="ts">
	import { onMount, tick } from "svelte";
	import { goto } from "$app/navigation";
	import type {
		SetupDiscovery,
		SetupFinding,
		SetupMeet,
		SetupMeetPhoto,
		SetupMeetWall,
		SetupMeetYears,
		ProjectSuggestion,
	} from "$lib/api/client";
	import type { StartWith } from "$lib/settings/startWith";
	import { parseDateSlug } from "$lib/utils/dateUtils";

	interface Props {
		meet: SetupMeet;
		ordinary: ProjectSuggestion[];
		startWith: StartWith | null;
		/** Get started: on to the projects, or into the app when there are none. */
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
		| { kind: "project"; key: string; project: ProjectSuggestion }
		| { kind: "quote"; key: string; text: string; route: string; label: string }
		| { kind: "coming_up"; key: string; events: SetupMeetWall["coming_up"] }
		| { kind: "week"; key: string; week: NonNullable<SetupMeetWall["week"]> }
		| { kind: "talked"; key: string; talked: NonNullable<SetupMeetWall["talked"]> }
		| { kind: "hours"; key: string; hours: number[] }
		| { kind: "phone"; key: string };
	type Kind = Item["kind"];
	type Answer = StartWith | "none";

	/** Which cards stand first on each side, by Welcome's answer. The left
	 *  side is your week as pictures; the right is what you're in the middle
	 *  of and what runs back further. */
	const WEEK_ORDER: Record<Answer, Kind[]> = {
		insights: ["week", "talked", "sleep", "hours", "map", "phone", "coming_up"],
		numbers: ["sleep", "hours", "week", "map", "talked", "phone", "coming_up"],
		days: ["week", "talked", "map", "sleep", "hours", "phone", "coming_up"],
		threads: ["week", "coming_up", "talked", "hours", "sleep", "map", "phone"],
		ownership: ["week", "talked", "sleep", "hours", "map", "phone", "coming_up"],
		none: ["week", "talked", "sleep", "hours", "map", "phone", "coming_up"],
	};
	const REST_ORDER: Record<Answer, Kind[]> = {
		insights: ["finding", "project", "discovery", "favorites", "quote", "people_years", "places_back"],
		numbers: ["finding", "project", "favorites", "discovery", "places_back", "people_years", "quote"],
		days: ["project", "quote", "favorites", "discovery", "people_years", "places_back", "finding"],
		threads: ["project", "discovery", "people_years", "favorites", "places_back", "finding", "quote"],
		ownership: ["project", "favorites", "discovery", "people_years", "places_back", "finding", "quote"],
		none: ["project", "favorites", "discovery", "people_years", "places_back", "finding", "quote"],
	};
	const answer = $derived<Answer>(startWith ?? "none");
	/** The wall's sources only an iPhone sends. */
	const PHONE_SOURCES = ["health", "places", "photos"];

	/** Stable: cards of one kind keep their order. */
	function ordered(items: Item[], order: Kind[]): Item[] {
		return items.map((it, i) => ({ it, i })).sort((a, b) => order.indexOf(a.it.kind) - order.indexOf(b.it.kind) || a.i - b.i).map((x) => x.it);
	}

	const compose = $derived(meet.compose);
	const wall = $derived(meet.wall);

	/** Your week, as pictures from what your devices sent. */
	const weekItems = $derived.by((): Item[] => {
		const out: Item[] = [];
		if (wall?.week?.length) out.push({ kind: "week", key: "week", week: wall.week });
		if (wall?.talked?.length) out.push({ kind: "talked", key: "talked", talked: wall.talked });
		if (wall?.sleep?.nights.length) out.push({ kind: "sleep", key: "sleep", sleep: wall.sleep });
		if (wall?.hours?.length) out.push({ kind: "hours", key: "hours", hours: wall.hours });
		if (wall?.places.length) out.push({ kind: "map", key: "map", places: wall.places });
		// Favorites, places and sleep come from the iPhone. With none of
		// them arriving, the page says what it can't see yet.
		if (!(wall?.sources ?? []).some((src) => PHONE_SOURCES.includes(src.id))) out.push({ kind: "phone", key: "phone" });
		if (wall?.coming_up.length) out.push({ kind: "coming_up", key: "coming-up", events: wall.coming_up.slice(0, 3) });
		return ordered(out, WEEK_ORDER[answer]);
	});

	/** What you're in the middle of, each with its records, and what runs
	 *  back further. */
	const restItems = $derived.by((): Item[] => {
		const out: Item[] = [];
		for (const t of ordinary) out.push({ kind: "project", key: `t-${t.id}`, project: t });
		for (const x of compose?.discoveries ?? []) if (x.routes.length) out.push({ kind: "discovery", key: `x-${x.id}`, discovery: x });
		if (compose?.quote) out.push({ kind: "quote", key: "quote", ...compose.quote });
		const photos = wall?.photos ?? [];
		if (photos.length) out.push({ kind: "favorites", key: "favorites", photos: photos.slice(0, 4) });
		const years = compose?.years;
		if (years?.places.length) out.push({ kind: "places_back", key: "places-back", places: years.places });
		if (years?.people.length) out.push({ kind: "people_years", key: "people-years", people: years.people });
		for (const f of meet.findings) out.push({ kind: "finding", key: `f-${f.id}`, finding: f });
		return ordered(out, REST_ORDER[answer]);
	});

	const firstRead = $derived(compose?.first_read ?? null);
	const nowLine = $derived(compose?.now_line ?? null);
	const alwaysLine = $derived(compose?.always_line ?? null);
	const nowReceipts = $derived(compose?.now_receipts ?? []);
	const empty = $derived(!weekItems.length && !restItems.length && !firstRead);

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
	/** When one side has no cards, the other side's cards are shared across
	 *  both, so neither side stands empty beside the middle. */
	const sides = $derived.by(() => {
		if (weekItems.length && restItems.length) return { left: weekItems, right: restItems };
		const only = weekItems.length ? weekItems : restItems;
		const half = Math.ceil(only.length / 2);
		return { left: only.slice(0, half), right: only.slice(half) };
	});
	const leftCols = $derived(spread(sides.left, sideCols).reverse());
	const rightCols = $derived(spread(sides.right, sideCols));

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

	/** The phone card goes to Setup's phone step, which stays open. */
	function openPhone(e: MouseEvent) {
		e.preventDefault();
		if (suppressClick) {
			suppressClick = false;
			return;
		}
		void goto("/onboarding/phone");
	}

	// ── words ─────────────────────────────────────────────────────────────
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

	/** The calendar week: a column a day, from 7 in the morning to 10 at
	 *  night, each timed event a block. */
	const WEEK_W = 264;
	const WEEK_H = 120;
	const DAY_FROM = 7 * 60;
	const DAY_TO = 22 * 60;
	function weekChart(week: NonNullable<SetupMeetWall["week"]>) {
		const n = week.length;
		const gap = 6;
		const colW = (WEEK_W - (n - 1) * gap) / n;
		const top = 14;
		const yOf = (min: number) => top + ((Math.min(Math.max(min, DAY_FROM), DAY_TO) - DAY_FROM) / (DAY_TO - DAY_FROM)) * (WEEK_H - top);
		return week.map((d, i) => ({
			key: d.date,
			letter: parseDateSlug(d.date).toLocaleDateString("en-US", { weekday: "narrow" }),
			x: i * (colW + gap),
			w: colW,
			blocks: d.blocks
				.filter((b) => b.end_min > DAY_FROM && b.start_min < DAY_TO)
				.map((b) => ({ ...b, y: yOf(b.start_min), h: Math.max(3, yOf(b.end_min) - yOf(b.start_min)) })),
		}));
	}

	/** When you write: the part of the day your messages mostly come in,
	 *  from each hour's share. */
	function hoursLine(hours: number[]): string {
		const parts: [string, number[]][] = [
			["in the morning", [5, 6, 7, 8, 9, 10, 11]],
			["in the afternoon", [12, 13, 14, 15, 16]],
			["in the evening", [17, 18, 19, 20, 21]],
			["late at night", [22, 23, 0, 1, 2, 3, 4]],
		];
		const sums = parts.map(([, hs]) => hs.reduce((t, h) => t + (hours[h] ?? 0), 0) / hs.length);
		const best = sums.indexOf(Math.max(...sums));
		return `Your messages come mostly ${parts[best][0]}.`;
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
			<svg class="sleep" viewBox="0 0 {SLEEP_W} {SLEEP_H}" role="img" aria-label="Hours asleep each night this week{c.band ? ', beside your usual range' : ''}">
				{#if c.band}<rect class="band" x="0" y={c.band.y} width={SLEEP_W} height={c.band.h} />{/if}
				{#each c.bars as b (b.key)}<rect class="night" x={b.x} y={b.y} width={b.w} height={b.h} rx="1.5" />{/each}
				<line class="base" x1="0" x2={SLEEP_W} y1={SLEEP_H - 1.5} y2={SLEEP_H - 1.5} />
			</svg>
			<span class="k ends"><span>{c.first}</span><span>{c.last}</span></span>
		</section>
	{:else if it.kind === "map"}
		<section class="lq g g-tight" aria-label="Where you went">
			<svg class="map" viewBox="0 0 284 124" role="img" aria-label="Where you went this week: {andList(it.places.slice(0, 5).map((p) => p.name))}">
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
	{:else if it.kind === "project"}
		<div class="lq g">
			<span class="k">You're in the middle of</span>
			<span class="s">{it.project.name}</span>
			{#each it.project.evidence.filter((e) => e.route).slice(0, 2) as ev (ev.route)}
				<a class="rc" href={ev.route} onclick={(e) => open(e, ev.route ?? "")}><span class="rt">{ev.text}</span></a>
			{:else}
				<span class="t clamp">{it.project.brief}</span>
			{/each}
		</div>
	{:else if it.kind === "quote"}
		<a class="lq g g-link" href={it.route} onclick={(e) => open(e, it.route)}>
			<span class="s s-quote">{it.text}</span>
			<span class="k">{it.label}</span>
		</a>
	{:else if it.kind === "phone"}
		<a class="lq g g-link" href="/onboarding/phone" onclick={(e) => openPhone(e)}>
			<span class="k">Your server can't see these yet</span>
			<span class="s">Your sleep, the places you went and your photos</span>
			<span class="t">They come from your iPhone.</span>
			<span class="more">Connect your iPhone</span>
		</a>
	{:else if it.kind === "coming_up"}
		<div class="lq g">
			<span class="k">Coming up</span>
			{#each it.events as ev (ev.route)}
				<a class="s s-line" href={ev.route} onclick={(e) => open(e, ev.route)}>{when(ev.starts_at, ev.all_day)} · {ev.title}</a>
			{/each}
		</div>
	{:else if it.kind === "week"}
		<section class="lq g" aria-label="Your week">
			<span class="k">Your week</span>
			<svg class="weekgrid" viewBox="0 0 {WEEK_W} {WEEK_H}" role="img" aria-label="Your calendar this week, a column a day from morning to night">
				{#each weekChart(it.week) as d (d.key)}
					<text x={d.x + d.w / 2} y="9" text-anchor="middle">{d.letter}</text>
					<rect class="col-bg" x={d.x} y="14" width={d.w} height={WEEK_H - 14} rx="3" />
					{#each d.blocks as b (b.route)}
						<a href={b.route} onclick={(e) => open(e, b.route)}><rect class="block" x={d.x + 1.5} y={b.y} width={d.w - 3} height={b.h} rx="2"><title>{b.title}</title></rect></a>
					{/each}
				{/each}
			</svg>
			<span class="k">From your calendar</span>
		</section>
	{:else if it.kind === "talked"}
		<section class="lq g" aria-label="Who you talked with">
			<span class="k">Who you talked with</span>
			<span class="people">
				{#each it.talked as p (p.name)}
					<a class="who" href={p.receipt.route} onclick={(e) => open(e, p.receipt.route)}>
						<span class="av" aria-hidden="true">{initials(p.name)}</span>
						<span class="who-name">{p.name}</span>
					</a>
				{/each}
			</span>
			{#each it.talked.slice(0, 2) as p (p.name)}
				<a class="rc" href={p.receipt.route} onclick={(e) => open(e, p.receipt.route)}>
					<span class="k">{p.receipt.label} · {p.name}</span>
					<span class="bub">{p.receipt.text}</span>
				</a>
			{/each}
		</section>
	{:else if it.kind === "hours"}
		<section class="lq g" aria-label="When you write">
			<span class="k">When you write</span>
			<span class="s">{hoursLine(it.hours)}</span>
			<svg class="hours" viewBox="0 0 264 36" role="img" aria-label="The hours of the day you sent messages, darker where there were more">
				{#each it.hours as share, h (h)}
					<rect x={h * 11} y="2" width="9" height="18" rx="2" style:opacity={0.06 + share * 0.84} />
				{/each}
				<text x="0" y="33">Midnight</text><text x="132" y="33" text-anchor="middle">Noon</text><text x="264" y="33" text-anchor="end">Night</text>
			</svg>
			<span class="k">From Messages</span>
		</section>
	{/if}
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
			{#if nowReceipts.length}
				<span class="chips">
					{#each nowReceipts as r (r.route)}
						<a class="chip" href={r.route} onclick={(e) => open(e, r.route)} title={r.text || undefined}>{r.label}{r.text ? `: ${r.text}` : ""}</a>
					{/each}
				</span>
			{/if}
		{:else}
			<p class="lead">Your server read your last week. This is what it found, and it keeps reading.</p>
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
			{#each [...weekItems, ...restItems] as it, i (it.key)}<div class="cell" style:--i={i}>{@render card(it)}</div>{/each}
		</div>
	{:else}
		<div class="plane" bind:this={plane} style:width="{planeW}px" style:transform="translate({x}px, {y}px)">
			<div class="row" style:column-gap="{GAP}px">
				{#each leftCols as col, c (c)}
					<div class="col" style:width="{COL}px">
						{#each col as it, i (it.key)}<div class="cell" style:--i={i + c}>{@render card(it)}</div>{/each}
					</div>
				{/each}
				<div class="center" style:width="{CENTER}px">
					{@render titleBlock()}
					{@render read()}
				</div>
				{#each rightCols as col, c (c)}
					<div class="col" style:width="{COL}px">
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
	/* A receipt: the record a card rests on, in its own words. */
	.rc {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin-top: 4px;
		padding: 8px;
		border-radius: var(--radius-md);
		background: color-mix(in srgb, var(--color-foreground) 5%, transparent);
		color: inherit;
		text-decoration: none;
	}
	.rc:hover {
		background: color-mix(in srgb, var(--color-foreground) 8%, transparent);
	}
	.rt {
		font-size: var(--text-small);
		line-height: 18px;
	}
	.bub {
		align-self: flex-start;
		max-width: 100%;
		padding: 4px 8px;
		border-radius: var(--radius-xl) var(--radius-xl) var(--radius-xl) var(--radius-xs);
		background: color-mix(in srgb, var(--color-foreground) 9%, transparent);
		font-size: var(--text-small);
		line-height: 18px;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 6px;
		margin-top: 12px;
	}
	.chip {
		max-width: 100%;
		overflow: hidden;
		padding: 4px 12px;
		border-radius: var(--radius-full);
		background: var(--glass);
		border: 1px solid var(--glass-edge);
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
		text-decoration: none;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.chip:hover {
		color: var(--color-foreground);
	}
	.weekgrid,
	.hours {
		display: block;
		width: 100%;
		height: auto;
		margin: 4px 0;
	}
	.weekgrid text,
	.hours text {
		font-family: var(--font-sans);
		font-size: 9px;
		fill: var(--color-foreground-subtle);
	}
	.weekgrid .col-bg {
		fill: color-mix(in srgb, var(--color-foreground) 5%, transparent);
	}
	.weekgrid .block {
		fill: var(--color-primary);
		opacity: 0.85;
	}
	.weekgrid a:hover .block {
		opacity: 1;
	}
	.hours rect {
		fill: var(--color-primary);
	}
	@media (prefers-reduced-motion: reduce) {
		.cell,
		.g-new {
			animation: none;
		}
		.g-link {
			transition: none;
		}
	}
</style>
