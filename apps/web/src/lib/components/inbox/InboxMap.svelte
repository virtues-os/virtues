<script lang="ts">
	/**
	 * The Inbox on a map, for a day, a week or a month, with that range's
	 * timeline along the map's foot.
	 *
	 * Day is today's route. The solid line is where you have been, from the
	 * day's recorded path and stops. The dotted line is the rest of the plan,
	 * for the calendar entries your server can place: at a place you stopped
	 * at today, or at one of your places that the entry names, which this
	 * looks up. The foot is the day's clock, with the same stops and entries
	 * by time; moving along it moves a marker along the route.
	 *
	 * Week and Month are drawn from your server's week reads (`getSkyWeek`),
	 * which carry each day's stays by hour and place but not the path
	 * between them. So each place is a circle sized by the hours spent there,
	 * and a straight leg joins places you went between. The foot is the
	 * week's days by hour, or the month's days by the hours spent away from
	 * home. Today's plan ahead stays on the map in every range.
	 *
	 * A thing in the Inbox that has a place is a pin at that place, for the
	 * range it falls in (lib/inbox/map-range). The map lies on your server's
	 * own map files when it has them (RouteGround), and on plain paper when
	 * it does not. The geometry is in lib/inbox/route and lib/inbox/map-places.
	 * What it reads and the range you chose are kept for the session
	 * (lib/inbox/map-state), so the map comes back as it was after you open
	 * a thing and return.
	 */
	import { untrack } from 'svelte';
	import { Button, IconButton, TextAction } from '$lib';
	import Segmented from '$lib/components/Segmented.svelte';
	import { getSkyWeek, type ProjectSummary } from '$lib/api/client';
	import { fetchDay } from '$lib/timeline/day';
	import { getPlaceById, listPlaces } from '$lib/wiki/api';
	import { getLocalDateSlug } from '$lib/utils/dateUtils';
	import { fade } from '$lib/utils/transitions';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import type { InboxItem } from '$lib/inbox/items';
	import { fitLabels, markBox, type Box, type Wanted } from '$lib/inbox/labels';
	import { buildRoute, clockScale, dayBars, dayBounds, entriesAhead, geoBox, itemTime, plainFit, stack, type GeoBox, type NamedPlace, type Project, type Pt } from '$lib/inbox/route';
	import { RANGES, hourLabel, rangeLabel } from '$lib/inbox/calendar';
	import { clock as hourClock } from '$lib/components/chat/sky';
	import { inSpan, namedPlace, placeOf, spanDays, spanOf, weekStarts, type MapRange } from '$lib/inbox/map-range';
	import { awayHours, boxAround, dayNote, fanAround, hourBars, nearBox, placeRadius, rangeLegs, rangePlaces, sameBox } from '$lib/inbox/map-places';
	import { mapState } from '$lib/inbox/map-state.svelte';
	import InboxMark from './InboxMark.svelte';
	import RouteGround from './RouteGround.svelte';

	let {
		items,
		picked = null,
		onPick,
		projectOf,
		now,
		stateKey = 'default',
		range = $bindable(mapState.ranges[stateKey] ?? 'day'),
	}: {
		/** Everything the Inbox lists, in the List's order. The map keeps the ones for its range. */
		items: InboxItem[];
		picked?: string | null;
		onPick: (key: string) => void;
		projectOf: (it: InboxItem) => ProjectSummary | null;
		now: Date;
		/** The range shown. Bind it to follow or set it from outside. It is kept for the session (map-state). */
		range?: MapRange;
		/** Which Inbox tab this map belongs to, so two tabs keep their own range. */
		stateKey?: string;
	} = $props();

	$effect(() => {
		mapState.ranges[stateKey] = range;
	});

	// ── size ─────────────────────────────────────────────────────────────

	/**
	 * The map is drawn in the pane's own pixels. While the pane is being
	 * resized the drawing keeps its last size, and it is drawn again once the
	 * size has held for a moment, because the street map under it is fitted
	 * once, at the size it is made.
	 */
	let liveW = $state(0);
	let liveH = $state(0);
	let size = $state({ w: 0, h: 0 });
	$effect(() => {
		const w = liveW;
		const h = liveH;
		if (!w || !h) return;
		if (untrack(() => size.w) === 0) {
			size = { w, h };
			return;
		}
		const t = setTimeout(() => (size = { w, h }), 200);
		return () => clearTimeout(t);
	});
	/**
	 * The timeline's panel along the foot, and how far it sits off the
	 * bottom edge, which keeps the map's data credit clear under it.
	 */
	const FOOT_H = 96;
	const FOOT_OFF = 24;
	const W = $derived(size.w);
	const H = $derived(size.h);
	/** The middle of the open ground, above the timeline. */
	const middle = $derived({ x: W / 2, y: (H - FOOT_H - FOOT_OFF) / 2 });
	const footW = $derived(Math.max(0, W - 64));
	/** The key to the lines at the top right, and the timeline: no name is placed under either. */
	const keepClear = $derived<Box[]>([
		{ x1: W - 16 - 340, y1: 16, x2: W - 16, y2: 56 },
		{ x1: 16, y1: H - FOOT_OFF - FOOT_H, x2: W - 16, y2: H - FOOT_OFF },
	]);

	// ── the day ──────────────────────────────────────────────────────────

	const slug = $derived(getLocalDateSlug(now));
	/** The day and the week are read again every five minutes, because their record grows as the day goes. */
	const turn = $derived(Math.floor(now.getTime() / 300_000));
	// A record kept from an earlier day (the map was open over midnight) is
	// not today's, so it is not drawn as today and does not hide a failure.
	const day = $derived(mapState.day?.date === slug ? mapState.day : null);
	const failed = $derived(mapState.dayFailed);
	const tries = $derived(mapState.tries);

	// A map mounted again within the same five minutes draws from the last read.
	$effect(() => {
		const s = slug;
		const read = `${s}:${turn}:${tries}`;
		if (mapState.dayRead === read) return;
		mapState.dayRead = read;
		fetchDay(s)
			.then((d) => {
				mapState.day = d;
				mapState.dayFailed = false;
			})
			.catch((e) => {
				console.error('[InboxMap] day failed:', e);
				// A newer read has started; its answer decides.
				if (mapState.dayRead !== read) return;
				mapState.dayRead = null;
				mapState.dayFailed = true;
			});
	});

	const nowMs = $derived(now.getTime());
	const bounds = $derived(day ? dayBounds(day) : null);

	/**
	 * Your places that an entry still ahead names, with where each is. A
	 * calendar entry carries only a name, and the day's own stops cover only
	 * where you have been, so a place not yet reached today is looked up
	 * among your places. Each location is asked about once, and again only
	 * when the lookup failed.
	 */
	const lookedUp = $derived(mapState.lookedUp);
	const asked = mapState.namesAsked;
	$effect(() => {
		if (!day) return;
		const names = entriesAhead(day, nowMs)
			.map((e) => e.location_name)
			.filter((name): name is string => !!name && !asked.has(name));
		if (names.length === 0) return;
		for (const name of names) asked.add(name);
		void (async () => {
			const places = await listPlaces().catch((e) => {
				console.error('[InboxMap] place lookup failed:', e);
				return null;
			});
			// The client answers an error with an empty list, so an empty list
			// is not taken as "none of these are your places": ask again later.
			if (!places || places.length === 0) {
				for (const name of names) asked.delete(name);
				return;
			}
			const found: NamedPlace[] = [];
			for (const name of names) {
				const match = namedPlace(name, places);
				if (!match) continue;
				const place = await getPlaceById(match.id).catch(() => null);
				// No answer for a place that matched: ask about this name again next time.
				if (!place) asked.delete(name);
				else if (place.latitude !== null && place.longitude !== null) found.push({ name: place.name, lat: place.latitude, lng: place.longitude });
			}
			const had = mapState.lookedUp;
			const fresh = found.filter((f) => !had.some((p) => p.name === f.name));
			if (fresh.length > 0) mapState.lookedUp = [...had, ...fresh];
		})();
	});

	// ── the week and the month ───────────────────────────────────────────

	const span = $derived(spanOf(range, now));
	/** Your server's week reads, by the week's Monday (map-state). Each is read once; this week is read again as the day goes. */
	const weeks = $derived(mapState.weeks);
	const weeksAsked = mapState.weeksAsked;
	$effect(() => {
		if (range === 'day') return;
		const thisWeek = weekStarts(spanOf('week', now))[0];
		const t = turn;
		void tries;
		for (const monday of weekStarts(span)) {
			const want = monday === thisWeek ? t : -1;
			if (weeksAsked.get(monday) === want) continue;
			weeksAsked.set(monday, want);
			getSkyWeek(monday)
				.then((w) => {
					mapState.weeks = { ...mapState.weeks, [monday]: w.days };
					if (mapState.weeksFailed.has(monday)) mapState.weeksFailed = new Set([...mapState.weeksFailed].filter((m) => m !== monday));
				})
				.catch((e) => {
					console.error('[InboxMap] week failed:', e);
					weeksAsked.delete(monday);
					mapState.weeksFailed = new Set([...mapState.weeksFailed, monday]);
				});
		}
	});
	const rangeDays = $derived.by(() => {
		if (range === 'day') return [];
		const all = new Map(Object.values(weeks).flatMap((days) => days.map((d) => [d.date, d] as const)));
		return spanDays(span).map((date) => ({ date, day: all.get(date) ?? null }));
	});
	const weeksLoaded = $derived(range === 'day' || weekStarts(span).every((m) => weeks[m]));
	/** One of the range's weeks failed to load and none of what it holds is shown. */
	const weeksFailed = $derived(range !== 'day' && weekStarts(span).some((m) => mapState.weeksFailed.has(m) && !weeks[m]));
	const loadedDays = $derived(rangeDays.flatMap((d) => (d.day ? [d.day] : [])));
	/** The places of the range, most hours first. The map names this many at most, so a month stays readable. */
	const places = $derived(rangePlaces(loadedDays).slice(0, 24));
	const legs = $derived(rangeLegs(loadedDays));
	/** Your home, when your server knows it: the place today's record titles Home. */
	const home = $derived(day ? (Object.entries(day.place_titles).find(([, t]) => t.source === 'home')?.[0] ?? null) : null);

	// ── where places are ─────────────────────────────────────────────────

	/** Places looked up by id, for pins and for the week's circles. Null when your server has no location for one. */
	const coords = $derived(mapState.coords);
	const coordsAsked = mapState.coordsAsked;
	/** Where today's stays put their places, which needs no lookup. */
	const stayCoords = $derived(new Map((day?.stays ?? []).flatMap((s) => (s.place_id ? [[s.place_id, { lat: s.latitude, lng: s.longitude }] as const] : []))));
	const geoOf = (id: string) => stayCoords.get(id) ?? coords[id] ?? null;

	const inRange = $derived(items.filter((it) => inSpan(it, span)));
	const placed = $derived(inRange.flatMap((it) => {
		const p = placeOf(it);
		return p ? [{ it, p }] : [];
	}));

	$effect(() => {
		const want = [...placed.filter(({ p }) => p.lat === null).map(({ p }) => p.id), ...places.map((p) => p.id)].filter((id) => !stayCoords.has(id) && !coordsAsked.has(id));
		if (want.length === 0) return;
		for (const id of want) coordsAsked.add(id);
		void Promise.all(want.map((id) => getPlaceById(id).catch(() => 'failed' as const))).then((found) => {
			const next = { ...mapState.coords };
			found.forEach((place, i) => {
				// A lookup that failed, or came back empty (the client answers an
				// error with null), is asked again next time. A place your server
				// answered without a location is kept as having none.
				if (place === 'failed' || place === null) coordsAsked.delete(want[i]);
				else next[want[i]] = place && place.latitude !== null && place.longitude !== null ? { lat: place.latitude, lng: place.longitude } : null;
			});
			mapState.coords = next;
		});
	});

	const dayGround = $derived(day ? geoBox(day, nowMs, lookedUp) : null);
	/** A day's pins are the ones near the day's own ground; the List still holds the rest. */
	const DAY_PIN_KM = 5;
	const pinGeo = $derived(placed.flatMap(({ it, p }) => {
		const g = p.lat !== null && p.lng !== null ? { lat: p.lat, lng: p.lng } : geoOf(p.id);
		if (!g || (range === 'day' && dayGround && !nearBox(dayGround, g, DAY_PIN_KM))) return [];
		return [{ it, id: p.id, ...g }];
	}));
	const placeGeo = $derived(places.flatMap((p) => {
		const g = geoOf(p.id);
		return g ? [{ ...p, ...g }] : [];
	}));

	// ── the ground and the drawing ───────────────────────────────────────

	/**
	 * The ground the map shows. It is built again every minute as `now`
	 * moves, so the same numbers keep the same box, and the street map under
	 * it is fitted again only when the ground really changes.
	 */
	let lastGround: GeoBox | null = null;
	const ground = $derived.by(() => {
		const next = range === 'day' ? boxAround(pinGeo, dayGround) : boxAround([...placeGeo, ...pinGeo], dayGround);
		if (sameBox(next, lastGround)) return lastGround;
		lastGround = next;
		return next;
	});

	/** How the map under the drawing places a point, once it is drawn. Null while there is no map. */
	let onMap = $state.raw<Project | null>(null);
	const project = $derived(onMap ?? (ground && W ? plainFit(ground, { w: W, h: H }) : null));
	const route = $derived(day && project ? buildRoute(day, nowMs, project, lookedUp) : null);
	const bars = $derived(day ? dayBars(day, nowMs) : []);

	const timed = $derived(bounds ? inRange.map((it) => ({ it, t: itemTime(it, bounds) })) : []);
	const clocked = $derived(timed.filter((x): x is { it: InboxItem; t: number } => x.t !== null));
	const pinnedKeys = $derived(new Set(pinGeo.map((g) => g.it.key)));

	/** Things with a time today and no place of their own, where that time falls on the route. */
	const onRoute = $derived.by(() => {
		if (!route || range !== 'day') return [];
		const taken = new Map<string, number>();
		const out: { it: InboxItem; x: number; y: number }[] = [];
		for (const { it, t } of clocked) {
			if (pinnedKeys.has(it.key)) continue;
			const p = route.at(t);
			if (!p) continue;
			const spot = `${Math.round(p.x / 8)}:${Math.round(p.y / 8)}`;
			const n = taken.get(spot) ?? 0;
			taken.set(spot, n + 1);
			out.push({ it, x: p.x + n * 24, y: p.y + 24 });
		}
		return out;
	});

	/** Things at a place, on a ring around it. */
	const pins = $derived.by(() => {
		if (!project) return [];
		const by = new Map<string, typeof pinGeo>();
		for (const g of pinGeo) by.set(g.id, [...(by.get(g.id) ?? []), g]);
		return [...by.values()].flatMap((group) => {
			const [x, y] = project(group[0].lat, group[0].lng);
			const spots = fanAround({ x, y }, group.length, middle);
			return group.map((g, i) => ({ it: g.it, ...spots[i] }));
		});
	});
	const marks = $derived([...pins, ...onRoute]);
	const pickedMark = $derived(marks.find((m) => m.it.key === picked) ?? null);

	/** The week's or month's places on the map: a circle by the hours there, and the legs between them. */
	const circles = $derived.by(() => {
		if (!project || range === 'day') return [];
		return placeGeo.map((p) => {
			const [x, y] = project(p.lat, p.lng);
			return { ...p, x, y, r: placeRadius(p.hours + p.planned, range === 'week' ? 'week' : 'month'), lived: p.hours > 0 };
		});
	});
	const lines = $derived.by(() => {
		const at = new Map(circles.map((c) => [c.id, c]));
		return legs.flatMap((l) => {
			const a = at.get(l.a);
			const b = at.get(l.b);
			return a && b ? [{ key: `${l.a}|${l.b}`, x1: a.x, y1: a.y, x2: b.x, y2: b.y, w: 1.5 + Math.min(l.times, 6) * 0.5, planned: l.planned }] : [];
		});
	});

	const zone = $derived(day?.zone);
	const clock = (ms: number) => new Date(ms).toLocaleTimeString(undefined, { timeZone: zone, hour: 'numeric', minute: '2-digit' });
	const points = (line: Pt[]) => line.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ');
	const clip = (s: string) => (s.length > 30 ? `${s.slice(0, 28).trimEnd()}…` : s);
	const about = (h: number) => (h < 1 ? 'less than an hour' : `about ${Math.round(h)} hour${Math.round(h) === 1 ? '' : 's'}`);

	// ── a place you chose on the map ─────────────────────────────────────
	/** The place whose card is open, in a week or a month. */
	let chosen = $state<string | null>(null);
	const card = $derived.by(() => {
		const c = chosen ? circles.find((x) => x.id === chosen) : null;
		if (!c) return null;
		const been = c.hours > 0 ? `You were here ${about(c.hours)} this ${range}.` : '';
		const plan = c.planned > 0 ? `Your calendar has you here ${about(c.planned)} more.` : '';
		return { name: c.name, say: [been, plan].filter(Boolean).join(' ') || `On your map this ${range}.`, here: items.filter((it) => placeOf(it)?.id === c.id) };
	});
	// A card is for the range it was opened in.
	$effect(() => {
		void range;
		chosen = null;
	});

	// ── scrubbing along the day ──────────────────────────────────────────

	/** The moment the pointer is at on the day's timeline, or null. */
	let scrub = $state<number | null>(null);
	const scrubAt = $derived(scrub !== null && route && range === 'day' ? route.at(scrub) : null);
	function whereAt(ms: number): string {
		const bar = bars.find((b) => b.from <= ms && ms < b.to);
		if (bar) return bar.label;
		return ms <= nowMs && route?.you ? 'On the way' : '';
	}

	type Tag = Wanted & { tone: '' | 'planned' | 'here' | 'note' | 'scrub' };

	/**
	 * The names on the map: where you are, the thing you picked, the scrub
	 * marker, every stop with the time you got there (a day) or the range's
	 * places (a week or a month), and each thing on the route. Each is placed
	 * clear of the others, of the marks, and of the key and the timeline
	 * (lib/inbox/labels). A thing's name is the first to go where there is no
	 * room for it; its pin still names it when pointed at.
	 */
	const tags = $derived.by(() => {
		const list: Tag[] = [];
		if (!W) return { list, spots: {} as ReturnType<typeof fitLabels> };
		// A name goes toward the middle of the map first, where there is more room.
		const right = (x: number) => x < W * 0.62;
		if (scrubAt && scrub !== null) {
			const where = whereAt(scrub);
			list.push({ key: 'scrub', text: where ? `${clock(scrub)} · ${clip(where)}` : clock(scrub), x: scrubAt.x, y: scrubAt.y, size: 18, right: right(scrubAt.x), pinned: true, tone: 'scrub' });
		}
		if (route?.you) {
			list.push({ key: 'you', text: `${clock(nowMs)} You`, x: route.you.x, y: route.you.y, size: 16, right: right(route.you.x), pinned: true, tone: 'here' });
		}
		if (pickedMark) {
			list.push({ key: 'pin', text: clip(pickedMark.it.title), x: pickedMark.x, y: pickedMark.y, size: 20, right: right(pickedMark.x), pinned: true, tone: 'here' });
		}
		if (route && range === 'day') {
			for (const s of route.stops) {
				list.push({
					key: s.key,
					// A stop you were already at when the day began has no arrival time in this day.
					text: clip(bounds && s.from <= bounds.startMs ? s.name : `${clock(s.from)} ${s.name}`),
					x: s.x,
					y: s.y,
					size: s.planned ? 14 : 12,
					right: right(s.x),
					pinned: true,
					tone: s.planned ? 'planned' : '',
				});
			}
			for (const m of onRoute) {
				if (m.it.key === picked) continue;
				const t = clocked.find((c) => c.it.key === m.it.key)?.t;
				list.push({ key: `note:${m.it.key}`, text: clip(t ? `${clock(t)} ${m.it.title}` : m.it.title), x: m.x, y: m.y, size: 20, right: right(m.x), pinned: false, tone: 'note' });
			}
		} else {
			circles.forEach((c, i) => {
				list.push({ key: `place:${c.id}`, text: clip(c.name), x: c.x, y: c.y, size: c.r * 2, right: right(c.x), pinned: i < 6, tone: c.lived ? '' : 'planned' });
			});
		}
		const taken = [...keepClear, ...list.map(markBox), ...marks.map((m) => markBox({ x: m.x, y: m.y, size: 20 }))];
		return { list, spots: fitLabels(list, taken, { w: W, h: H }) };
	});

	// ── the foot: a day ──────────────────────────────────────────────────

	/** A thing's moment on the day's timeline: its own time, or when you were or are at its place today. */
	function footTime(it: InboxItem, placeId: string | null): number | null {
		if (!bounds) return null;
		const own = itemTime(it, bounds);
		if (own !== null || !placeId || !day) return own;
		const there = day.stays.filter((s) => s.place_id === placeId).map((s) => ({ from: Date.parse(s.started_at), to: Date.parse(s.ended_at) }));
		const current = there.find((s) => s.from <= nowMs && nowMs < s.to);
		if (current) return nowMs;
		const last = there.filter((s) => s.from <= nowMs).at(-1);
		return last ? Math.max(last.from, bounds.startMs) : null;
	}
	const footItems = $derived(
		range === 'day' ? inRange.flatMap((it) => {
			const t = footTime(it, placeOf(it)?.id ?? null);
			return t !== null ? [{ it, t }] : [];
		}) : [],
	);
	const scale = $derived(bounds && footW ? clockScale(bounds, [...bars.map((b) => b.from), ...footItems.map((x) => x.t)], 0, footW) : null);
	const footMarks = $derived(scale ? stack(footItems.map((x) => ({ key: x.it.key, x: scale.x(x.t) })), 12) : {});
	const hours = $derived.by(() => {
		if (!scale || !bounds) return [];
		const out: { x: number; name: string }[] = [];
		for (let h = Math.ceil(scale.fromHour / 3) * 3; h < 24; h += 3) out.push({ x: scale.x(bounds.startMs + h * 3_600_000), name: hourLabel(h) });
		return out;
	});
	function onScrub(e: PointerEvent) {
		if (!scale || !bounds) return;
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const f = Math.min(1, Math.max(0, (e.clientX - box.left) / (box.width || 1)));
		scrub = bounds.startMs + (scale.fromHour + f * (24 - scale.fromHour)) * 3_600_000;
	}

	// ── the foot: a week and a month ─────────────────────────────────────

	/** A week's columns run from 6 in the morning to midnight. */
	const WEEK_FROM = 6;
	const weekX = (h: number) => `${((Math.min(24, Math.max(WEEK_FROM, h)) - WEEK_FROM) / (24 - WEEK_FROM)) * 100}%`;
	/** The wall-clock hour, as the week's bars count hours, so a day that changes the clocks does not shift it. */
	const nowHour = $derived(now.getHours() + now.getMinutes() / 60);
	const usual = $derived(places[0]?.id ?? null);
	const dayName = (date: string, o: Intl.DateTimeFormatOptions) => new Date(`${date}T12:00:00`).toLocaleDateString(undefined, o);
	const weekCols = $derived(
		range === 'week'
			? rangeDays.map(({ date, day: d }) => ({
					date,
					name: `${dayName(date, { weekday: 'short' })} ${dayName(date, { day: 'numeric' })}`,
					when: date < slug ? 'past' : date === slug ? 'today' : 'ahead',
					bars: d ? hourBars(d) : [],
					note: d ? dayNote(d, usual) : '',
				}))
			: [],
	);
	const monthCols = $derived.by(() => {
		if (range !== 'month') return [];
		const cols = rangeDays.map(({ date, day: d }) => {
			const away = d ? awayHours(d, home) : { lived: 0, planned: 0 };
			const when = date < slug ? 'past' : date === slug ? 'today' : 'ahead';
			return { date, when, hours: when === 'ahead' ? away.planned : away.lived, n: Number(date.slice(8)) };
		});
		const top = Math.max(8, ...cols.map((c) => c.hours));
		return cols.map((c) => ({ ...c, f: c.hours / top, label: c.n === 1 || c.n % 7 === 1 || c.when === 'today' ? String(c.n) : '' }));
	});
	const monthName = $derived(now.toLocaleDateString(undefined, { month: 'long' }));

	// ── what shows ───────────────────────────────────────────────────────

	const hasRoute = $derived(!!route?.you);
	/** Your phone has never shared where you are: no fix today and none before it. */
	const neverPlaced = $derived(!!day && day.stays.length === 0 && day.points.length === 0 && !day.last_point_before);
	const drawn = $derived(range === 'day' ? hasRoute || pins.length > 0 : circles.length > 0 || pins.length > 0 || hasRoute);
	const loaded = $derived(!!day && weeksLoaded);
	const blank = $derived(loaded && !drawn && neverPlaced);
	const sizeKey = $derived(`${W}x${H}`);
	const tone = (it: InboxItem) => {
		const th = projectOf(it);
		return th ? projectColor(th) : undefined;
	};
