<script lang="ts" module>
	/**
	 * The returns you have seen, so a task that came back gets its wash once.
	 * Kept in this browser only; with storage blocked, once per page load.
	 */
	const SEEN_KEY = 'inbox.cameBackSeen';
	const seen: Set<string> = (() => {
		try {
			return new Set<string>(JSON.parse(localStorage.getItem(SEEN_KEY) ?? '[]'));
		} catch {
			return new Set<string>();
		}
	})();
	function firstSight(id: string): boolean {
		if (seen.has(id)) return false;
		seen.add(id);
		try {
			localStorage.setItem(SEEN_KEY, JSON.stringify([...seen].slice(-200)));
		} catch {
			// Storage is blocked: the set above still holds it for this page load.
		}
		return true;
	}
</script>

<script lang="ts">
	/**
	 * The Inbox's list, the same in every view that shows one. A row is two
	 * lines: its title, and under it why it is here (`reasonOf`) and the
	 * project it sits in, with how it repeats between them when it does. A
	 * task of yours starts with its check, so it can be
	 * finished from the list. Anything else wears its mark.
	 *
	 * The host hands it `sections`, which `listSections` builds. A heading
	 * folds its section. A project's heading wears the project's icon and opens
	 * the project, a person's or a place's heading opens that page, and the
	 * arrow beside either folds the section. A section shows
	 * its first few rows, and "Show all" opens the rest. A question is
	 * answered beside the list, or under its row in a narrow pane, where the
	 * place is on a map to answer from.
	 *
	 * Where the host takes an order (`onMoveProject`, `onMoveTask`), a project's
	 * heading and a task under it can be dragged to a new place with the
	 * mouse, or moved a step with Alt and an arrow key. A press that does not
	 * move is a click.
	 *
	 * Pointing at a row shows what it offers as pills at its end: what the
	 * host gives (`actsOf`), then Done, then Later where the host takes Later
	 * (`onLater`). Later opens the times the row can come back at, just under
	 * it, and the row's reason shows the time you point at before you pick. A
	 * task set for later is drawn faint outside Later, with the time it
	 * returns. On the day a task comes back, its row says when you put it
	 * off, and the first time you see it, it carries a wash that fades.
	 *
	 * A phone has no pointer to hover with, so there a row has no pills: a
	 * task's check is a ring in its project's color. Pulling a
	 * task's row to the right finishes it (a message's, an email's or an
	 * invite's is Done), and pulling it to the left opens
	 * its Later times; what letting go will do shows in the space the row
	 * leaves.
	 */
	import { tick, type Snippet } from 'svelte';
	import { canDrop, dropAt, type CalendarDrop } from '$lib/inbox/calendar-drop';
	import { SECTION_SHOWN, TRIAGE_SECTION, type InboxItem, type ListSection, type RowAct } from '$lib/inbox/items';
	import { reasonOf } from '$lib/inbox/reason';
	import type { ProjectSummary, TaskLink } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import Chip from '$lib/components/Chip.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import { SNAPPY_STYLE } from '$lib/utils/springEasing';
	import TaskCheck from '$lib/components/tasks/TaskCheck.svelte';
	import LaterClock from '$lib/components/tasks/LaterClock.svelte';
	import RemindChoices from '$lib/components/tasks/RemindChoices.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import { remindPhrase, sameDay } from '$lib/tasks/reminders';
	import { recurLabel, recurrenceOf } from '$lib/tasks/recur';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { toggleTaskDone } from '$lib/tasks/actions';
	import { durationLabel } from '$lib/tasks/duration';
	import { subjectIcon } from '$lib/tasks/homes';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { motionMs } from '$lib/utils/motion';
	import { closeUp, setAside, slide, type TransitionConfig } from '$lib/utils/transitions';
	import InboxMark from './InboxMark.svelte';
	import VirtuesMark from '$lib/components/projects/VirtuesMark.svelte';

	let {
		sections,
		onShowAll,
		folded,
		onFold,
		picked = null,
		pickedProject = null,
		projectOf,
		projectById,
		onPick,
		onProject,
		onSubject,
		onMoveProject,
		onMoveTask,
		onLater,
		later = $bindable(null),
		sweeping = null,
		finishing = null,
		moving = null,
		onDone,
		actsOf,
		onMenu,
		under,
		minutes,
		fadeReminded = true,
	}: {
		/** The sections to draw, already capped. */
		sections: ListSection[];
		/** Show all of a section, or only its first rows again. The host keeps which are open. Unset while every row shows anyway (a search). */
		onShowAll?: (key: string, all: boolean) => void;
		/** The sections you folded, by key. The host keeps them, so a folded section stays folded. */
		folded: ReadonlySet<string>;
		/** Unset while folding would do nothing (a search shows every section open). */
		onFold?: (key: string, folded: boolean) => void;
		picked?: string | null;
		/** The project whose page is open beside the list, if one is. */
		pickedProject?: string | null;
		/** The project a thing sits in, when it sits in one. */
		projectOf: (it: InboxItem) => ProjectSummary | null;
		/** The project a section is for, by id. */
		projectById: (id: string) => ProjectSummary | null;
		/** Choose a thing. `el` is its row, for a popover to open beside. */
		onPick: (key: string, el?: HTMLElement) => void;
		/** Open a project from its heading. `el` is the heading. */
		onProject: (id: string, el?: HTMLElement) => void;
		/** Open a person's or a place's page from its heading. */
		onSubject?: (link: TaskLink) => void;
		/** The projects that have a section, in their new order. Given, a project's heading can be dragged. */
		onMoveProject?: (ids: string[]) => void;
		/** A task and the keys of its section's rows in their new order. Given, a task can be dragged within its section. */
		onMoveTask?: (key: string, keys: string[]) => void;
		/** Set a task for later, at `when`. Given, a task's row offers Later. */
		onLater?: (key: string, when: Date) => void;
		/** The row whose Later times are open, and whether the keyboard opened them (then 1 to 4 pick). */
		later?: { key: string; keys: boolean } | null;
		/** The row whose clock hand is turning, as it is set for later. */
		sweeping?: string | null;
		/** The row leaving for later, or coming back by Undo: it slides as it goes or comes. */
		moving?: { key: string; aside: boolean } | null;
		/** The task whose check is drawn before its row leaves. */
		finishing?: string | null;
		/** Finish a task from its check. The host can then offer the way back. */
		onDone?: (it: InboxItem) => void;
		/**
		 * What a row offers besides Done and Later, the first one first. A
		 * task needs none: it has its check.
		 */
		actsOf?: (it: InboxItem) => RowAct[];
		/** A right-click on a row, for the host's menu. */
		onMenu?: (e: MouseEvent, it: InboxItem) => void;
		/** Drawn under a chosen question or suggestion, where the page has no room beside the list. */
		under?: Snippet<[InboxItem]>;
		/** A project's time on the calendar beside, in minutes, shown at the end of its heading. */
		minutes?: ReadonlyMap<string, number>;
		/** Draw a task set for later faint. Later lists nothing else, so it turns this off. */
		fadeReminded?: boolean;
	} = $props();


	// ── putting projects and tasks in order ─────────────────────────────────
	type Moving = { kind: 'project'; id: string } | { kind: 'task'; key: string; section: string };
	/** What is being dragged, and the order it has reached so far: project ids, or the keys of the task's section. */
	let drag = $state<Moving | null>(null);
	let live = $state<string[] | null>(null);
	/** A drag ends with a click on whatever is under the pointer. This keeps that click from opening it. */
	let justDragged = false;

	const projectIds = (list: ListSection[]) => list.flatMap((s) => (s.project ? [s.project] : []));
	const rowKeys = (section: string) => sections.find((s) => s.key === section)?.rows.map((r) => r.key) ?? [];
	const orderOf = (what: Moving) => (what.kind === 'project' ? projectIds(sections) : rowKeys(what.section));
	const idOf = (what: Moving) => (what.kind === 'project' ? what.id : what.key);
	const same = (a: string[], b: string[]) => a.length === b.length && a.every((v, i) => v === b[i]);

	/** The sections as drawn: while a drag is under way, in the order it has reached. */
	const shown = $derived.by<ListSection[]>(() => {
		const d = drag;
		const order = live;
		if (!d || !order) return sections;
		if (d.kind === 'task') {
			return sections.map((s) => (s.key !== d.section ? s : { ...s, rows: order.flatMap((k) => s.rows.find((r) => r.key === k) ?? []) }));
		}
		// Project sections trade places among themselves; the others stay where they are.
		const slots = sections.flatMap((s, i) => (s.project ? [i] : []));
		const out = [...sections];
		order.forEach((id, k) => {
			const s = sections.find((x) => x.project === id);
			if (s && slots[k] !== undefined) out[slots[k]] = s;
		});
		return out;
	});

	/** Hand the host the new order, if it changed. */
	function commit(what: Moving, order: string[]) {
		if (same(order, orderOf(what))) return;
		if (what.kind === 'project') onMoveProject?.(order);
		else onMoveTask?.(what.key, order);
	}

	/**
	 * A press on a heading or a task. Moving the mouse a little starts the
	 * drag. From then on each move finds the project or task under the
	 * pointer, and the dragged one takes its place once the pointer passes
	 * its middle. The middle rule keeps a short section from trading places
	 * back and forth with a tall one under a still pointer.
	 */
	/**
	 * A press that moves 5px is a drag. A task can be dragged onto a calendar
	 * beside the List (`calendar-drop`) from any heading; it keeps an order in
	 * the List only where it is `movable`.
	 */
	function press(e: PointerEvent, what: Moving, movable = true) {
		if (e.button !== 0 || e.pointerType !== 'mouse') return;
		const reorders = movable && (what.kind === 'project' ? !!onMoveProject : !!onMoveTask);
		if (!reorders && !(what.kind === 'task' && canDrop())) return;
		if (e.target instanceof Element && e.target.closest('.mk, .remind, .hv')) return;
		const x0 = e.clientX;
		const y0 = e.clientY;
		let moved = false;
		let target: CalendarDrop | null = null;
		const move = (ev: PointerEvent) => {
			if (!moved) {
				if (Math.abs(ev.clientX - x0) + Math.abs(ev.clientY - y0) < 5) return;
				moved = true;
				window.getSelection()?.removeAllRanges();
				drag = what;
				if (reorders) live = orderOf(what);
			}
			const at = what.kind === 'task' ? dropAt(ev.clientX, ev.clientY) : null;
			if (at !== target) target?.leave();
			target = at;
			if (what.kind === 'task' && target?.over(ev.clientX, ev.clientY, what.key)) return;
			if (reorders) over(ev.clientX, ev.clientY);
		};
		const up = (ev: PointerEvent) => {
			window.removeEventListener('pointermove', move);
			window.removeEventListener('pointerup', up);
			window.removeEventListener('pointercancel', up);
			if (!moved) return;
			const order = live;
			drag = null;
			live = null;
			justDragged = true;
			setTimeout(() => (justDragged = false), 0);
			const took = what.kind === 'task' && ev.type === 'pointerup' && !!target?.drop(ev.clientX, ev.clientY, what.key);
			if (!took) target?.leave();
			if (!took && order) commit(what, order);
		};
		window.addEventListener('pointermove', move);
		window.addEventListener('pointerup', up);
		window.addEventListener('pointercancel', up);
	}

	function over(x: number, y: number) {
		const d = drag;
		const order = live;
		if (!d || !order) return;
		const under = document.elementFromPoint(x, y);
		const hit = under?.closest<HTMLElement>(d.kind === 'project' ? '[data-project-section]' : 'li[data-inbox-key]');
		const target = d.kind === 'project' ? hit?.dataset.projectSection : hit?.dataset.inboxKey;
		const mine = idOf(d);
		if (!hit || !target || target === mine) return;
		const i = order.indexOf(mine);
		const j = order.indexOf(target);
		if (i < 0 || j < 0) return;
		const box = hit.getBoundingClientRect();
		const middle = box.top + box.height / 2;
		if ((i < j && y > middle) || (i > j && y < middle)) {
			const next = [...order];
			next.splice(i, 1);
			next.splice(j, 0, mine);
			live = next;
		}
	}

	/** Alt and an arrow key move the focused heading or task one place, and focus stays on it. */
	async function nudge(e: KeyboardEvent, what: Moving) {
		if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
		if (what.kind === 'project' ? !onMoveProject : !onMoveTask) return;
		e.preventDefault();
		e.stopPropagation();
		const order = orderOf(what);
		const i = order.indexOf(idOf(what));
		const j = i + (e.key === 'ArrowUp' ? -1 : 1);
		if (i < 0 || j < 0 || j >= order.length) return;
		const next = [...order];
		next.splice(i, 1);
		next.splice(j, 0, idOf(what));
		commit(what, next);
		await tick();
		const again = what.kind === 'project' ? `[data-project-section="${CSS.escape(what.id)}"] .open` : `li[data-inbox-key="${CSS.escape(what.key)}"] .title`;
		listEl?.querySelector<HTMLElement>(again)?.focus();
	}

	let listEl = $state<HTMLElement | null>(null);

	/**
	 * The chosen row's highlight is one fill under the rows. It glides to
	 * the next row you choose, so a change of row reads as one thing moving.
	 * It is measured from the chosen row, and it follows that row with no
	 * glide when the list around it changes (a fold opens, a row leaves).
	 */
	let sel = $state<{ x: number; y: number; w: number; h: number } | null>(null);
	let gliding = $state(false);
	let selKey: string | null = null;
	function placeSel() {
		const row = picked && listEl ? listEl.querySelector<HTMLElement>(`.row[data-inbox-key="${CSS.escape(picked)}"]`) : null;
		if (!row || !listEl) {
			sel = null;
			selKey = null;
			return;
		}
		const box = listEl.getBoundingClientRect();
		const r = row.getBoundingClientRect();
		// The first placement, and a row that only moved, land without gliding.
		gliding = selKey !== null && selKey !== picked;
		selKey = picked;
		sel = { x: r.left - box.left, y: r.top - box.top, w: r.width, h: r.height };
	}
	$effect(() => {
		void picked;
		void shown;
		void tick().then(placeSel);
	});
	$effect(() => {
		if (!listEl) return;
		const seen = new ResizeObserver(placeSel);
		seen.observe(listEl);
		return () => seen.disconnect();
	});

	/** The phone layout: a ring to tap in the project's color, and swipes. */
	const phone = $derived(mobileLayout.isMobile);

	/** Finish a task from its row. The host can then offer the way back. */
	function finish(it: InboxItem) {
		if (onDone) onDone(it);
		else if (it.task) void toggleTaskDone(it.task);
	}

	// ── swipes on a phone ──────────────────────────────────────────────────
	/** A touch that starts this close to the left edge opens the phone's menu (MobileShell), so a row leaves it alone. */
	const EDGE_PX = 28;
	/** How far a touch moves before it is read as sideways, which the row follows, or as up or down. */
	const INTENT_PX = 8;
	/** How far a row is pulled before letting go does what the swipe says. */
	const ACT_PX = 96;
	/**
	 * A flick acts short of `ACT_PX`: released this fast toward a side, past
	 * `FLICK_MIN_PX`, the swipe still acts. The same speed as the phone's
	 * sheet (BottomSheet). The floor keeps a quick twitch from finishing a task.
	 */
	const FLICK_PX_PER_MS = 0.5;
	const FLICK_MIN_PX = 32;
	/** A finger that stopped this long before lifting is not flicking. */
	const FLICK_STALE_MS = 80;
	/**
	 * The row under the finger and how far it has been pulled: to the right
	 * to finish the task (`done`), to the left for its Later times (`later`).
	 * `settling` is the moment after the finger lifts, while the row slides
	 * back.
	 */
	let swipe = $state<{ key: string; dx: number; side: 'done' | 'later'; settling: boolean } | null>(null);
	/** When the last swipe ended. A tap that the same touch makes on the row is ignored. */
	let swipedAt = 0;
	const justSwiped = () => performance.now() - swipedAt < 400;

	/**
	 * A touch on a task's row. A move that is more sideways than up or down
	 * makes the row follow the finger; a move up or down first leaves the
	 * touch to the list, which scrolls. Letting go past `ACT_PX`, or flicking
	 * toward a side, finishes the task or opens its Later times.
	 */
	function swipeStart(e: PointerEvent, it: InboxItem, canLater: boolean) {
		if (!phone || e.pointerType !== 'touch' || !e.isPrimary || e.clientX <= EDGE_PX) return;
		// A task, or a message, an email or an invite: pulled right it is Done,
		// pulled left its Later times open.
		const swipes = (it.kind === 'task' && !!it.task) || !!it.waiting;
		if (!swipes || (swipe && !swipe.settling)) return;
		// Open Later times are placed against the window; a row that moves would carry them along.
		if (later?.key === it.key || (e.target instanceof Element && e.target.closest('.later-at'))) return;
		const id = e.pointerId;
		const x0 = e.clientX;
		const y0 = e.clientY;
		let following = false;
		let dx = 0;
		let lastX = x0;
		let lastT = e.timeStamp;
		let velocity = 0;
		const stop = () => {
			window.removeEventListener('pointermove', move);
			window.removeEventListener('pointerup', end);
			window.removeEventListener('pointercancel', end);
		};
		const move = (ev: PointerEvent) => {
			if (ev.pointerId !== id) return;
			const mx = ev.clientX - x0;
			const my = ev.clientY - y0;
			if (!following) {
				if (Math.max(Math.abs(mx), Math.abs(my)) < INTENT_PX) return;
				if (Math.abs(my) > Math.abs(mx)) return stop();
				following = true;
			}
			const dt = ev.timeStamp - lastT;
			if (dt > 0) velocity = (ev.clientX - lastX) / dt;
			lastX = ev.clientX;
			lastT = ev.timeStamp;
			// A task already set for later has no Later times to open.
			dx = canLater ? mx : Math.max(0, mx);
			swipe = { key: it.key, dx, side: dx < 0 ? 'later' : 'done', settling: false };
		};
		const end = (ev: PointerEvent) => {
			if (ev.pointerId !== id) return;
			stop();
			if (!following) return;
			swipedAt = performance.now();
			const flung =
				ev.timeStamp - lastT < FLICK_STALE_MS &&
				Math.abs(dx) >= FLICK_MIN_PX &&
				Math.abs(velocity) >= FLICK_PX_PER_MS &&
				Math.sign(velocity) === Math.sign(dx);
			const act = ev.type === 'pointerup' && (Math.abs(dx) >= ACT_PX || flung) ? (dx > 0 ? 'done' : 'later') : null;
			if (act === 'done') finish(it);
			void settle(it.key).then((still) => {
				if (still && act === 'later') later = { key: it.key, keys: false };
			});
		};
		window.addEventListener('pointermove', move);
		window.addEventListener('pointerup', end);
		window.addEventListener('pointercancel', end);
	}

	/**
	 * Slide a pulled row back to its place. It answers true once the row is
	 * still, and false when another pull began first. The Later times open
	 * only on a still row, for the reason `swipeStart` gives.
	 */
	async function settle(key: string): Promise<boolean> {
		if (!reducedMotion()) {
			const side = swipe?.key === key ? swipe.side : 'done';
			swipe = { key, dx: 0, side, settling: true };
			await new Promise((r) => setTimeout(r, motionMs('--motion-state', 150) + 50));
			if (swipe?.key !== key || !swipe.settling) return false;
		}
		swipe = null;
		await tick();
		return true;
	}

	/**
	 * A row easing in or out. Only a row you just acted on does it (`moving`):
	 * one set for later slides aside, and any other answer fades it while the
	 * rows below close up. Rows that change for another reason, such as a
	 * search or a reload, change by the dozen and stay instant.
	 */
	const rowEase = (node: Element, how: { triage: boolean; moving: boolean; aside: boolean }): TransitionConfig =>
		how.moving ? (how.aside ? setAside(node) : closeUp(node)) : how.triage ? slide(node) : { duration: 0 };

	/** The time the pointer or the typing is on in a row's Later times, shown in the row before you pick. */
	let preview = $state<{ key: string; when: Date } | null>(null);
	const laterOpen = (key: string) => later?.key === key;
	function setLaterOpen(key: string, open: boolean) {
		if (open) later = { key, keys: false };
		else if (later?.key === key) later = null;
	}

	/** On the day a task comes back, the first time its row is drawn, a wash fades from it. */
	/**
	 * The pills' width on their row (`--hv-w`), so the row's words fade out
	 * under them and nothing moves. They measure 0 while they are hidden.
	 */
	function hvWidth(node: HTMLElement) {
		const row = node.parentElement;
		const observer = new ResizeObserver(() => row?.style.setProperty('--hv-w', `${node.offsetWidth}px`));
		observer.observe(node);
		return { destroy: () => observer.disconnect() };
	}
	function cameBack(node: HTMLElement, it: InboxItem) {
		if (!it.cameBackAt || !sameDay(it.cameBackAt, new Date())) return;
		if (!firstSight(`${it.key}@${it.cameBackAt.getTime()}`)) return;
		node.classList.add('back');
		node.addEventListener('animationend', () => node.classList.remove('back'), { once: true });
	}
	/** A question's panel is tall, so it opens at the pace of a pane. */
	const panelEase = (node: Element): TransitionConfig => slide(node, { duration: motionMs('--motion-layout', 300) });
