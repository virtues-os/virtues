<script lang="ts">
	/**
	 * The Inbox as a calendar, beside the List: a Day, a Week (the default,
	 * or Day when the calendar is narrow) or a Month. A task with a time is a
	 * block at its hours, a task with only a day sits in that day's all-day
	 * strip, and your calendar's entries come from your server's calendar
	 * week (`getCalendarWeek`), all-day ones in the same strip. A task opens
	 * beside the calendar; an event opens its record. What your server noticed and what it needs have no hour, so
	 * they stay in the List.
	 */
	import { untrack } from 'svelte';
	import { Button, IconButton, TextAction } from '$lib';
	import { portal } from '$lib/actions/portal';
	import { getCalendarWeek, type ProjectSummary } from '$lib/api/client';
	import Segmented from '$lib/components/Segmented.svelte';
	import { clock, span } from '$lib/components/chat/sky';
	import { registerDrop } from '$lib/inbox/calendar-drop';
	import {
		DEFAULT_MINUTES,
		firstHour,
		hourLabel,
		layoutDay,
		placeTasks,
		RANGES,
		rangeDays,
		rangeLabel,
		shiftAnchor,
		snapHour,
		SNAP_HOURS,
		projectMinutes,
		wallClock,
		weekEvents,
		type Block,
		type CalendarRange,
	} from '$lib/inbox/calendar';
	import { calendarState as saved } from '$lib/inbox/calendar-state.svelte';
	import { dueBefore, movePatch, proposePlan, type Plan, type PlanKind } from '$lib/inbox/plan';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { toast } from 'svelte-sonner';
	import type { InboxItem } from '$lib/inbox/items';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { fromIsoDay } from '$lib/tasks/due';
	import { durationLabel } from '$lib/tasks/duration';

	let {
		items,
		picked = null,
		onPick,
		projectOf,
		projects,
		now,
		stateKey = 'default',
		lit = null,
		onLink,
		minutes = $bindable(),
	}: {
		items: InboxItem[];
		picked?: string | null;
		/** Choose a task. `el` is its block, for a popover to open beside. */
		onPick: (key: string, el?: HTMLElement) => void;
		projectOf: (it: InboxItem) => ProjectSummary | null;
		projects: ProjectSummary[];
		now: Date;
		/** Which Inbox tab this calendar belongs to, so two tabs keep their own range and day. */
		stateKey?: string;
		/** What the pointer is on, here or in the List: `k:` and a task's key, or `t:` and a project's id. Its blocks light and the rest dim. */
		lit?: string | null;
		/** The pointer moved onto a block, or off one (null). */
		onLink?: (id: string | null) => void;
		/** Each project's time in the range shown, in minutes, for the List's headings. */
		minutes?: ReadonlyMap<string, number>;
	} = $props();

	// This tab's range and day, made the first time the tab shows a calendar.
	untrack(() => {
		if (!saved.views[stateKey]) saved.views[stateKey] = { range: null, anchor: null };
	});
	const view = $derived(saved.views[stateKey] ?? { range: null, anchor: null });

	/** One hour of the time grid, in px. */
	const HOUR = 48;
	/** The shortest a block is drawn, in px, so its title still fits. */
	const MIN_BLOCK = 20;
	/** One line of a block's text, in px. A title wraps to as many as fit, up to three, and the hours take a line once there are three. */
	const LINE = 16;
	/** An all-day cell shows this many things before "More". */
	const ALL_DAY_SHOWN = 3;
	/** A month cell shows this many things, or one fewer and "More". */
	const MONTH_SHOWN = 4;
	/** Below this width, in px, a week's columns are too narrow to read, so the calendar opens on a day. */
	const NARROW = 640;
	/** How often the weeks shown are read again, in ms. */
	const REFRESH_MS = 5 * 60_000;
	const WEEKDAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
	const HOURS = Array.from({ length: 24 }, (_, h) => h);

	let width = $state(0);
	let allDayOpen = $state(false);
	let scroller = $state<HTMLElement | null>(null);

	/** Your server's home zone, from the first calendar day loaded. Events are in its hours. */
	const zone = $derived.by(() => {
		for (const w of Object.values(saved.calendarWeeks)) if (w !== 'error' && w.days[0]?.zone) return w.days[0].zone;
		return null;
	});
	const nowAt = $derived(wallClock(now, zone));
	const today = $derived(nowAt.day);
	const nowHour = $derived(nowAt.hour);

	const range = $derived<CalendarRange>(view.range ?? (width > 0 && width < NARROW ? 'day' : 'week'));
	const anchor = $derived(view.anchor ?? fromIsoDay(today));
	const days = $derived(rangeDays(range, anchor));
	const anchorDay = $derived(wallClock(anchor).day);
	const shown = $derived(range === 'day' ? [anchorDay] : days);
	const title = $derived(rangeLabel(range, anchor, now));
	const mondays = $derived(days.filter((_, i) => i % 7 === 0));

	const byId = $derived(new Map(projects.map((t) => [t.id, t])));
	const active = $derived(new Set(projects.map((t) => t.id)));
	const tasks = $derived(placeTasks(items, zone));
	const events = $derived.by(() => {
		const timed = new Map<string, Block[]>();
		const allDay = new Map<string, Block[]>();
		for (const m of mondays) {
			const w = saved.calendarWeeks[m];
			if (!w || w === 'error') continue;
			const read = weekEvents(w, active);
			for (const [day, list] of read.timed) timed.set(day, list);
			for (const [day, list] of read.allDay) allDay.set(day, list);
		}
		return { timed, allDay };
	});
	const loaded = $derived(mondays.every((m) => m in saved.calendarWeeks));
	const failed = $derived(mondays.some((m) => saved.calendarWeeks[m] === 'error'));
	/**
	 * Offer to connect a calendar only when no week read so far holds an
	 * event and none failed to load, since a failed week says nothing about
	 * whether a calendar is connected.
	 */
	const offerConnect = $derived.by(() => {
		const all = Object.values(saved.calendarWeeks);
		return !all.some((w) => w === 'error') && !all.some((w) => w !== 'error' && w.days.some((d) => d.events.length > 0));
	});

	const timedOn = (day: string): Block[] => [...(events.timed.get(day) ?? []), ...(tasks.timed.get(day) ?? [])];
	/** A day's all-day strip: your calendar's all-day entries, then tasks with only a day. */
	function allDayOn(day: string): Block[] {
		return [...(events.allDay.get(day) ?? []), ...(tasks.allDay.get(day) ?? []).map((it) => allDayBlock(it, day))];
	}
	const columns = $derived(days.map((day) => ({ day, blocks: layoutDay([...timedOn(day), ...(proposedOn.get(day) ?? [])], MIN_BLOCK / HOUR) })));
	const empty = $derived(loaded && !failed && shown.every((d) => timedOn(d).length === 0 && allDayOn(d).length === 0));

	// Fetch the calendar week behind each week shown, once; a week already saved
	// from an earlier visit is not fetched again here.
	const asked = new Set<string>();
	function fetchWeek(m: string, keepOnError: boolean) {
		if (asked.has(m)) return;
		asked.add(m);
		getCalendarWeek(m)
			.then(
				(w) => {
					saved.calendarWeeks[m] = w;
					saved.calendarReadAt[m] = Date.now();
				},
				(e) => {
					console.error('[InboxCalendar] week failed:', m, e);
					if (!keepOnError || !(m in saved.calendarWeeks)) saved.calendarWeeks[m] = 'error';
				},
			)
			.finally(() => asked.delete(m));
	}
	/** Bumped by "Try again", which asks for the weeks that failed again. */
	let retries = $state(0);
	$effect(() => {
		void retries;
		// On a return to the calendar, a week that failed or is older than a
		// refresh is read again, so an old error or old events do not linger.
		const stale = (m: string) => saved.calendarWeeks[m] === 'error' || Date.now() - (saved.calendarReadAt[m] ?? 0) > REFRESH_MS;
		for (const m of mondays) {
			const have = untrack(() => m in saved.calendarWeeks);
			if (!have) fetchWeek(m, false);
			else if (untrack(() => stale(m))) fetchWeek(m, true);
		}
	});
	// Read the weeks shown again every few minutes, so a new event or a moved
	// one shows up. A refresh that fails keeps what was there.
	$effect(() => {
		const shownWeeks = mondays;
		const timer = setInterval(() => {
			for (const m of shownWeeks) fetchWeek(m, true);
		}, REFRESH_MS);
		return () => clearInterval(timer);
	});

	// Open the time grid at the first hour worth seeing when the range or
	// its days change, and again as its events arrive, until you scroll it
	// yourself.
	let scrollKey = '';
	let scrollEl: HTMLElement | null = null;
	let userScrolled = false;
	let selfScroll = false;
	$effect(() => {
		if (!scroller || range === 'month') return;
		const key = `${range}|${shown[0]}`;
		const top = firstHour(shown.flatMap(timedOn)) * HOUR;
		if (key !== scrollKey || scroller !== scrollEl) {
			scrollKey = key;
			scrollEl = scroller;
			userScrolled = false;
		} else if (userScrolled) return;
		if (scroller.scrollTop !== top) {
			selfScroll = true;
			scroller.scrollTop = top;
		}
	});
	function onScroll() {
		if (selfScroll) selfScroll = false;
		else userScrolled = true;
	}

	function setRange(next: CalendarRange) {
		// Day view opens on today when today is in the week shown.
		if (next === 'day' && range !== 'day' && days.includes(today)) view.anchor = fromIsoDay(today);
		view.range = next;
	}
	function shift(by: number) {
		view.anchor = shiftAnchor(range, anchor, by, fromIsoDay(today));
	}
	function openDay(day: string) {
		view.anchor = fromIsoDay(day);
		view.range = 'day';
	}
	function retry() {
		for (const m of mondays) if (saved.calendarWeeks[m] === 'error') delete saved.calendarWeeks[m];
		retries += 1;
	}

	function colorOf(b: Block): string | null {
		const th = b.item ? projectOf(b.item) : b.projectId ? byId.get(b.projectId) : null;
		return th ? projectColor(th) : null;
	}
	function openBlock(b: Block, el?: HTMLElement) {
		if (justDragged) return;
		if (b.item) onPick(b.item.key, el);
		else if (b.url) windowShellStore.openTabFromRoute(b.url, { label: b.title, focusExisting: true });
	}
	/** A day before today, or an hour already over. An all-day entry or task (`end` -1) stays bright through its day. */
	const isPast = (b: Block) => b.day < today || (b.day === today && b.end >= 0 && b.end <= nowHour);
	const weekday = (day: string) => WEEKDAYS[(fromIsoDay(day).getDay() + 6) % 7];
	const dateNum = (day: string) => Number(day.slice(8));
	const spoken = (day: string) => fromIsoDay(day).toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
	const inMonth = (day: string) => Number(day.slice(5, 7)) === anchor.getMonth() + 1;
	const hidden = (day: string) => range === 'day' && day !== anchorDay;
	/**
	 * Columns animate only once the calendar has its width. Before that it
	 * cannot tell Day from Week on a phone, and the first switch would play
	 * as a slide.
	 */
	let settled = $state(false);
	$effect(() => {
		if (width > 0 && !settled) requestAnimationFrame(() => (settled = true));
	});

	/** A month cell's things: its all-day entries and tasks first, then by the hour. */
	function monthThings(day: string): Block[] {
		return [...allDayOn(day), ...[...timedOn(day), ...(proposedOn.get(day) ?? [])].sort((a, b) => a.start - b.start)];
	}
	// ── a block and its row light together ─────────────────────────────────
	/** The project a block is in: an event's own, or its task's. */
	const projectIdOf = (b: Block): string | null => b.projectId ?? (b.item ? (projectOf(b.item)?.id ?? null) : null);
	const linkOf = (b: Block): string | null => (b.item ? `k:${b.item.key}` : b.projectId ? `t:${b.projectId}` : null);
	const litOn = (b: Block) => !!lit && ((!!b.item && lit === `k:${b.item.key}`) || (!!projectIdOf(b) && lit === `t:${projectIdOf(b)}`));
	const allDayBlock = (it: InboxItem, day: string): Block => ({ key: it.key, day, start: -1, end: -1, title: it.title, item: it, projectId: it.projectId });
	const inRange = $derived(range === 'month' ? days.filter(inMonth) : shown);
	const rangeBlocks = $derived(inRange.flatMap(timedOn));
	/** Something in the range is lit, so everything else steps back. A lit task that is not on the calendar dims nothing. */
	const dimming = $derived(!!lit && (rangeBlocks.some(litOn) || inRange.some((d) => allDayOn(d).some(litOn))));
	$effect(() => {
		minutes = projectMinutes(rangeBlocks.map((b) => ({ ...b, projectId: projectIdOf(b) })));
	});
	const enter = (b: Block) => () => onLink?.(linkOf(b));
	const leave = () => onLink?.(null);

	// ── a plan, proposed until you keep it ─────────────────────────────────
	let plan = $state<Plan | null>(null);
	/** Moves you took out of the plan, by task key. */
	let dropped = $state<ReadonlySet<string>>(new Set());
	let keeping = $state(false);
	const moves = $derived(plan ? plan.moves.filter((m) => !dropped.has(m.key)) : []);
	/** The tasks a plan moves; where they are now shows faded. */
	const moving = $derived(new Set(moves.map((m) => m.key)));
	const proposedOn = $derived.by(() => {
		const out = new Map<string, Block[]>();
		for (const m of moves) {
			const b: Block = { key: `plan:${m.key}`, day: m.day, start: m.start, end: m.end, title: m.title, item: m.item, projectId: m.item.projectId };
			const list = out.get(m.day);
			if (list) list.push(b);
			else out.set(m.day, [b]);
		}
		return out;
	});
	const isProposed = (b: Block) => b.key.startsWith('plan:');
	const isMoving = (b: Block) => !isProposed(b) && !!b.item && moving.has(b.item.key);
	const planLabel = $derived(range === 'day' ? (anchorDay === today ? 'Plan today' : 'Plan this day') : range === 'week' ? 'Plan this week' : 'Plan this month');
	const placeLabel = $derived(range === 'day' ? 'Place this day’s tasks' : range === 'week' ? 'Place this week’s tasks' : 'Place this month’s tasks');

	function propose(kind: PlanKind, alt = false) {
		dropped = new Set();
		plan = proposePlan(kind, {
			days: range === 'month' ? days.filter(inMonth) : shown,
			today,
			nowHour,
			timed: timedOn,
			allDay: (d) => tasks.allDay.get(d) ?? [],
			alt,
		});
	}
	const planDefault = () => propose(range === 'day' && anchorDay === today ? 'today' : 'week');
	function planMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: r.left, y: r.bottom + 4 }, [
			{ id: 'week', label: placeLabel, description: 'Fits what has no time yet around your calendar.', action: () => propose('week') },
			{ id: 'today', label: 'Plan the rest of today', description: 'Only today, starting from now.', disabled: !days.includes(today), action: () => propose('today') },
			{ id: 'evenings', label: 'Keep my evenings free', description: 'Moves tasks out of the hours after 6:00 PM.', dividerBefore: true, action: () => propose('evenings') },
		]);
	}
	function leaveOut(key: string) {
		dropped = new Set([...dropped, key]);
	}
	async function keep() {
		if (!plan || keeping) return;
		const kept = moves.filter((m) => m.item.task);
		const before = new Map(kept.map((m) => [m.item.task!.id, dueBefore(m.item)]));
		keeping = true;
		const results = await Promise.allSettled(kept.map((m) => tasksStore.update(m.item.task!.id, movePatch(m, zone))));
		keeping = false;
		plan = null;
		const saved = kept.filter((_, i) => results[i].status === 'fulfilled').map((m) => m.item.task!.id);
		if (saved.length < kept.length) {
			console.error('[InboxCalendar] keeping the plan failed:', results.filter((r) => r.status === 'rejected'));
			toast.error("Your server couldn't save all of that plan", { description: 'What it saved is on the calendar. Try again for the rest' });
		}
		if (!saved.length) return;
		toast('Plan kept.', {
			action: {
				label: 'Undo',
				onClick: () =>
					void Promise.allSettled(saved.map((id) => tasksStore.update(id, before.get(id)!))).then((rs) => {
						if (rs.some((r) => r.status === 'rejected')) toast.error("Your server couldn't put every task back", { description: 'Check their times on the calendar' });
					}),
			},
		});
	}
	// A plan is for the range it was made for.
	$effect(() => {
		void range;
		void anchorDay;
		untrack(() => (plan = null));
	});

	// ── dragging tasks onto the calendar and around it ─────────────────────
	/** Where a dragged task would land: hours on a day, or a day with no time (`start` -1). */
	let landing = $state<Block | null>(null);
	/** The task being moved or stretched on the calendar; its block fades while it does. */
	let carrying = $state<string | null>(null);
	/** A drag just ended, so the click that follows it opens nothing. */
	let justDragged = false;
	let calEl = $state<HTMLElement | null>(null);

	/** How long a task is on the grid, in hours. */
	const lengthOf = (it: InboxItem) => (it.task?.duration_minutes && it.task.duration_minutes > 0 ? it.task.duration_minutes : DEFAULT_MINUTES) / 60;
	/** The hour a task already has on this calendar's clock, or null for a task with no time. */
	const hourOf = (it: InboxItem) => (it.task?.planned_at ? wallClock(new Date(it.task.planned_at), zone).hour : null);

	/** The day column, all-day cell or month cell under a point on this calendar. */
	function cellAt(x: number, y: number): { day: string; el: HTMLElement } | null {
		const el = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-day]');
		return el?.dataset.day && calEl?.contains(el) ? { day: el.dataset.day, el } : null;
	}

	/**
	 * Where `it` lands with the pointer at `x`, `y`. On the grid it starts at
	 * the pointer's quarter hour, less `grab` hours (where on its block you
	 * took hold of it). In the all-day row it keeps only the day. In a month
	 * cell it keeps its hour if it has one.
	 */
	function landAt(x: number, y: number, it: InboxItem, grab = 0): Block | null {
		const cell = cellAt(x, y);
		if (!cell) return null;
		const base = { key: `drop:${it.key}`, day: cell.day, title: it.title, item: it, projectId: it.projectId };
		if (cell.el.classList.contains('col')) {
			const len = Math.min(24, lengthOf(it));
			const start = Math.min(24 - len, Math.max(0, snapHour((y - cell.el.getBoundingClientRect().top) / HOUR - grab)));
			return { ...base, start, end: start + len };
		}
		const hour = cell.el.classList.contains('cell') ? hourOf(it) : null;
		return hour == null ? { ...base, start: -1, end: -1 } : { ...base, start: hour, end: Math.min(24, hour + lengthOf(it)) };
	}

	const landed = (l: Block) => `${fromIsoDay(l.day).toLocaleDateString('en-US', { weekday: 'long', month: 'short', day: 'numeric' })}${l.start >= 0 ? `, ${clock(l.start)}` : ''}`;

	/**
	 * Dropped on an hour, a task is planned for it and its due day stays.
	 * Dropped on the all-day row, the row of due days, it is due that day and
	 * no longer planned. Undo puts back what it had.
	 */
	async function place(it: InboxItem, l: Block) {
		const task = it.task;
		if (!task) return;
		const before = dueBefore(it);
		const patch = l.start >= 0 ? movePatch(l, zone) : { due_on: l.day, planned_at: null };
		const same = (a: string | null, b: string | null) => (a === null ? b === null : b !== null && Date.parse(a) === Date.parse(b));
		if ('due_on' in patch ? patch.due_on === before.due_on && before.planned_at === null : same(patch.planned_at, before.planned_at)) return;
		try {
			await tasksStore.update(task.id, patch);
		} catch (e) {
			console.error('[InboxCalendar] move failed:', e);
			toast.error("Your server couldn't move that task", { description: 'It is back where it was. Try again' });
			return;
		}
		toast(l.start >= 0 ? `Planned for ${landed(l)}.` : `Due ${landed(l)} now.`, {
			description: task.title,
			action: { label: 'Undo', onClick: () => void tasksStore.update(task.id, before).catch(() => toast.error("Your server couldn't move it back", { description: 'Check its day on the calendar' })) },
		});
	}

	/** Make a task `minutes` long, from stretching its block. */
	async function stretch(it: InboxItem, minutes: number) {
		const task = it.task;
		if (!task || minutes === task.duration_minutes) return;
		const before = task.duration_minutes ?? null;
		try {
			await tasksStore.update(task.id, { duration_minutes: minutes });
		} catch (e) {
			console.error('[InboxCalendar] duration failed:', e);
			toast.error("Your server couldn't change how long that takes", { description: 'Try again' });
			return;
		}
		toast(`Takes ${durationLabel(minutes)} now.`, {
			description: task.title,
			action: { label: 'Undo', onClick: () => void tasksStore.update(task.id, { duration_minutes: before }).catch(() => toast.error("Your server couldn't change it back")) },
		});
	}

	/**
	 * A press on a task's block that moves 4px drags it: to another time or
	 * day, or to the all-day row to take its time away. A press on its
	 * bottom edge (`stretch`) changes how long it takes instead.
	 */
	function pressBlock(e: PointerEvent, b: Block, stretching = false) {
		const it = b.item;
		if (e.button !== 0 || e.pointerType !== 'mouse' || !it?.task || isProposed(b)) return;
		if (stretching) e.stopPropagation();
		const x0 = e.clientX;
		const y0 = e.clientY;
		const box = (e.currentTarget as HTMLElement).closest('.blk, .chip')?.getBoundingClientRect();
		const grab = !stretching && b.start >= 0 && box && box.height > 0 ? (y0 - box.top) / HOUR : 0;
		let moved = false;
		const move = (ev: PointerEvent) => {
			if (!moved) {
				if (Math.abs(ev.clientX - x0) + Math.abs(ev.clientY - y0) < 4) return;
				moved = true;
				carrying = it.key;
				window.getSelection()?.removeAllRanges();
			}
			pointer = { x: ev.clientX, y: ev.clientY };
			if (!stretching) {
				landing = landAt(ev.clientX, ev.clientY, it, grab);
				return;
			}
			const col = calEl?.querySelector<HTMLElement>(`.col[data-day="${b.day}"]`);
			if (!col) return;
			const end = Math.min(24, Math.max(b.start + SNAP_HOURS, snapHour((ev.clientY - col.getBoundingClientRect().top) / HOUR)));
			landing = { ...b, key: `drop:${it.key}`, end };
		};
		const up = (ev: PointerEvent) => {
			window.removeEventListener('pointermove', move);
			window.removeEventListener('pointerup', up);
			window.removeEventListener('pointercancel', up);
			if (!moved) return;
			justDragged = true;
			setTimeout(() => (justDragged = false), 0);
			const l = landing;
			landing = null;
			carrying = null;
			if (!l || ev.type !== 'pointerup') return;
			if (stretching) void stretch(it, Math.round((l.end - l.start) * 60));
			else void place(it, l);
		};
		window.addEventListener('pointermove', move);
		window.addEventListener('pointerup', up);
		window.addEventListener('pointercancel', up);
	}

	// Take tasks dragged out of the List beside this calendar.
	$effect(() =>
		registerDrop(stateKey, {
			over: (x, y, key) => {
				const it = items.find((i) => i.key === key);
				landing = it?.task ? landAt(x, y, it) : null;
				pointer = { x, y };
				return !!landing;
			},
			drop: (x, y, key) => {
				const it = items.find((i) => i.key === key);
				const l = it?.task ? landAt(x, y, it) : null;
				landing = null;
				if (!it || !l) return false;
				void place(it, l);
				return true;
			},
			leave: () => (landing = null),
		}),
	);
	/** Where the pointer is while it carries a task, for the time shown beside it. */
	let pointer = $state<{ x: number; y: number } | null>(null);
	$effect(() => {
		if (!landing) pointer = null;
	});
	/** What the time beside the pointer says. */
	const landingWords = (l: Block) => (l.start >= 0 ? span(l.start, l.end) : `${fromIsoDay(l.day).toLocaleDateString('en-US', { weekday: 'long' })}, no time`);
	/**
	 * In a week, a Saturday or Sunday with nothing on it takes half a column,
	 * so the weekdays beside the List have room for their titles.
	 */
	const slim = (day: string) => range === 'week' && fromIsoDay(day).getDay() % 6 === 0 && timedOn(day).length === 0 && allDayOn(day).length === 0;
	const isCarried = (b: Block) => !!carrying && !!b.item && b.item.key === carrying && !isProposed(b);
	const landsOn = (day: string, allDay: boolean) => !!landing && landing.day === day && (landing.start < 0) === allDay;

	const emptyWord = $derived(range === 'day' ? 'day' : range === 'week' ? 'week' : 'month');
