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
	 * The Inbox's list, the same in every view that shows one. A row is one
	 * line: what it is at the start, the title, and when it is for at the
	 * end. A task of yours starts with a dot in its project's color, and the
	 * dot becomes its check when you point at the row, so it can be finished
	 * from the list. A task in no project has a gray dot. Anything
	 * else wears its mark, and a result that waits for you says so where the
 * time goes.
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
	 * Where the host takes Later (`onLater`), pointing at a task shows a clock
	 * at the end of its row. The clock opens the times it can come back at,
	 * just under it, and the row shows the time you point at before you pick.
	 * A task set for later is drawn faint, with the time it returns. On the
	 * day a task comes back, its row says when you put it off, and the first
	 * time you see it, it carries a wash that fades.
	 *
	 * A phone has no pointer to hover with, so there a task starts with its
	 * check, drawn as a ring in its project's color, and ends with the
	 * project's icon and its day in a word or two (`shortWhen`). Pulling a
	 * task's row to the right finishes it (a message's, an email's or an
	 * invite's is Done), and pulling it to the left opens
	 * its Later times; what letting go will do shows in the space the row
	 * leaves.
	 */
	import { tick, type Snippet } from 'svelte';
	import { canDrop, dropAt, type CalendarDrop } from '$lib/inbox/calendar-drop';
	import { SECTION_SHOWN, TRIAGE_SECTION, type InboxItem, type ListSection } from '$lib/inbox/items';
	import type { ProjectSummary, TaskLink } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import TaskCheck from '$lib/components/tasks/TaskCheck.svelte';
	import LaterClock from '$lib/components/tasks/LaterClock.svelte';
	import RemindChoices from '$lib/components/tasks/RemindChoices.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import { backLabel, remindClock, remindLabel, sameDay } from '$lib/tasks/reminders';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { toggleTaskDone } from '$lib/tasks/actions';
	import { durationLabel } from '$lib/tasks/duration';
	import { subjectIcon } from '$lib/tasks/homes';
	import { fromIsoDay, isoDay, taskDay } from '$lib/tasks/due';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { motionMs } from '$lib/utils/motion';
	import { setAside, slide, type TransitionConfig } from '$lib/utils/transitions';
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
		moving = null,
		onDone,
		answerOf,
		onAnswer,
		onMenu,
		under,
		lit = null,
		onLink,
		minutes,
		projectNames = false,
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
		/** Set a task for later, at `when`. Given, a task's row offers its clock. */
		onLater?: (key: string, when: Date) => void;
		/** The row whose Later times are open, and whether the keyboard opened them (then 1 to 4 pick). */
		later?: { key: string; keys: boolean } | null;
		/** The row whose clock hand is turning, as it is set for later. */
		sweeping?: string | null;
		/** The row leaving for later, or coming back by Undo: it slides as it goes or comes. */
		moving?: string | null;
		/** Finish a task from its check. The host can then offer the way back. */
		onDone?: (it: InboxItem) => void;
		/**
		 * The one answer a row offers beside Later, in a word or two ("Open",
		 * "Answer"), or null for none. It shows on the row you point at and on
		 * the chosen row, in place of its last word. A task needs none: its
		 * dot is its check.
		 */
		answerOf?: (it: InboxItem) => string | null;
		/** Give a row its answer. */
		onAnswer?: (it: InboxItem) => void;
		/** A right-click on a row, for the host's menu. */
		onMenu?: (e: MouseEvent, it: InboxItem) => void;
		/** Drawn under a chosen question or suggestion, where the page has no room beside the list. */
		under?: Snippet<[InboxItem]>;
		/** What the pointer is on, here or on the calendar beside: `k:` and a task's key, or `t:` and a project's id. */
		lit?: string | null;
		/** Given, a row or a project's heading says when the pointer is on it (null when it leaves), so the calendar can light its time. */
		onLink?: (id: string | null) => void;
		/** A project's time on the calendar beside, in minutes, shown at the end of its heading. */
		minutes?: ReadonlyMap<string, number>;
		/** Name each task's project at the end of its row, before its day: All tasks and Done, where every task is listed. */
		projectNames?: boolean;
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
		if (e.target instanceof Element && e.target.closest('.mk, .remind')) return;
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
	 * When a row is for, as its last word. A heading that already says it
	 * ("Today") is left off, and a task with no date says nothing. Under
	 * Today a day gone by says nothing either: the row is there because it
	 * is for now, and its page has the date. A result that waits for you
	 * says "Result ready".
	 */
	function whenOf(it: InboxItem, section: string): string {
		// A finished task says the day it was finished.
		if (it.done) return it.meta;
		if (it.reminded) return it.reminded.label;
		const now = new Date();
		if (it.cameBackAt && it.cameBackFrom && sameDay(it.cameBackAt, now)) return backLabel(it.cameBackFrom, now);
		// What your server needs sits under its own heading, which says where it is from.
		if (it.attention) return '';
		// Who a message or an email is from leads its title, and someone
		// waiting on you is never shown with an age. An invite says its day.
		if (it.waiting) {
			return it.waiting.kind === 'invite' ? new Date(it.waiting.occurred_at).toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' }) : '';
		}
		if (it.task && it.kind === 'needs') return it.meta;
		const day = it.task ? taskDay(it.task) : null;
		if (it.task && !day) return '';
		if (section === 'Today' && day && day < isoDay(new Date())) return '';
		if (it.meta === section) return '';
		return it.meta.startsWith(`${section} `) ? it.meta.slice(section.length + 1) : it.meta;
	}

	/** The phone layout: a ring to tap, the project and the day at the end of a row, and swipes. */
	const phone = $derived(mobileLayout.isMobile);

	/**
	 * When a task is for, in the fewest words, for a phone's row: the time
	 * for one planned today, the short weekday inside the coming week, and a
	 * short date past that. A task for today with no time says nothing, and
	 * neither does a day gone by under Today. A task set for later, or back
	 * today, says what `whenOf` says.
	 */
	function shortWhen(it: InboxItem, section: string): string {
		const task = it.task;
		const now = new Date();
		const back = !!it.cameBackAt && !!it.cameBackFrom && sameDay(it.cameBackAt, now);
		if (!task || it.kind !== 'task' || it.reminded || back) return whenOf(it, section);
		const day = taskDay(task);
		if (!day) return '';
		const today = isoDay(now);
		if (day === today) return task.planned_at ? remindClock(new Date(task.planned_at)) : '';
		const date = fromIsoDay(day);
		const ahead = Math.round((date.getTime() - fromIsoDay(today).getTime()) / 86_400_000);
		if (ahead > 0 && ahead < 7) return date.toLocaleDateString('en-US', { weekday: 'short' });
		if (ahead < 0 && section === 'Today') return '';
		return date.toLocaleDateString('en-US', {
			month: 'short',
			day: 'numeric',
			year: date.getFullYear() !== now.getFullYear() ? 'numeric' : undefined,
		});
	}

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
	 * touch to the list, which scrolls. Letting go past `ACT_PX` finishes
	 * the task or opens its Later times.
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
			// A task already set for later has no Later times to open.
			dx = canLater ? mx : Math.max(0, mx);
			swipe = { key: it.key, dx, side: dx < 0 ? 'later' : 'done', settling: false };
		};
		const end = (ev: PointerEvent) => {
			if (ev.pointerId !== id) return;
			stop();
			if (!following) return;
			swipedAt = performance.now();
			const act = ev.type === 'pointerup' && Math.abs(dx) >= ACT_PX ? (dx > 0 ? 'done' : 'later') : null;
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
	 * A row easing in or out. Only the first section does it: an answered
	 * question leaves one row at a time. The other sections change by the
	 * dozen when the arrangement does, and stay instant.
	 */
	const rowEase = (node: Element, how: { triage: boolean; later: boolean }): TransitionConfig =>
		how.later ? setAside(node) : how.triage ? slide(node) : { duration: 0 };

	/** The time the pointer or the typing is on in a row's Later times, shown in the row before you pick. */
	let preview = $state<{ key: string; when: Date } | null>(null);
	const laterOpen = (key: string) => later?.key === key;
	function setLaterOpen(key: string, open: boolean) {
		if (open) later = { key, keys: false };
		else if (later?.key === key) later = null;
	}

	/** On the day a task comes back, the first time its row is drawn, a wash fades from it. */
	function cameBack(node: HTMLElement, it: InboxItem) {
		if (!it.cameBackAt || !sameDay(it.cameBackAt, new Date())) return;
		if (!firstSight(`${it.key}@${it.cameBackAt.getTime()}`)) return;
		node.classList.add('back');
		node.addEventListener('animationend', () => node.classList.remove('back'), { once: true });
	}
	/** A question's panel is tall, so it opens at the pace of a pane. */
	const panelEase = (node: Element): TransitionConfig => slide(node, { duration: motionMs('--motion-layout', 300) });
</script>

<div class="list" class:dragging={!!drag} class:phone bind:this={listEl}>
{#each shown as s (s.key)}
	{@const open = !folded.has(s.key)}
	{@const head = s.project ? projectById(s.project) : null}
	{@const total = head ? minutes?.get(head.id) : undefined}
	<section aria-label={s.name} data-project-section={s.project} class:lifted={drag?.kind === 'project' && drag.id === s.project}>
		<!-- A section with no name is the whole list, as the Inbox's is: it has no heading to fold. -->
		{#if s.name}
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<h3
			class="group"
			class:lit={!!head && lit === `t:${head.id}`}
			onmouseenter={() => head && onLink?.(`t:${head.id}`)}
			onmouseleave={() => head && onLink?.(null)}
		>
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
				<button
					type="button"
					class="chev"
					aria-expanded={open}
					aria-label={`${open ? 'Fold' : 'Unfold'} ${s.name}`}
					disabled={!onFold} onclick={() => onFold?.(s.key, open)}
				>
					<Icon icon="mynaui:chevron-down" width="16" />
				</button>
				{#if total}<span class="total">{durationLabel(total)}</span>{/if}
			{:else if s.subject && onSubject}
				{@const subject = s.subject}
				<button type="button" class="open" onclick={() => onSubject(subject)}>
					<Icon icon={subjectIcon(subject.kind)} width="16" />
					<span class="gname">{s.name}</span>
				</button>
				<button
					type="button"
					class="chev"
					aria-expanded={open}
					aria-label={`${open ? 'Fold' : 'Unfold'} ${s.name}`}
					disabled={!onFold} onclick={() => onFold?.(s.key, open)}
				>
					<Icon icon="mynaui:chevron-down" width="16" />
				</button>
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
						{@const when = whenOf(it, s.name)}
						{@const openUnder = !!under && !!(it.question || it.suggestion || it.change || it.waiting) && it.key === picked}
						{@const canLater = !!onLater && (!!it.task || !!it.waiting) && !it.reminded && !it.done}
						{@const answer = !phone && answerOf ? answerOf(it) : null}
						{@const ghost = preview?.key === it.key && laterOpen(it.key) ? remindLabel(preview.when, new Date()) : null}
						{@const pulled = swipe?.key === it.key ? swipe : null}
						<!-- A project's color, or gray for a task in no project. -->
						{@const color = project ? projectColor(project) : 'var(--color-foreground-subtle)'}
						<!-- Only a task under a project's heading, or No project, keeps an order you give it. -->
						{@const movable = it.kind === 'task' && !!it.task && (!!s.project || s.key === 'project:')}
						<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
						<li
							class="row"
							class:on={it.key === picked}
							class:lifted={drag?.kind === 'task' && drag.key === it.key}
							class:reminded={!!it.reminded}
							class:done={!!it.done}
							class:offers={canLater}
							class:answers={!!answer}
							class:later-open={laterOpen(it.key)}
							class:sweeping={sweeping === it.key}
							class:lit={lit === `k:${it.key}`}
							class:pulled={!!pulled}
							class:settling={pulled?.settling}
							style:--pull={pulled ? `${pulled.dx}px` : undefined}
							data-inbox-key={it.key}
							onmouseenter={() => onLink?.(`k:${it.key}`)}
							onmouseleave={() => onLink?.(null)}
							oncontextmenu={(e) => onMenu?.(e, it)}
							onpointerdown={(e) => {
								press(e, { kind: 'task', key: it.key, section: s.key }, movable);
								swipeStart(e, it, canLater);
							}}
							onclick={(e) => !justDragged && !justSwiped() && onPick(it.key, e.currentTarget)}
							transition:rowEase={{ triage: s.name === TRIAGE_SECTION, later: it.key === moving }}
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
							<span class="mk" class:swap={mine && !phone} class:tick={mine && phone} style:--ring={color} onclick={(e) => mine && e.stopPropagation()}>
								{#if mine && it.done}
									<!-- A finished task's check reopens it. -->
									<TaskCheck done label={`Reopen ${it.title}`} glyph onclick={() => finish(it)} />
								{:else if mine && phone}
									<TaskCheck done={false} label={`Complete ${it.title}`} glyph onclick={() => !justSwiped() && finish(it)} />
								{:else if mine}
									<span class="dot" style:background={color}></span>
									<span class="check">
										<TaskCheck done={false} label={`Complete ${it.title}`} glyph onclick={() => finish(it)} />
									</span>
								{:else if it.task}
									<span class="dot" style:background={color}></span>
								{:else}
									<InboxMark kind={it.kind} glyph={it.glyph} />
								{/if}
							</span>
							<button
								type="button"
								class="title"
								aria-pressed={it.key === picked}
								onkeydown={(e) => movable && nudge(e, { kind: 'task', key: it.key, section: s.key })}
							>
								{#if it.waiting}<span class="who">{it.waiting.who}</span>{/if}
								{it.title}
							</button>
							<!-- A task your server suggested keeps saying so after you added it. -->
							{#if it.task?.origin === 'assistant'}<span class="by-virtues"><VirtuesMark label="Suggested by Virtues" /></span>{/if}
							{#if projectNames && project && !phone}<span class="proj">{project.name || 'Untitled project'}</span>{/if}
							{#if answer}
								<button
									type="button"
									class="answer"
									onclick={(e) => {
										e.stopPropagation();
										onAnswer?.(it);
									}}
								>
									{answer}
								</button>
							{/if}
							{#if ghost}
								<span class="when ghost">{ghost}</span>
							{:else if phone && it.task}
								{@const short = shortWhen(it, s.name)}
								<!-- Under a project's own heading the icon would only repeat it. -->
								{@const glyph = project && project.id !== s.project ? project : null}
								{#if glyph || short}
									<span class="end">
										{#if glyph}<ProjectGlyph project={glyph} size={12} tinted />{/if}
										{#if short}<span>{short}</span>{/if}
									</span>
								{/if}
							{:else if when}
								<span class="when">{when}</span>
							{/if}
							{#if canLater}
								<div class="later-at">
									<Popover
										bind:open={() => laterOpen(it.key), (v) => setLaterOpen(it.key, v)}
										placement="bottom-end"
										offset={4}
									>
										{#snippet trigger({ toggle })}
											<button
												type="button"
												class="remind"
												aria-label={`Set ${it.title} for later`}
												title="Later (H)"
												onclick={(e) => {
													e.stopPropagation();
													toggle();
												}}
											>
												<LaterClock sweep={sweeping === it.key} />
											</button>
										{/snippet}
										{#snippet children()}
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
									</Popover>
								</div>
							{/if}
						</li>
						{#if openUnder && under}
							<li class="under" transition:panelEase>{@render under(it)}</li>
						{/if}
					{/each}
				</ul>
				{#if onShowAll && s.total > (s.cap ?? SECTION_SHOWN)}
					{@const all = s.rows.length === s.total}
					<p class="more"><TextAction quiet onclick={() => onShowAll?.(s.key, !all)}>{all ? 'Show less' : s.name ? 'Show all' : 'Show the rest'}</TextAction></p>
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
	.open,
	.chev {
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
	.chev {
		margin-left: 6px;
	}
	.fold :global(svg),
	.chev :global(svg) {
		opacity: 0;
		color: var(--color-foreground-muted);
		transition:
			opacity var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-state) var(--ease-premium);
	}
	.fold:hover :global(svg),
	.fold[aria-expanded='false'] :global(svg),
	.group:hover .chev :global(svg),
	.chev:focus-visible :global(svg),
	.chev[aria-expanded='false'] :global(svg) {
		opacity: 1;
	}
	.fold[aria-expanded='false'] :global(svg),
	.chev[aria-expanded='false'] :global(svg) {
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
	/* One line: what it is, the title, and when it is for at the far end. */
	.row {
		display: flex;
		align-items: flex-start;
		gap: 12px;
		min-height: 36px;
		margin: 0 -12px;
		padding: 8px 12px;
		box-sizing: border-box;
		border-radius: var(--radius-md);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.row:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.row.on {
		background: var(--active-bg);
	}
	/* Its block on the calendar beside is under the pointer. */
	.row.lit {
		background: var(--hover-bg);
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
	/* The reminder button takes the place of the row's last word while you
	   point at the row or reach the button with the keyboard. */
	.row {
		position: relative;
	}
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
	.remind:hover {
		color: var(--color-foreground);
	}
	.row.offers:hover .remind,
	.remind:focus-visible {
		opacity: 1;
	}
	.row.offers:hover .when,
	.row.offers:focus-within .when {
		visibility: hidden;
	}
	.row.offers:focus-within .remind {
		opacity: 1;
	}
	/* While its Later times are open, the row keeps its clock and shows the
	   time beside it: the one it has, or the one you point at. */
	.row.later-open .remind,
	.row.sweeping .remind {
		opacity: 1;
		color: var(--color-foreground);
		background: var(--active-bg);
	}
	.row.offers.later-open .when,
	.row.offers.sweeping .when {
		visibility: visible;
		margin-right: 28px;
	}
	.when.ghost {
		color: var(--color-foreground-subtle);
	}
	/* Who a message or an email is from, before what they asked. */
	.who {
		margin-right: 8px;
		color: var(--color-foreground-muted);
	}
	/* A row's answer sits left of its clock, on the row you point at and the
	   chosen row, where the row's last word was. */
	.answer {
		position: absolute;
		top: 6px;
		right: 36px;
		height: 24px;
		padding: 0 12px;
		border: 1px solid var(--color-border-strong);
		border-radius: var(--radius-sm);
		background: var(--color-surface);
		font: inherit;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground);
		cursor: pointer;
		opacity: 0;
	}
	.answer:hover {
		background: var(--hover-bg);
	}
	.row.answers:hover .answer,
	.row.answers.on .answer,
	.answer:focus-visible {
		opacity: 1;
	}
	.row.answers:hover .when,
	.row.answers.on .when {
		visibility: hidden;
	}
	/* The title gives up its end to the answer and the clock, so neither
	   sits on its words. */
	.row.answers:hover .title,
	.row.answers.on .title {
		margin-right: 88px;
	}
	.row.answers.on .remind {
		opacity: 1;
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
	/* A project's color, as the dot its tasks and results start with. */
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
	}
	.check {
		display: grid;
		place-items: center;
	}
	/* A task shows its dot, in its project's color or gray with no project,
	   until you point at its row or reach its check with the keyboard, and
	   then the check takes the dot's place. */
	.mk.swap .check {
		position: absolute;
		inset: 0;
		opacity: 0;
	}
	.mk.swap .dot,
	.mk.swap .check {
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.row:hover .mk.swap .check,
	.mk.swap:focus-within .check {
		opacity: 1;
	}
	.row:hover .mk.swap .dot,
	.mk.swap:focus-within .dot {
		opacity: 0;
	}
	/* On the phone a row's title is in the reading face at the lead size,
	   so a list read with a thumb reads like the rest of the app's words. */
	.list.phone .title {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.title {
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
	.under {
		padding: 8px 0 16px 32px;
	}
	.more {
		margin: 4px 0 0 32px;
	}
	/* The star on a task your server suggested, after its title. */
	.by-virtues {
		display: inline-flex;
		flex: none;
	}
	/* Under All tasks and Done, each task names its project before its day. */
	.proj {
		flex: 0 1 auto;
		min-width: 0;
		max-width: 40%;
		margin-left: auto;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-caption);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.proj ~ .when {
		margin-left: 12px;
	}
	.row.done .title {
		color: var(--color-foreground-muted);
	}
	.when {
		flex: none;
		margin-left: auto;
		font-size: var(--text-caption);
		line-height: 20px;
		white-space: nowrap;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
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
	/* The end of a task's row: its project's icon, then its day. */
	.end {
		display: inline-flex;
		flex: none;
		align-items: center;
		gap: 6px;
		margin-left: auto;
		font-size: var(--text-small);
		line-height: 20px;
		white-space: nowrap;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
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
	.list.phone .row.offers .when {
		visibility: visible;
	}
	.row.later-open .end,
	.row.sweeping .end {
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
		.row,
		.open,
		.fold :global(svg),
		.chev :global(svg),
		.mk.swap .dot,
		.mk.swap .check {
			transition: none;
		}
	}
	/* While a search shows every section open, a heading does not fold. */
	.fold:disabled,
	.chev:disabled {
		cursor: default;
	}
	.fold:disabled :global(svg),
	.chev:disabled :global(svg) {
		display: none;
	}
</style>