</script>

<div class="map-view">
	<div class="bar">
		<span class="range">{rangeLabel(range, now, now)}</span>
		<Segmented
			label="Range"
			value={range}
			options={RANGES}
			onchange={(v) => {
				range = v;
				scrub = null;
			}}
		/>
	</div>

	<section class="stage" aria-label="Map" bind:clientWidth={liveW} bind:clientHeight={liveH}>
		{#if blank}
			<div class="grid" aria-hidden="true"></div>
			<div class="blank">
				<div class="blank-card">
					<h2>No places yet.</h2>
					<p>Your day is drawn here once your phone shares where you are. Tasks with a place show up as pins.</p>
					<div class="blank-actions">
						<Button onclick={() => windowShellStore.open('/virtues/devices', { focusExisting: true })}>Connect your phone</Button>
						<Button variant="secondary" onclick={() => newTaskDialog.open()}>New task</Button>
					</div>
				</div>
			</div>
		{:else if W}
			{#if ground}
				{#key sizeKey}<RouteGround box={ground} onProject={(p) => (onMap = p)} />{/key}
			{/if}

			<svg class="lines" width={W} height={H} viewBox="0 0 {W} {H}" aria-hidden="true">
				{#each lines as l (l.key)}
					<line class="casing" x1={l.x1} y1={l.y1} x2={l.x2} y2={l.y2} style:stroke-width={l.w + 4} />
					<line class={l.planned ? 'ahead' : 'leg'} x1={l.x1} y1={l.y1} x2={l.x2} y2={l.y2} style:stroke-width={l.planned ? undefined : l.w} />
				{/each}
				{#if route}
					{#if range === 'day'}
						{#each route.bridges as line, i (i)}<polyline class="bridge" points={points(line)} />{/each}
						{#each route.runs as line, i (i)}<polyline class="casing" points={points(line)} />{/each}
					{/if}
					{#if route.ahead}<path class="casing" d={route.ahead} />{/if}
					{#if range === 'day'}
						{#each route.runs as line, i (i)}<polyline class="been" points={points(line)} />{/each}
					{/if}
					{#if route.ahead}<path class="ahead" d={route.ahead} />{/if}
				{/if}
				{#each circles as c (c.id)}
					<circle class="area" class:planned={!c.lived} cx={c.x} cy={c.y} r={c.r} />
				{/each}
				{#each tags.list as t (t.key)}
					{@const lead = tags.spots[t.key]?.lead}
					{#if lead}<line class="lead" x1={lead.x1} y1={lead.y1} x2={lead.x2} y2={lead.y2} />{/if}
				{/each}
			</svg>

			{#if route && range === 'day'}
				{#each route.stops as s (s.key)}
					<span class="stop" class:planned={s.planned} style:left="{s.x}px" style:top="{s.y}px"></span>
				{/each}
			{/if}
			{#each circles as c (c.id)}
				<button
					type="button"
					class="stop place"
					class:planned={!c.lived}
					class:on={chosen === c.id}
					style:left="{c.x}px"
					style:top="{c.y}px"
					aria-label={c.name}
					aria-pressed={chosen === c.id}
					data-tip="{c.name}, {about(c.hours + c.planned)} this {range}"
					onclick={() => (chosen = chosen === c.id ? null : c.id)}
				></button>
			{/each}
			{#if route?.you}
				<span class="you" style:left="{route.you.x}px" style:top="{route.you.y}px"></span>
			{/if}
			{#if scrubAt}
				<span class="scrub" class:ahead={scrub !== null && scrub > nowMs} style:left="{scrubAt.x}px" style:top="{scrubAt.y}px"></span>
			{/if}
			{#each marks as m (m.it.key)}
				<button
					type="button"
					class="pin"
					class:on={m.it.key === picked}
					style:left="{m.x}px"
					style:top="{m.y}px"
					style:--tone={tone(m.it)}
					aria-label={m.it.title}
					aria-pressed={m.it.key === picked}
					data-tip={m.it.key === picked ? undefined : m.it.title}
					onclick={() => onPick(m.it.key)}
				>
					<InboxMark kind={m.it.kind} glyph={m.it.glyph} />
				</button>
			{/each}
			{#each tags.list as t (t.key)}
				{@const spot = tags.spots[t.key]}
				{#if spot}
					<span class="tag {t.tone}" class:leftward={!spot.right} style:left="{spot.anchor}px" style:top="{spot.y}px">{t.text}</span>
				{/if}
			{/each}

			{#if card}
				<aside class="card glass" aria-label={card.name}>
					<div class="kicker">
						<span>Place</span>
						<IconButton icon="mynaui:x" label="Close" size="nested" onclick={() => (chosen = null)} />
					</div>
					<h3 class="ctitle">{card.name}</h3>
					<p class="csay">{card.say}</p>
					{#if card.here.length}
						<ul class="crows">
							{#each card.here as it (it.key)}
								<li><button type="button" class="crow" onclick={() => onPick(it.key)}><span class="cdot" style:background={tone(it)}></span><span class="clabel">{it.title}</span></button></li>
							{/each}
						</ul>
					{/if}
				</aside>
			{/if}

			<!-- While a place's card is open it is what you read, and the key would sit on it in a narrow map. -->
			{#if !card}
				<div class="key glass">
					<span><span class="swatch been"></span>Where you have been</span>
					<span><span class="swatch ahead"></span>The plan ahead</span>
				</div>
			{/if}

			{#if failed && !day}
				<p class="notice">
					Your server couldn't load today. <TextAction inline onclick={() => (mapState.tries += 1)}>Try again</TextAction>
				</p>
			{:else if weeksFailed}
				<p class="notice">
					Your server couldn't load this {range}. <TextAction inline onclick={() => (mapState.tries += 1)}>Try again</TextAction>
				</p>
			{:else if loaded && !drawn}
				<p class="notice">
					{range === 'day'
						? 'No location recorded today. When your phone records where you are, your day draws here as a route.'
						: `No places recorded this ${range}. When your phone records where you are, your places show here.`}
				</p>
			{/if}

			<div class="foot glass" style:height="{FOOT_H}px" style:bottom="{FOOT_OFF}px">
				{#key range}
					<div class="foot-in" in:fade>
						{#if range === 'day'}
							{#if scale && bounds}
								{@const nowX = scale.x(nowMs)}
								<!-- svelte-ignore a11y_no_static_element_interactions -->
								<div class="clock" onpointermove={onScrub} onpointerleave={() => (scrub = null)}>
									{#each hours as h (h.name)}
										<span class="hour" style:left="{h.x}px">{h.name}</span>
									{/each}
									<span class="track been" style:width="{nowX}px"></span>
									<span class="track ahead" style:left="{nowX}px"></span>
									{#each footItems as { it } (it.key)}
										{@const fm = footMarks[it.key]}
										<button
											type="button"
											class="fdot"
											class:on={it.key === picked}
											style:left="{fm.x + Math.min(fm.row, 3) * 10}px"
											style:--tone={tone(it)}
											aria-label={it.title}
											data-tip={it.title}
											onclick={() => onPick(it.key)}
										></button>
									{/each}
									{#each bars as b (b.key)}
										{@const x = scale.x(b.from)}
										{@const w = Math.max(scale.x(b.to) - x, 6)}
										<span class="tb" class:planned={b.planned} style:left="{x}px" style:width="{w}px" data-tip="{b.label}, {clock(b.from)} to {clock(b.to)}">
											{w > b.label.length * 7 + 16 ? b.label : ''}
										</span>
									{/each}
									<span class="now" style:left="{nowX}px"></span>
									{#if scrub !== null}
										<span class="scrub-line" style:left="{scale.x(scrub)}px"></span>
									{:else}
										<span class="now-name" style:left="{nowX}px">Now</span>
									{/if}
								</div>
							{/if}
						{:else if range === 'week'}
							<div class="week">
								{#each weekCols as c (c.date)}
									<div class="wday">
										<span class="wname" class:today={c.when === 'today'}>{c.name}</span>
										<div class="wtrack">
											{#if c.when === 'today'}
												<span class="track been" style:width={weekX(nowHour)}></span>
												<span class="track ahead" style:left={weekX(nowHour)}></span>
											{:else}
												<span class="track" class:been={c.when === 'past'} class:ahead={c.when === 'ahead'} style:width={c.when === 'past' ? '100%' : undefined}></span>
											{/if}
											{#each c.bars as b (b.key)}
												<span
													class="tb thin"
													class:planned={b.planned}
													style:left={weekX(b.from)}
													style:width="max(3px, calc({weekX(b.to)} - {weekX(b.from)}))"
													data-tip="{b.label}, {hourClock(b.from)} to {hourClock(b.to)}"
												></span>
											{/each}
											{#if c.when === 'today'}<span class="now" style:left={weekX(nowHour)}></span>{/if}
										</div>
										<span class="wnote">{c.note}</span>
									</div>
								{/each}
							</div>
						{:else}
							<div class="month">
								<span class="mcap">{home ? `Hours away from home, each day of ${monthName}` : `Hours at your places, each day of ${monthName}`}</span>
								<div class="mdays">
									{#each monthCols as c (c.date)}
										<div class="mday" data-tip="{dayName(c.date, { month: 'short', day: 'numeric' })}, {about(c.hours)}{c.when === 'ahead' ? ' planned' : ''}">
											<span class="mbar {c.when}" style:height="{Math.round(c.f * 100)}%"></span>
											<span class="mnum" class:today={c.when === 'today'}>{c.label}</span>
										</div>
									{/each}
								</div>
							</div>
						{/if}
					</div>
				{/key}
			</div>
		{/if}
	</section>
</div>

<style>
	.map-view {
		display: flex;
		flex-direction: column;
		flex: 1 1 auto;
		min-width: 0;
		min-height: 0;
		height: 100%;
	}
	.bar {
		display: flex;
		flex: none;
		align-items: center;
		gap: 12px;
		padding: 8px 16px;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.range {
		flex: 1 1 auto;
		min-width: 0;
		overflow: hidden;
		font-size: var(--text-label);
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
	}
	.stage {
		position: relative;
		flex: 1 1 auto;
		min-height: 0;
		overflow: hidden;
		background: var(--color-page);
	}

	/* Panels over the map, on the page's own paper. */
	.glass {
		position: absolute;
		z-index: 4;
		box-sizing: border-box;
		border: 1px solid var(--color-border-subtle);
		border-radius: var(--radius-xl);
		background: color-mix(in srgb, var(--color-page) 82%, transparent);
		-webkit-backdrop-filter: blur(16px) saturate(1.2);
		backdrop-filter: blur(16px) saturate(1.2);
	}
	.key {
		right: 16px;
		top: 16px;
		display: flex;
		gap: 16px;
		padding: 8px 12px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.key > span {
		display: flex;
		align-items: center;
		gap: 8px;
		white-space: nowrap;
	}
	.swatch {
		width: 20px;
	}
	.swatch.been {
		border-top: 3px solid var(--color-foreground);
	}
	.swatch.ahead {
		border-top: 3px dotted var(--color-primary);
	}
	.notice {
		position: absolute;
		z-index: 4;
		left: 50%;
		top: 40%;
		width: 420px;
		max-width: calc(100% - 32px);
		margin: 0;
		transform: translate(-50%, -50%);
		font-size: var(--text-label);
		line-height: 24px;
		text-align: center;
		color: var(--color-foreground-muted);
	}

	.lines {
		position: absolute;
		left: 0;
		top: 0;
		z-index: 1;
		pointer-events: none;
	}
	.lines polyline,
	.lines path,
	.lines line {
		fill: none;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	/* Paper under each line, so it stays clear of the streets it crosses. */
	.casing {
		stroke: var(--color-page);
		stroke-width: 8;
		opacity: 0.75;
	}
	.been {
		stroke: var(--color-foreground);
		stroke-width: 3.5;
	}
	/* A trip in a week or a month: the same ink, lighter, since it is drawn straight. */
	.leg {
		stroke: color-mix(in srgb, var(--color-foreground) 55%, transparent);
	}
	.ahead {
		stroke: var(--color-primary);
		stroke-width: 2.5;
		stroke-dasharray: 2 7;
	}
	/* A stretch nothing recorded, between two recorded runs. */
	.bridge {
		stroke: var(--color-border-field);
		stroke-width: 1.5;
	}
	/* The line from a name back to its mark, when the name had to sit away from it. */
	.lead {
		stroke: var(--color-foreground-muted);
		stroke-width: 1;
	}
	/* The time spent at a place over a week or a month. */
	.area {
		fill: color-mix(in srgb, var(--color-foreground) 9%, transparent);
		stroke: color-mix(in srgb, var(--color-foreground) 45%, transparent);
		stroke-width: 1;
	}
	.area.planned {
		fill: none;
		stroke: var(--color-primary);
		stroke-width: 1.5;
		stroke-dasharray: 3 4;
	}

	.stop,
	.you,
	.scrub {
		position: absolute;
		z-index: 2;
		box-sizing: border-box;
		border-radius: 50%;
		transform: translate(-50%, -50%);
	}
	.stop {
		width: 12px;
		height: 12px;
		border: 2px solid var(--color-page);
		background: var(--color-foreground);
	}
	.stop.planned {
		width: 14px;
		height: 14px;
		border: 2px solid var(--color-primary);
		background: var(--color-page);
	}
	/* A week's or month's place takes a click, which opens its card. */
	button.place {
		padding: 0;
		cursor: pointer;
		transition: transform var(--motion-hover-out) var(--ease-premium);
	}
	button.place:hover,
	button.place.on {
		transform: translate(-50%, -50%) scale(1.4);
	}
	/* The dot is 12px; the press reaches 28px. */
	button.place::after,
	.fdot::after {
		position: absolute;
		inset: -8px;
		border-radius: 50%;
		content: '';
	}
	.fdot::after {
		inset: -10px;
	}

	/* The card for the place you chose. */
	.card {
		left: 16px;
		top: 16px;
		width: 312px;
		max-width: calc(100% - 32px);
		padding: 12px 16px 16px;
	}
	.kicker {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.ctitle {
		margin: 4px 0 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		font-weight: 400;
		line-height: 1.2;
		color: var(--color-foreground);
	}
	.csay {
		margin: 8px 0 0;
		font-size: var(--text-small);
		line-height: 1.55;
		color: var(--color-foreground-muted);
	}
	.crows {
		margin: 12px -8px 0;
		padding: 0;
		list-style: none;
	}
	.crow {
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
	}
	.crow:hover {
		background: var(--hover-bg);
	}
	.cdot {
		flex: none;
		width: 8px;
		height: 8px;
		border-radius: 50%;
	}
	.clabel {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.you {
		width: 16px;
		height: 16px;
		border: 4px solid color-mix(in srgb, var(--color-primary) 24%, var(--color-page));
		background: var(--color-primary);
	}
	/* Where the moment under the pointer on the timeline falls on the route. */
	.scrub {
		z-index: 3;
		width: 18px;
		height: 18px;
		border: 2.5px solid var(--color-foreground);
		background: var(--color-page);
		pointer-events: none;
	}
	.scrub.ahead {
		border-color: var(--color-primary);
	}

	/* A thing in the Inbox at its place: its mark in its project's color, on a disc of paper. */
	.pin {
		position: absolute;
		z-index: 3;
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		padding: 0;
		border: 1px solid var(--color-border-subtle);
		border-radius: 50%;
		background: var(--color-page);
		transform: translate(-50%, -50%);
		cursor: pointer;
		transition:
			left var(--motion-layout) var(--ease-premium),
			top var(--motion-layout) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium);
	}
	.pin :global(.mark) {
		color: var(--tone, var(--color-primary));
	}
	.pin:hover {
		border-color: var(--color-foreground-muted);
		transition-duration: var(--motion-layout), var(--motion-layout), var(--motion-hover-in);
	}
	.pin.on {
		border: 1.5px solid var(--color-foreground);
	}

	.tag {
		position: absolute;
		z-index: 3;
		padding: 0 4px;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--color-page) 88%, transparent);
		font-family: var(--font-serif-ui);
		font-size: var(--text-label);
		line-height: 20px;
		white-space: nowrap;
		color: var(--color-foreground);
		pointer-events: none;
	}
	/* A name on the left of its mark ends at its anchor. */
	.tag.leftward {
		transform: translateX(-100%);
	}
	.tag.planned,
	.tag.here {
		color: var(--color-primary);
	}
	/* A thing in the Inbox: not lived yet, so its name wears a dotted line. */
	.tag.note {
		border: 1px dotted var(--color-border-field);
		font-family: var(--font-sans);
		font-size: var(--text-caption);
		line-height: 18px; /* design-ok: 20px less the 1px border, top and bottom */
		color: var(--color-foreground-muted);
	}
	.tag.scrub {
		z-index: 4;
		background: var(--color-foreground);
		font-family: var(--font-sans);
		font-size: var(--text-caption);
		color: var(--color-page);
		font-variant-numeric: tabular-nums;
	}

	/* ── the foot ── */
	.foot {
		left: 16px;
		right: 16px;
		padding: 12px 16px;
	}
	.foot-in {
		position: relative;
		height: 100%;
	}
	.clock {
		position: absolute;
		inset: 0;
	}
	.hour {
		position: absolute;
		top: 0;
		transform: translateX(-50%);
		font-size: var(--text-caption);
		line-height: 16px;
		white-space: nowrap;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}
	.track {
		position: absolute;
		top: 44px;
		left: 0;
		right: 0;
	}
	.track.been {
		right: auto;
		border-top: 2px solid var(--color-foreground);
	}
	.track.ahead {
		border-top: 2px dotted var(--color-primary);
	}
	.fdot {
		position: absolute;
		top: 20px;
		width: 8px;
		height: 8px;
		padding: 0;
		border: 0;
		border-radius: 50%;
		background: var(--tone, var(--color-primary));
		transform: translateX(-50%);
		cursor: pointer;
	}
	.fdot.on {
		outline: 2px solid var(--color-foreground);
		outline-offset: 2px;
	}
	.tb {
		position: absolute;
		top: 33px;
		box-sizing: border-box;
		height: 24px;
		padding: 0 6px;
		border-radius: var(--radius-sm);
		background: var(--color-foreground);
		overflow: hidden;
		font-size: var(--text-caption);
		line-height: 24px;
		white-space: nowrap;
		color: var(--color-page);
	}
	.tb.planned {
		border: 1px dashed var(--color-primary);
		background: color-mix(in srgb, var(--color-primary) 6%, var(--color-page));
		line-height: 22px;
		color: var(--color-primary);
	}
	.now {
		position: absolute;
		top: 16px;
		bottom: 12px;
		border-left: 2px solid var(--color-primary);
		pointer-events: none;
	}
	.now-name {
		position: absolute;
		bottom: -4px;
		transform: translateX(-50%);
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-primary);
		pointer-events: none;
	}
	.scrub-line {
		position: absolute;
		top: 14px;
		bottom: 4px;
		border-left: 1px solid var(--color-foreground);
		pointer-events: none;
	}

	.week {
		display: flex;
		gap: 12px;
		height: 100%;
	}
	.wday {
		display: flex;
		flex: 1 1 0;
		flex-direction: column;
		gap: 8px;
		min-width: 0;
	}
	.wname,
	.wnote,
	.mcap,
	.mnum {
		overflow: hidden;
		font-size: var(--text-caption);
		line-height: 16px;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground-muted);
	}
	.wnote,
	.mcap,
	.mnum {
		color: var(--color-foreground-subtle);
	}
	.wname.today,
	.mnum.today {
		color: var(--color-primary);
	}
	.wtrack {
		position: relative;
		height: 24px;
	}
	.wtrack .track {
		top: 11px;
	}
	.wtrack .now {
		top: -4px;
		bottom: -4px;
	}
	.tb.thin {
		top: 0;
		padding: 0;
	}

	.month {
		display: flex;
		flex-direction: column;
		gap: 4px;
		height: 100%;
	}
	.mdays {
		display: flex;
		flex: 1 1 auto;
		gap: 4px;
		min-height: 0;
	}
	.mday {
		display: flex;
		flex: 1 1 0;
		flex-direction: column;
		align-items: center;
		justify-content: flex-end;
		gap: 4px;
		min-width: 0;
	}
	.mbar {
		box-sizing: border-box;
		width: 60%;
		border-radius: var(--radius-sm) var(--radius-sm) 0 0;
		background: var(--color-foreground);
	}
	.mbar.today {
		background: var(--color-primary);
	}
	.mbar.ahead {
		border: 1px dashed var(--color-primary);
		border-bottom: 0;
		background: color-mix(in srgb, var(--color-primary) 6%, transparent);
	}
	.mnum {
		height: 16px;
		overflow: visible;
	}

	/* ── a new server, with no places yet ── */
	.grid {
		position: absolute;
		inset: -300px;
		transform: rotate(-9deg);
		background-color: var(--color-surface);
		background-image:
			repeating-linear-gradient(0deg, transparent 0 58px, var(--color-page) 58px 60px),
			repeating-linear-gradient(90deg, transparent 0 58px, var(--color-page) 58px 60px);
	}
	.blank {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
	}
	.blank-card {
		box-sizing: border-box;
		width: 420px;
		max-width: calc(100% - 32px);
		margin-top: -40px;
		padding: 28px 32px;
		background: var(--color-surface);
	}
	.blank-card h2 {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 1.15;
		color: var(--color-foreground);
	}
	.blank-card p {
		margin: 12px 0 0;
		font-size: var(--text-label);
		line-height: 1.55;
		color: var(--color-foreground-muted);
	}
	.blank-actions {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 24px;
	}

	@media (prefers-reduced-motion: reduce) {
		.pin,
		button.place {
			transition: none;
		}
	}
</style>