</script>

{#snippet chip(b: Block)}
	{@const color = colorOf(b)}
	{#if b.item || b.url}
		<button type="button" class="chip" class:event={!b.item} class:task={!!b.item} class:edged={!!color} style:--edge={color} class:on={!!b.item && b.item.key === picked} class:past={isPast(b) && !isProposed(b)} class:prop={isProposed(b)} class:ghost={isMoving(b)} class:carried={isCarried(b)} class:lit={dimming && litOn(b)} class:dim={dimming && !litOn(b)} data-inbox-key={isProposed(b) ? undefined : b.item?.key} onpointerdown={(e) => pressBlock(e, b)} onclick={(e) => (isProposed(b) && b.item ? leaveOut(b.item.key) : openBlock(b, e.currentTarget))} onmouseenter={enter(b)} onmouseleave={leave} data-tip={isProposed(b) ? 'Proposed. Click to leave it out' : b.title}>
			<span class="label">{b.title}</span>
		</button>
	{:else}
		<span class="chip event" class:edged={!!color} style:--edge={color} class:past={isPast(b)} class:lit={dimming && litOn(b)} class:dim={dimming && !litOn(b)} data-tip={b.title}><span class="label">{b.title}</span></span>
	{/if}
{/snippet}

{#snippet emptyCard(month: boolean)}
	<div class="empty" class:full={month}>
		<div class="card">
			<h2 class="headline">Your {emptyWord} is open.</h2>
			{#if offerConnect}
				<p class="say">Tasks with a time show up here. Connect a calendar and your events show up too.</p>
			{:else}
				<p class="say">Tasks with a time and your calendar's events show up here.</p>
			{/if}
			<div class="actions">
				{#if offerConnect}
					<Button onclick={() => windowShellStore.openTabFromRoute('/sources', { focusExisting: true })}>Connect a calendar</Button>
				{/if}
				<Button variant={offerConnect ? 'secondary' : 'primary'} onclick={() => newTaskDialog.open()}>New task</Button>
			</div>
		</div>
	</div>
{/snippet}

<section class="calendar" class:settled class:carrying={!!carrying || !!landing} aria-label="Calendar" bind:clientWidth={width} bind:this={calEl} data-cal-drop={stateKey}>
	<div class="head" class:stacked={width > 0 && width < 420}>
		<h3 class="range">{title}</h3>
		{#if failed}
			<span class="failed">Your calendar's events did not load. <TextAction inline onclick={retry}>Try again</TextAction></span>
		{/if}
		<span class="nav">
			<TextAction quiet onclick={() => (view.anchor = null)}>Today</TextAction>
			<IconButton icon="mynaui:chevron-left" label="Earlier" size="nested" onclick={() => shift(-1)} />
			<IconButton icon="mynaui:chevron-right" label="Later" size="nested" onclick={() => shift(1)} />
		</span>
		<Segmented label="Range" value={range} options={RANGES} onchange={setRange} />
		<span class="planbtn">
			<Button onclick={planDefault}>{planLabel}</Button>
			<IconButton icon="mynaui:chevron-down" label="More ways to plan" size="nested" onclick={planMenu} />
		</span>
	</div>

	{#if plan}
		<div class="proposal" role="status">
			<p class="pkick"><span class="psw"></span>Proposed. Nothing has changed yet.</p>
			<p class="ptitle">{plan.title}</p>
			<p class="pnote">{plan.note}</p>
			<div class="pacts">
				{#if moves.length}
					<Button onclick={keep} loading={keeping}>Keep this plan</Button>
					<Button variant="ghost" onclick={() => plan && propose(plan.kind, !plan.alt)}>Try again</Button>
				{/if}
				<Button variant="ghost" onclick={() => (plan = null)}>{moves.length ? 'Cancel' : 'Close'}</Button>
			</div>
		</div>
	{/if}

	{#if range !== 'month'}
		<div class="days">
			<span class="gutter"></span>
			{#each days as day (day)}
				<div class="dhead" class:gone={hidden(day)} class:slim={slim(day)} inert={hidden(day)} class:today={day === today}>
					<span class="dname">{weekday(day)}</span>
					<span class="dnum">{dateNum(day)}</span>
				</div>
			{/each}
		</div>

		<!-- Always drawn, so a task can be dropped on a day with no time. -->
		<div class="allday">
			<span class="gutter caption">All day</span>
			{#each days as day (day)}
				{@const list = allDayOn(day)}
				<div class="acell" data-day={day} class:gone={hidden(day)} class:slim={slim(day)} inert={hidden(day)}>
					{#if landing && landsOn(day, true)}<span class="chip drop" aria-hidden="true"><span class="label">{landing.title}</span></span>{/if}
					{#each allDayOpen ? list : list.slice(0, ALL_DAY_SHOWN) as b (b.key)}
						{@render chip(b)}
					{/each}
					{#if list.length > ALL_DAY_SHOWN}
						<span class="more"><TextAction quiet onclick={() => (allDayOpen = !allDayOpen)}>{allDayOpen ? 'Fewer' : 'More'}</TextAction></span>
					{/if}
				</div>
			{/each}
		</div>

		<div class="body">
			<div class="scroller" bind:this={scroller} onscroll={onScroll}>
				<div class="grid" style:height="{24 * HOUR}px">
					<div class="gutter hours">
						{#each HOURS as h (h)}
							{#if h > 0}<span class="hour" style:top="{h * HOUR - 8}px">{hourLabel(h)}</span>{/if}
						{/each}
					</div>
					<div class="cols">
						{#each HOURS as h (h)}
							{#if h > 0}<span class="line" style:top="{h * HOUR}px"></span>{/if}
						{/each}
						{#each columns as col (col.day)}
							<div class="col" data-day={col.day} class:gone={hidden(col.day)} class:slim={slim(col.day)} class:target={!!landing && landsOn(col.day, false)} inert={hidden(col.day)} role="group" aria-label={spoken(col.day)}>
								{#if landing && landsOn(col.day, false)}
									{#each HOURS as hh (hh)}<span class="half" style:top="{hh * HOUR + HOUR / 2}px" aria-hidden="true"></span>{/each}
									<div class="blk drop" style="top: {landing.start * HOUR + 1}px; height: {Math.max((landing.end - landing.start) * HOUR - 2, MIN_BLOCK)}px; left: 4px; right: 2px; --lines: 2" aria-hidden="true">
										<span class="label">{landing.title}</span>
									</div>
								{/if}
								{#each col.blocks as b (b.key)}
									{@const color = colorOf(b)}
									{@const h = Math.max((b.end - b.start) * HOUR - 2, MIN_BLOCK)}
									{@const fit = Math.max(1, Math.floor((h - 2) / LINE))}
									{@const timed = fit >= 3}
									{@const lines = Math.min(timed ? fit - 1 : fit, 3)}
									{@const style = `top: ${b.start * HOUR + 1}px; height: ${h}px; left: calc(${(b.lane / b.lanes) * 100}% + 4px); width: calc(${100 / b.lanes}% - 6px)`}
									{#if b.item || b.url}
										<button
											type="button"
											class="blk"
											class:event={!b.item}
											class:task={!!b.item}
											class:edged={!!color}
											style:--edge={color}
											style:--lines={lines}
											class:on={!!b.item && b.item.key === picked}
											class:past={isPast(b) && !isProposed(b)}
											class:prop={isProposed(b)}
											class:ghost={isMoving(b)}
											class:carried={isCarried(b)}
											class:lit={dimming && litOn(b)}
											class:dim={dimming && !litOn(b)}
											data-inbox-key={isProposed(b) ? undefined : b.item?.key}
											{style}
											onpointerdown={(e) => pressBlock(e, b)}
											onclick={(e) => (isProposed(b) && b.item ? leaveOut(b.item.key) : openBlock(b, e.currentTarget))}
											onmouseenter={enter(b)}
											onmouseleave={leave}
											data-tip={isProposed(b) ? 'Proposed. Click to leave it out' : b.title}
										>
											<span class="label">{b.title}</span>
											{#if timed}<span class="time">{span(b.start, b.end)}</span>{/if}
											{#if b.item?.task && !isProposed(b)}
												<!-- svelte-ignore a11y_no_static_element_interactions -->
												<span class="grip" onpointerdown={(e) => pressBlock(e, b, true)}></span>
											{/if}
										</button>
									{:else}
										<div class="blk event" class:edged={!!color} style:--edge={color} style:--lines={lines} class:past={isPast(b)} class:lit={dimming && litOn(b)} class:dim={dimming && !litOn(b)} {style} data-tip={b.title}>
											<span class="label">{b.title}</span>
											{#if timed}<span class="time">{span(b.start, b.end)}</span>{/if}
										</div>
									{/if}
								{/each}
								{#if col.day === today}
									<span class="now" style:top="{nowHour * HOUR - 1}px"></span>
									<span class="now-dot" style:top="{nowHour * HOUR - 4}px"></span>
								{/if}
							</div>
						{/each}
					</div>
				</div>
			</div>
			{#if empty}{@render emptyCard(false)}{/if}
		</div>
	{:else}
		<div class="days">
			{#each WEEKDAYS as w (w)}
				<div class="dhead"><span class="dname">{w}</span></div>
			{/each}
		</div>
		<div class="body">
			<div class="month">
				{#each [0, 1, 2, 3, 4, 5] as row (row)}
					<div class="week">
						{#each days.slice(row * 7, row * 7 + 7) as day (day)}
							{@const things = monthThings(day)}
							{@const cut = things.length > MONTH_SHOWN}
							<div class="cell" data-day={day} role="group" aria-label={spoken(day)}>
								<span class="cnum" aria-hidden="true" class:other={!inMonth(day)} class:today={day === today}>{dateNum(day)}</span>
								{#if landing && landing.day === day}<span class="chip drop" aria-hidden="true"><span class="label">{landing.title}</span></span>{/if}
								{#each cut ? things.slice(0, MONTH_SHOWN - 1) : things as b (b.key)}
									{@render chip(b)}
								{/each}
								{#if cut}
									<span class="more"><TextAction quiet onclick={() => openDay(day)}>More</TextAction></span>
								{/if}
							</div>
						{/each}
					</div>
				{/each}
			</div>
			{#if empty}{@render emptyCard(true)}{/if}
		</div>
	{/if}

	{#if landing && pointer}
		<span class="beside" use:portal style:left="{pointer.x + 14}px" style:top="{pointer.y + 16}px" aria-hidden="true">{landingWords(landing)}</span>
	{/if}

	<div class="legend">
		<span class="lg"><span class="sw event"></span>Calendar</span>
		<span class="lg"><span class="sw task"></span>Task</span>
		{#if plan}<span class="lg"><span class="sw prop"></span>Proposed</span>{/if}
	</div>
</section>

<style>
	.calendar {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
		min-width: 0;
	}
	/* The header keeps its own height: as a flex child of the calendar it
	   would otherwise shrink, and a wrapped second line would run into the
	   day names below. */
	.head {
		flex: none;
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 48px;
		padding: 4px 12px 4px 16px;
		box-sizing: border-box;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	/* In a phone-wide pane the range takes its own line above the controls. */
	.head.stacked {
		flex-wrap: wrap;
		row-gap: 4px;
		padding-top: 8px;
		padding-bottom: 8px;
	}
	.head.stacked .range {
		flex-basis: 100%;
	}
	.range {
		flex: 1 1 auto;
		min-width: 0;
		margin: 0;
		overflow: hidden;
		font-family: var(--font-sans);
		font-size: var(--text-label);
		font-weight: 400;
		line-height: 20px;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
	}
	.failed {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.nav {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.gutter {
		flex: none;
		width: 52px;
	}
	.caption {
		font-size: var(--text-caption);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		text-align: right;
		padding-right: 8px;
		box-sizing: border-box;
	}

	/* Day names, and the all-day strip under them. */
	.days,
	.allday {
		display: flex;
		flex-shrink: 0;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.days {
		height: 40px;
	}
	.dhead,
	.acell,
	.col {
		flex: 1 1 0;
		min-width: 0;
	}
	.slim {
		flex-grow: 0.5;
	}
	.settled .dhead,
	.settled .acell,
	.settled .col {
		transition:
			flex-grow var(--motion-layout) var(--ease-premium),
			opacity var(--motion-state) var(--ease-premium);
	}
	/* Day view keeps the week's columns and narrows every day but one to nothing. */
	.gone {
		flex-grow: 0;
		opacity: 0;
		overflow: hidden;
		padding-left: 0 !important;
		padding-right: 0 !important;
		border-left-width: 0 !important;
	}
	.dhead {
		display: flex;
		align-items: center;
		gap: 6px;
		padding-left: 8px;
		overflow: hidden;
		white-space: nowrap;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.dnum {
		font-size: var(--text-label);
		color: var(--color-foreground);
		font-variant-numeric: tabular-nums;
	}
	/* Today is the one date in the accent. */
	.dhead.today,
	.dhead.today .dnum {
		color: var(--color-primary);
	}
	.allday {
		padding: 4px 0;
	}
	.acell {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 0 4px;
		border-left: 1px solid var(--color-border-subtle);
		box-sizing: border-box;
	}

	/* The time grid. */
	.body {
		position: relative;
		flex: 1 1 auto;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.scroller {
		flex: 1 1 auto;
		min-height: 0;
		overflow-y: auto;
	}
	.grid {
		position: relative;
		display: flex;
	}
	.hours {
		position: relative;
	}
	.hour {
		position: absolute;
		right: 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
		white-space: nowrap;
	}
	.cols {
		position: relative;
		flex: 1 1 auto;
		display: flex;
		min-width: 0;
	}
	.line {
		position: absolute;
		left: 0;
		right: 0;
		height: 1px;
		background: var(--color-border-subtle);
	}
	.col {
		position: relative;
		border-left: 1px solid var(--color-border-subtle);
	}
	.blk {
		position: absolute;
		display: flex;
		flex-direction: column;
		box-sizing: border-box;
		margin: 0;
		padding: 1px 6px;
		overflow: hidden;
		border: 1px solid transparent;
		border-radius: var(--radius-sm);
		font: inherit;
		font-size: var(--text-caption);
		line-height: 16px;
		text-align: left;
		color: var(--color-foreground);
		transition:
			opacity var(--motion-state) var(--ease-premium),
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium);
	}
	button.blk,
	button.chip {
		cursor: pointer;
	}
	.event {
		background: var(--fill-bg);
	}
	.task {
		background: var(--color-page);
		border-color: var(--color-border);
	}
	button.event:hover {
		background: var(--active-bg);
		transition-duration: var(--motion-hover-in);
	}
	button.task:hover {
		border-color: var(--color-border-strong);
		transition-duration: var(--motion-hover-in);
	}
	.task.on {
		border-color: var(--color-foreground);
		background: var(--active-bg);
	}
	.past {
		opacity: 0.5;
	}
	/* A plan's blocks, proposed until you keep it, and where those tasks are now. */
	.prop {
		background: color-mix(in srgb, var(--color-primary) 8%, transparent);
		border: 1px dashed var(--color-primary);
	}
	button.prop:hover {
		background: color-mix(in srgb, var(--color-primary) 14%, transparent);
	}
	.ghost {
		opacity: 0.45;
	}
	/* Where a dragged task would land. */
	.drop {
		z-index: 2;
		pointer-events: none;
		background: color-mix(in srgb, var(--color-primary) 10%, var(--color-page));
		border: 1px solid var(--color-primary);
	}
	.carrying,
	.carrying * {
		cursor: grabbing !important;
	}
	/* The bottom edge of a task's block: drag it to change how long the task takes. */
	.grip {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 6px;
		cursor: ns-resize;
	}
	.ghost .label {
		text-decoration: line-through;
	}
	/* What a thing belongs to is its left edge, in its project's color. An event
	   keeps its wash and a task its paper, so the edge only says which project. */
	.edged,
	.edged.lit,
	.edged.on {
		border-left: 3px solid var(--edge);
		padding-left: 5px;
	}
	/* A block you are moving waits faded where it was. */
	.carried {
		opacity: 0.35;
	}
	/* While something is carried the hour lines firm up, and the day it would
	   land on shows its half hours. */
	.carrying .line {
		background: var(--color-border);
	}
	.half {
		position: absolute;
		left: 0;
		right: 0;
		border-top: 1px dashed var(--color-border-subtle);
		pointer-events: none;
	}
	.col.target {
		background: color-mix(in srgb, var(--color-primary) 4%, transparent);
	}
	.beside {
		position: fixed;
		z-index: var(--z-popover);
		padding: 2px 8px;
		border-radius: var(--radius-sm);
		background: var(--color-foreground);
		color: var(--color-page);
		font-size: var(--text-caption);
		line-height: 20px;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
		pointer-events: none;
	}
	.planbtn {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
	.proposal {
		flex: none;
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 12px 16px;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.proposal p {
		margin: 0;
	}
	.pkick {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.psw {
		width: 12px;
		height: 8px;
		box-sizing: border-box;
		border: 1px dashed var(--color-primary);
		border-radius: var(--radius-xs);
	}
	.ptitle {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		color: var(--color-foreground);
	}
	.pnote {
		font-size: var(--text-small);
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}
	.pacts {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 6px;
	}
	/* The pointer is on a task or a project, here or in the List: its time lights and the rest steps back. */
	.dim {
		opacity: 0.28;
	}
	.lit {
		opacity: 1;
		border-color: var(--color-foreground);
	}
	.label {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* On the grid a title wraps to the lines its block has room for (`--lines`), then ends in an ellipsis. */
	.blk .label {
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: var(--lines, 1);
		line-clamp: var(--lines, 1);
		white-space: normal;
		overflow-wrap: break-word;
		hyphens: auto;
	}
	.time {
		white-space: nowrap;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}
	.now {
		position: absolute;
		left: -1px;
		right: 0;
		height: 2px;
		background: var(--color-primary);
		pointer-events: none;
	}
	.now-dot {
		position: absolute;
		left: -5px;
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--color-primary);
		pointer-events: none;
	}

	/* Chips: the all-day strip and the month. */
	.chip {
		display: flex;
		align-items: center;
		gap: 4px;
		width: 100%;
		min-width: 0;
		height: 20px;
		box-sizing: border-box;
		margin: 0;
		padding: 0 6px;
		border: 1px solid transparent;
		border-radius: var(--radius-sm);
		font: inherit;
		font-size: var(--text-caption);
		text-align: left;
		color: var(--color-foreground);
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium);
	}
	.more {
		padding: 0 4px;
		font-size: var(--text-caption);
	}

	/* The month. */
	.month {
		flex: 1 1 auto;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.week {
		flex: 1 1 0;
		min-height: 0;
		display: flex;
		border-bottom: 1px solid var(--color-border-subtle);
	}
	.cell {
		flex: 1 1 0;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 6px 4px 4px;
		box-sizing: border-box;
		overflow: hidden;
		border-left: 1px solid var(--color-border-subtle);
	}
	.cnum {
		padding: 0 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground);
		font-variant-numeric: tabular-nums;
	}
	.cnum.other {
		color: var(--color-foreground-subtle);
	}
	.cnum.today {
		color: var(--color-primary);
	}

	/* A range with nothing in it. */
	.empty {
		position: absolute;
		inset: 0 0 0 52px;
		display: grid;
		place-items: center;
		pointer-events: none;
	}
	.empty.full {
		inset: 0;
	}
	.card {
		width: min(420px, 100%);
		box-sizing: border-box;
		padding: 28px 32px;
		margin-top: -40px;
		background: var(--color-page);
		pointer-events: auto;
	}
	.headline {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 1.15;
		color: var(--color-foreground);
	}
	.say {
		margin: 12px 0 0;
		font-size: var(--text-label);
		line-height: 1.55;
		color: var(--color-foreground-muted);
	}
	.actions {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 24px;
	}

	.legend {
		display: flex;
		align-items: center;
		gap: 16px;
		height: 32px;
		flex-shrink: 0;
		padding-left: 52px;
		border-top: 1px solid var(--color-border-subtle);
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.lg {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.sw {
		width: 16px;
		height: 10px;
		box-sizing: border-box;
		border-radius: var(--radius-xs);
		border: 1px solid transparent;
	}

	@media (prefers-reduced-motion: reduce) {
		.settled .dhead,
		.settled .acell,
		.settled .col,
		.blk,
		.chip {
			transition: none;
		}
	}
</style>