</script>

<!-- A row's title, which is also what the keyboard reaches. -->
{#snippet title(it: InboxItem, section: string, movable: boolean)}
	<!-- A title cut off shows whole in its tip. -->
	<button
		type="button"
		class="title"
		data-row-title
		aria-pressed={it.key === picked}
		data-tip={it.waiting ? `${it.waiting.who}: ${it.title}` : it.title}
		data-tip-clipped
		onkeydown={(e) => movable && nudge(e, { kind: 'task', key: it.key, section })}
	>
		{#if it.waiting}<span class="who">{it.waiting.who}</span>{/if}
		<span class="t" data-tip-text>{it.title}</span>
	</button>
	<!-- A task your server suggested keeps saying so after you added it. -->
	{#if it.task?.origin === 'assistant'}<span class="by-virtues"><VirtuesMark label="Suggested by Virtues" /></span>{/if}
{/snippet}

<!-- The times a row can come back at. -->
{#snippet laterTimes(it: InboxItem)}
	<div class="later-menu">
		<RemindChoices
			numbered={later?.keys ?? false}
			onPreview={(w) => (preview = w ? { key: it.key, when: w } : preview?.key === it.key ? null : preview)}
			onPick={(w) => {
				later = null;
				onLater?.(it.key, w);
			}}
		/>
	</div>
{/snippet}

<div class="list" class:dragging={!!drag} class:phone class:glides={!!sel} style={SNAPPY_STYLE} bind:this={listEl}>
{#if sel}
	<span class="sel" class:gliding aria-hidden="true" style:width="{sel.w}px" style:height="{sel.h}px" style:transform="translate({sel.x}px, {sel.y}px)"></span>
{/if}
{#each shown as s (s.key)}
	{@const open = !folded.has(s.key)}
	{@const head = s.project ? projectById(s.project) : null}
	{@const total = head ? minutes?.get(head.id) : undefined}
	<section aria-label={s.name} data-project-section={s.project} class:lifted={drag?.kind === 'project' && drag.id === s.project}>
		<!-- A section with no name is the whole list, as the Inbox's is: it has no heading to fold. -->
		{#if s.name}
		<h3 class="group">
			{#if head}
				<button
					type="button"
					class="open"
					aria-pressed={pickedProject === head.id}
					onpointerdown={(e) => press(e, { kind: 'project', id: head.id })}
					onkeydown={(e) => nudge(e, { kind: 'project', id: head.id })}
					onclick={(e) => !justDragged && onProject(head.id, e.currentTarget)}
				>
					<ProjectGlyph project={head} size={16} tinted />
					<span class="gname">{s.name}</span>
				</button>
				<IconButton
					class="chev"
					icon="mynaui:chevron-down"
					size="nested"
					expanded={open}
					label={`${open ? 'Fold' : 'Unfold'} ${s.name}`}
					disabled={!onFold}
					onclick={() => onFold?.(s.key, open)}
				/>
				{#if total}<span class="total">{durationLabel(total)}</span>{/if}
			{:else if s.subject && onSubject}
				{@const subject = s.subject}
				<button type="button" class="open" onclick={() => onSubject(subject)}>
					<Icon icon={subjectIcon(subject.kind)} width="16" />
					<span class="gname">{s.name}</span>
				</button>
				<IconButton
					class="chev"
					icon="mynaui:chevron-down"
					size="nested"
					expanded={open}
					label={`${open ? 'Fold' : 'Unfold'} ${s.name}`}
					disabled={!onFold}
					onclick={() => onFold?.(s.key, open)}
				/>
			{:else}
				<button type="button" class="fold" aria-expanded={open} disabled={!onFold} onclick={() => onFold?.(s.key, open)}>
					{s.name}
					<Icon icon="mynaui:chevron-down" width="16" />
				</button>
			{/if}
		</h3>
		{/if}
		{#if open}
			<div class="rows" transition:slide>
				<ul>
					{#each s.rows as it (it.key)}
						{@const project = projectOf(it)}
						{@const mine = it.kind === 'task' && it.task}
						{@const recurs = it.task && !it.done && !it.reminded ? recurrenceOf(it.task) : null}
						{@const again = recurs ? recurLabel(recurs.every, recurs.unit) : ''}
						{@const openUnder = !!under && !!(it.question || it.change || it.waiting) && it.key === picked}
						{@const canLater = !!onLater && (!!it.task || !!it.waiting) && !it.reminded && !it.done}
						{@const acts = !phone && actsOf ? actsOf(it) : []}
						<!-- A task has its check for Done, so its pills are what else it offers. -->
						{@const offers = !phone && (acts.length > 0 || !!it.waiting)}
						{@const keys = it.key === picked}
						{@const ghost = preview?.key === it.key && laterOpen(it.key) ? preview.when : null}
						{@const pulled = swipe?.key === it.key ? swipe : null}
						<!-- A project's color, or gray for a task in no project. -->
						{@const color = project ? projectColor(project) : 'var(--color-foreground-subtle)'}
						<!-- Only a task under a project's heading, or No project, keeps an order you give it. -->
						{@const movable = it.kind === 'task' && !!it.task && (!!s.project || s.key === 'project:')}
						{#if s.breaks?.[it.key]}<li class="break">{s.breaks[it.key]}</li>{/if}
						<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
						<li
							class="row"
							class:on={it.key === picked}
							class:lifted={drag?.kind === 'task' && drag.key === it.key}
							class:reminded={!!it.reminded && fadeReminded}
							class:done={!!it.done}
							class:later-open={laterOpen(it.key)}
							class:sweeping={sweeping === it.key}
							class:finishing={finishing === it.key}
							class:pulled={!!pulled}
							class:has-hv={!phone && (offers || canLater)}
							class:settling={pulled?.settling}
							style:--pull={pulled ? `${pulled.dx}px` : undefined}
							data-inbox-key={it.key}
							oncontextmenu={(e) => onMenu?.(e, it)}
							onpointerdown={(e) => {
								press(e, { kind: 'task', key: it.key, section: s.key }, movable);
								swipeStart(e, it, canLater);
							}}
							onclick={(e) => !justDragged && !justSwiped() && onPick(it.key, e.currentTarget)}
							transition:rowEase={{ triage: s.name === TRIAGE_SECTION, moving: it.key === moving?.key, aside: !!moving?.aside }}
							use:cameBack={it}
						>
							{#if pulled}
								<!-- What letting go will do, in the space the row leaves. -->
								<span class="pull-back" class:later={pulled.side === 'later'} class:armed={Math.abs(pulled.dx) >= ACT_PX} aria-hidden="true">
									{#if pulled.side === 'later'}
										<LaterClock />Later
									{:else}
										<Icon icon="mynaui:check" width="16" />Done
									{/if}
								</span>
							{/if}
							<!-- svelte-ignore a11y_no_static_element_interactions -->
							<span class="mk" class:tick={mine && phone} style:--ring={color} onclick={(e) => mine && e.stopPropagation()}>
								{#if mine && it.done}
									<!-- A finished task's check reopens it. -->
									<TaskCheck done label={`Reopen ${it.title}`} glyph onclick={() => finish(it)} />
								{:else if mine}
									<!-- Its check is drawn first, so you see it done before the row goes. -->
									<TaskCheck done={finishing === it.key} label={`Complete ${it.title}`} glyph onclick={() => !justSwiped() && finish(it)} />
								{:else}
									<InboxMark kind={it.kind} glyph={it.glyph} />
								{/if}
							</span>
								<div class="text">
									{@render title(it, s.key, movable)}
									<div class="why">
										<span class="reason" class:ghost={!!ghost}>{ghost ? `Back ${remindPhrase(ghost, new Date())}` : reasonOf(it)}</span>
										<!-- Under a project's own heading the name would only repeat it. -->
										<!-- How it repeats, beside its day. -->
										{#if again}<span class="again"><Icon icon="mynaui:refresh" width="12" />{again}</span>{/if}
										{#if project && project.id !== s.project}
											<span class="home"><span class="dot" style:background={color}></span><span class="name">{project.name || 'Untitled project'}</span></span>
										{/if}
									</div>
								</div>
							{#if phone}
								{#if canLater}
									<!-- No pointer rests on a row here: a pull to the left opens these times. -->
									<div class="later-at">
										<Popover bind:open={() => laterOpen(it.key), (v) => setLaterOpen(it.key, v)} placement="bottom-end" offset={4}>
											{#snippet trigger({ toggle })}
												<button
													type="button"
													class="remind"
													aria-label={`Set ${it.title} for later`}
													onclick={(e) => {
														e.stopPropagation();
														toggle();
													}}
												>
													<LaterClock sweep={sweeping === it.key} />
												</button>
											{/snippet}
											{#snippet children()}{@render laterTimes(it)}{/snippet}
										</Popover>
									</div>
								{/if}
							{:else}
								{#if offers || canLater}
									<!-- svelte-ignore a11y_no_static_element_interactions -->
									<!-- They float over the row's end, so the title under the
									     pointer keeps its width (`hvWidth` fades it there). On the
									     chosen row each says the key that does the same. -->
									<span class="hv" use:hvWidth onclick={(e) => e.stopPropagation()}>
										{#each acts as act, i (act.label)}
											<span class="tipped" data-tip={keys && i === 0 ? act.label : undefined} data-tip-key={keys && i === 0 ? 'e' : undefined}>
												<Chip variant="secondary" onclick={act.run}>{act.label}</Chip>
											</span>
										{/each}
										{#if it.waiting}
											<span class="tipped" data-tip={keys ? 'Done' : undefined} data-tip-key={keys ? 'x' : undefined}>
												<Chip variant="secondary" onclick={() => finish(it)}>Done</Chip>
											</span>
										{/if}
										{#if canLater}
											<Popover bind:open={() => laterOpen(it.key), (v) => setLaterOpen(it.key, v)} placement="bottom-end" offset={4}>
												{#snippet trigger({ toggle })}
													<span class="tipped" data-tip={keys ? 'Later' : undefined} data-tip-key={keys ? 'h' : undefined}>
														<Chip variant="secondary" onclick={() => toggle()}>Later</Chip>
													</span>
												{/snippet}
												{#snippet children()}{@render laterTimes(it)}{/snippet}
											</Popover>
										{/if}
									</span>
								{/if}
							{/if}
						</li>
						{#if openUnder && under}
							<li class="under" transition:panelEase>{@render under(it)}</li>
						{/if}
					{/each}
				</ul>
				{#if onShowAll && s.total > (s.cap ?? SECTION_SHOWN)}
					{@const all = s.rows.length === s.total}
					{@const note = !all && s.fold ? s.fold.note : ''}
					<p class="more">
						{#if note && s.fold?.noteFirst}<span>{note}</span>{/if}
						<TextAction quiet onclick={() => onShowAll?.(s.key, !all)}>{all ? 'Show less' : (s.fold?.more ?? 'Show all')}</TextAction>
						{#if note && !s.fold?.noteFirst}<span>{note}</span>{/if}
					</p>
				{/if}
			</div>
		{/if}
	</section>
{/each}
</div>

<style>
	section {
		margin-bottom: 24px;
	}
	/* While something is dragged the whole list shows the hand that has it,
	   and nothing in it selects as text. */
	.list.dragging,
	.list.dragging :global(*) {
		cursor: grabbing !important;
		user-select: none;
		-webkit-user-select: none;
	}
	section.lifted .open,
	.row.lifted {
		background: var(--active-bg);
	}
	/* A section's heading is the serif the app's other headings use, a step
	   above the rows under it. */
	.group {
		display: flex;
		align-items: center;
		gap: 4px;
		margin: 0 0 4px;
		/* A group's heading is dragged to reorder, and a press that moves
		   before the drag begins would select its name as text instead,
		   which WebKit tries first. */
		user-select: none;
		-webkit-user-select: none;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		font-weight: 400;
		line-height: 24px;
	}
	/* A section's name folds it. The arrow shows only when it is pointed at
	   or folded, and turns to point at the folded rows. */
	.fold,
	.open {
		display: inline-flex;
		align-items: center;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: var(--color-foreground);
		cursor: pointer;
	}
	.fold {
		gap: 4px;
	}
	/* A project's heading is the project: its icon and its name, which open it. */
	.open {
		gap: 8px;
		min-width: 0;
		margin: -4px -6px;
		padding: 4px 6px;
		border-radius: var(--radius-md);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.open:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.open[aria-pressed='true'] {
		background: var(--active-bg);
	}
	.open :global(svg) {
		flex: none;
	}
	.gname {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.group :global(.v-iconbtn.chev) {
		margin-left: 6px;
	}
	.fold :global(svg),
	.group :global(.chev svg) {
		opacity: 0;
		color: var(--color-foreground-muted);
		transition:
			opacity var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-state) var(--ease-premium);
	}
	.fold:hover :global(svg),
	.fold[aria-expanded='false'] :global(svg),
	.group:hover :global(.chev svg),
	.group :global(.chev:focus-visible svg),
	.group :global(.chev[aria-expanded='false'] svg) {
		opacity: 1;
	}
	.fold[aria-expanded='false'] :global(svg),
	.group :global(.chev[aria-expanded='false'] svg) {
		transform: rotate(-90deg);
	}
	/* The fold clips what it closes, so it is as wide as a row's fill. */
	.rows {
		margin: 0 -12px;
		padding: 0 12px;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	/* What it is, then its title over its reason. What it offers is at the far end. */
	.row {
		display: flex;
		align-items: flex-start;
		gap: 12px;
		min-height: 36px;
		margin: 0 -12px;
		padding: 8px 12px;
		box-sizing: border-box;
		border-radius: var(--radius-lg);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.row:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	/* A row takes the press fill and keeps its size. A press on a pill or a
	   check inside it is that control's. */
	.row:active:not(:has(.hv :active, .mk :active, a:active)) {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}
	.row.on {
		background: var(--active-bg);
	}
	/* The chosen row's fill, under the rows. While it is drawn the row has
	   no fill of its own; a drag moves rows, so there the row keeps its own. */
	.list {
		position: relative;
		isolation: isolate;
	}
	.sel {
		position: absolute;
		top: 0;
		left: 0;
		z-index: -1;
		border-radius: var(--radius-lg);
		background: var(--active-bg);
		pointer-events: none;
	}
	.sel.gliding {
		transition:
			transform var(--spring-ms) var(--spring),
			height var(--spring-ms) var(--spring);
	}
	.list.glides:not(.dragging) .row.on {
		background: none;
	}
	.list.dragging .sel {
		display: none;
	}
	/* A project's time on the calendar beside, at the far end of its heading. */
	.total {
		margin-left: auto;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	/* Out of the Inbox until its reminder: listed only when you ask to see these. */
	.row.reminded {
		opacity: 0.55;
	}
	.row {
		position: relative;
	}
	/* The title over the reason. It gives up its end to the pills. */
	.text {
		display: flex;
		flex: 1;
		flex-wrap: wrap;
		align-items: center;
		column-gap: 8px;
		min-width: 0;
	}
	.why {
		display: flex;
		flex: none;
		align-items: center;
		gap: 10px;
		width: 100%;
		min-width: 0;
		margin-top: 2px;
		font-size: var(--text-caption);
		line-height: 18px;
		white-space: nowrap;
		color: var(--color-foreground-muted);
	}
	.reason {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		font-variant-numeric: tabular-nums;
	}
	/* The time you point at in the Later times, before you pick it. */
	.reason.ghost {
		color: var(--color-foreground-subtle);
	}
	/* How a task repeats: the turning arrows, then the words. */
	.again {
		display: inline-flex;
		flex: none;
		align-items: center;
		gap: 4px;
		white-space: nowrap;
	}
	/* The project a row sits in: its color, then its name. It gets only the
	   room the day and the repeat leave, up to its own width, so on a short
	   line the name gives way and the day stays whole. */
	.home {
		display: inline-flex;
		flex: 1 1 0;
		max-width: max-content;
		align-items: center;
		gap: 6px;
		min-width: 0;
		overflow: hidden;
		color: var(--color-foreground-subtle);
	}
	/* Its own box, since a flex box's loose text takes no ellipsis. */
	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.dot {
		flex: none;
		width: 6px;
		height: 6px;
		border-radius: 50%;
	}
	/* What a row offers, as pills at its end. They show while you point at
	   the row, reach into it with the keyboard, or have its Later times open,
	   and float over the row's end, so the title keeps its width and the
	   words under them fade out. */
	.hv {
		position: absolute;
		top: 0;
		right: 12px;
		bottom: 0;
		display: none;
		align-items: center;
		gap: 4px;
	}
	.tipped {
		display: inline-flex;
	}
	.row.has-hv:hover .text,
	.row.has-hv:focus-within .text,
	.row.has-hv.later-open .text,
	.row.has-hv.sweeping .text {
		/* design-ok: a mask reads only alpha; #000 is opaque, not a color shown */
		mask-image: linear-gradient(to left, transparent calc(var(--hv-w, 0px) + 4px), #000 calc(var(--hv-w, 0px) + 28px));
	}
	.row:hover .hv,
	.row:focus-within .hv,
	.row.later-open .hv,
	.row.sweeping .hv {
		display: flex;
	}
	.hv :global(.chip) {
		height: 24px;
		padding: 0 10px;
		font-size: var(--text-caption);
		background: var(--color-surface);
	}
	.hv :global(.chip:hover:not(:disabled)) {
		background: color-mix(in srgb, var(--color-foreground) 5%, var(--color-surface));
	}
	/* The phone's clock: it shows only while its Later times are open. */
	.later-at {
		position: absolute;
		top: 6px;
		right: 8px;
	}
	.remind {
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--color-foreground-muted);
		cursor: pointer;
		opacity: 0;
	}
	.row.later-open .remind,
	.row.sweeping .remind {
		opacity: 1;
		color: var(--color-foreground);
		background: var(--active-bg);
	}
	/* A message's row: who it is from, then what they said. The name gives
	   up to half the line, so a long one leaves room for the words. */
	.who {
		flex: 0 1 auto;
		max-width: 50%;
		margin-right: 8px;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.later-menu {
		padding: 4px;
	}
	/* Back today, seen for the first time. */
	.row:global(.back) {
		animation: came-back 2s var(--ease-premium);
	}
	@keyframes came-back {
		from {
			background: color-mix(in srgb, var(--color-primary) 14%, transparent);
		}
		to {
			background: transparent;
		}
	}
	.mk {
		position: relative;
		display: grid;
		flex: none;
		place-items: center;
		width: 20px;
		height: 20px;
	}
	/* On the phone a row's title is in the reading face at the lead size,
	   so a list read with a thumb reads like the rest of the app's words. */
	.list.phone .title {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.title {
		display: flex;
		flex: 0 1 auto;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		overflow: hidden;
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		text-align: left;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
		cursor: pointer;
	}
	.title .t {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.under {
		padding: 8px 0 16px 32px;
	}
	/* The line under a section that hides rows: what opens them, and what is
	   true of the ones it hides. */
	/* A label between two stretches of one list: "From earlier". */
	/* On the titles' edge, as "Show all" is. */
	.break {
		margin: 12px 0 4px 32px;
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-foreground-subtle);
	}
	.more {
		display: flex;
		align-items: baseline;
		gap: 8px;
		margin: 8px 0 0 32px;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	/* The star on a task your server suggested, after its title. */
	.by-virtues {
		display: inline-flex;
		flex: none;
	}
	.row.done .title,
	.row.finishing .title {
		color: var(--color-foreground-muted);
	}

	/* ── the phone ──────────────────────────────────────────────────────── */
	/* A row is 44px tall and runs from edge to edge of the screen, so a
	   pulled row leaves the screen at its edge. The host says how far the
	   list sits in from that edge (`--list-gutter`). A touch that moves up
	   or down scrolls the list; one that moves sideways is the row's. */
	.list.phone .rows {
		margin: 0 calc(-1 * var(--list-gutter, 12px));
		padding: 0 var(--list-gutter, 12px);
		overflow-x: clip;
	}
	.list.phone .row {
		min-height: 44px;
		margin: 0 calc(-1 * var(--list-gutter, 12px));
		padding: 12px var(--list-gutter, 12px);
		border-radius: 0;
		touch-action: pan-y;
	}
	/* The check is a ring in the project's color, and takes a tap anywhere
	   in the row's height. The class is `tick` because `ring` is a Tailwind
	   utility that would outline the mark's box. */
	.mk.tick :global(.check.glyph) {
		border-width: 1.5px;
		border-color: var(--ring);
	}
	.mk.tick :global(.check.glyph::after) {
		inset: -16px -12px;
	}
	/* No pointer rests on a row here, so the clock shows only while its
	   Later times are open, and takes no tap until then. */
	.list.phone .later-at {
		top: 0;
		bottom: 0;
		right: calc(var(--list-gutter, 12px) - 4px);
		display: flex;
		align-items: center;
	}
	.list.phone .row:not(.later-open, .sweeping) .remind {
		opacity: 0;
		pointer-events: none;
	}
	/* The clock stands at the row's end while it shows, so the words stop short of it. */
	.list.phone .row.later-open .text,
	.list.phone .row.sweeping .text {
		margin-right: 28px;
	}
	/* A pulled row follows the finger. What letting go will do fills the
	   space it leaves, and darkens once the pull is far enough. */
	.list .row.pulled {
		transform: translateX(var(--pull));
	}
	.pull-back {
		position: absolute;
		top: 0;
		right: 100%;
		bottom: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 8px;
		width: var(--pull);
		overflow: hidden;
		background: var(--fill-bg);
		font-size: var(--text-label);
		white-space: nowrap;
		color: var(--color-foreground-muted);
		pointer-events: none;
	}
	.pull-back.later {
		right: auto;
		left: 100%;
		width: calc(-1 * var(--pull));
	}
	.pull-back.armed {
		color: var(--color-foreground);
	}
	.pull-back :global(svg) {
		flex: none;
	}
	.list .row.settling {
		transition: transform var(--motion-state) var(--ease-premium);
	}
	.row.settling .pull-back {
		transition: width var(--motion-state) var(--ease-premium);
	}

	@media (prefers-reduced-motion: reduce) {
		.list .row.settling,
		.row.settling .pull-back {
			transition: none;
		}
		.sel.gliding,
		.row,
		.open,
		.fold :global(svg),
		.group :global(.chev svg) {
			transition: none;
		}
	}
	/* While a search shows every section open, a heading does not fold. */
	.fold:disabled,
	.group :global(.v-iconbtn.chev:disabled) {
		opacity: 1;
		cursor: default;
	}
	.fold:disabled :global(svg),
	.group :global(.chev:disabled svg) {
		display: none;
	}
</style>
