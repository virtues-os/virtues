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
	 * end. A task of yours starts with a dot in its thread's color, and the
	 * dot becomes its check when you point at the row, so it can be finished
	 * from the list. A task in no thread has a gray dot. Anything
	 * else wears its mark, and a result that waits for you says so where the
 * time goes.
	 *
	 * The host hands it `sections`, which `listSections` builds. A heading
	 * folds its section. A thread's heading wears the thread's icon and opens
	 * the thread, a person's or a place's heading opens that page, and the
	 * arrow beside either folds the section. A section shows
	 * its first few rows, and "Show all" opens the rest. A question is
	 * answered beside the list, or under its row in a narrow pane, where the
	 * place is on a map to answer from.
	 *
	 * Where the host takes an order (`onMoveThread`, `onMoveTask`), a thread's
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
	import { backLabel, remindLabel, sameDay } from '$lib/tasks/reminders';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { toggleTaskDone } from '$lib/tasks/actions';
	import { durationLabel } from '$lib/tasks/duration';
	import { subjectIcon } from '$lib/tasks/homes';
	import { isoDay, taskDay } from '$lib/tasks/due';
	import { motionMs } from '$lib/utils/motion';
	import { setAside, slide, type TransitionConfig } from '$lib/utils/transitions';
	import InboxMark from './InboxMark.svelte';

	let {
		sections,
		onShowAll,
		folded,
		onFold,
		picked = null,
		pickedThread = null,
		threadOf,
		threadById,
		onPick,
		onThread,
		onSubject,
		onMoveThread,
		onMoveTask,
		onLater,
		later = $bindable(null),
		sweeping = null,
		moving = null,
		onDone,
		onMenu,
		under,
		lit = null,
		onLink,
		minutes,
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
		/** The thread whose page is open beside the list, if one is. */
		pickedThread?: string | null;
		/** The thread a thing sits in, when it sits in one. */
		threadOf: (it: InboxItem) => ProjectSummary | null;
		/** The thread a section is for, by id. */
		threadById: (id: string) => ProjectSummary | null;
		/** Choose a thing. `el` is its row, for a popover to open beside. */
		onPick: (key: string, el?: HTMLElement) => void;
		/** Open a thread from its heading. `el` is the heading. */
		onThread: (id: string, el?: HTMLElement) => void;
		/** Open a person's or a place's page from its heading. */
		onSubject?: (link: TaskLink) => void;
		/** The threads that have a section, in their new order. Given, a thread's heading can be dragged. */
		onMoveThread?: (ids: string[]) => void;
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
		/** A right-click on a row, for the host's menu. */
		onMenu?: (e: MouseEvent, it: InboxItem) => void;
		/** Drawn under a chosen question or suggestion, where the page has no room beside the list. */
		under?: Snippet<[InboxItem]>;
		/** What the pointer is on, here or on the calendar beside: `k:` and a task's key, or `t:` and a thread's id. */
		lit?: string | null;
		/** Given, a row or a thread's heading says when the pointer is on it (null when it leaves), so the calendar can light its time. */
		onLink?: (id: string | null) => void;
		/** A thread's time on the calendar beside, in minutes, shown at the end of its heading. */
		minutes?: ReadonlyMap<string, number>;
	} = $props();


	// ── putting threads and tasks in order ─────────────────────────────────
	type Moving = { kind: 'thread'; id: string } | { kind: 'task'; key: string; section: string };
	/** What is being dragged, and the order it has reached so far: thread ids, or the keys of the task's section. */
	let drag = $state<Moving | null>(null);
	let live = $state<string[] | null>(null);
	/** A drag ends with a click on whatever is under the pointer. This keeps that click from opening it. */
	let justDragged = false;

	const threadIds = (list: ListSection[]) => list.flatMap((s) => (s.thread ? [s.thread] : []));
	const rowKeys = (section: string) => sections.find((s) => s.key === section)?.rows.map((r) => r.key) ?? [];
	const orderOf = (what: Moving) => (what.kind === 'thread' ? threadIds(sections) : rowKeys(what.section));
	const idOf = (what: Moving) => (what.kind === 'thread' ? what.id : what.key);
	const same = (a: string[], b: string[]) => a.length === b.length && a.every((v, i) => v === b[i]);

	/** The sections as drawn: while a drag is under way, in the order it has reached. */
	const shown = $derived.by<ListSection[]>(() => {
		const d = drag;
		const order = live;
		if (!d || !order) return sections;
		if (d.kind === 'task') {
			return sections.map((s) => (s.key !== d.section ? s : { ...s, rows: order.flatMap((k) => s.rows.find((r) => r.key === k) ?? []) }));
		}
		// Thread sections trade places among themselves; the others stay where they are.
		const slots = sections.flatMap((s, i) => (s.thread ? [i] : []));
		const out = [...sections];
		order.forEach((id, k) => {
			const s = sections.find((x) => x.thread === id);
			if (s && slots[k] !== undefined) out[slots[k]] = s;
		});
		return out;
	});

	/** Hand the host the new order, if it changed. */
	function commit(what: Moving, order: string[]) {
		if (same(order, orderOf(what))) return;
		if (what.kind === 'thread') onMoveThread?.(order);
		else onMoveTask?.(what.key, order);
	}

	/**
	 * A press on a heading or a task. Moving the mouse a little starts the
	 * drag. From then on each move finds the thread or task under the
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
		const reorders = movable && (what.kind === 'thread' ? !!onMoveThread : !!onMoveTask);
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
		const hit = under?.closest<HTMLElement>(d.kind === 'thread' ? '[data-thread-section]' : 'li[data-inbox-key]');
		const target = d.kind === 'thread' ? hit?.dataset.threadSection : hit?.dataset.inboxKey;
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
		if (what.kind === 'thread' ? !onMoveThread : !onMoveTask) return;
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
		const again = what.kind === 'thread' ? `[data-thread-section="${CSS.escape(what.id)}"] .open` : `li[data-inbox-key="${CSS.escape(what.key)}"] .title`;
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
		if (it.reminded) return it.reminded.label;
		const now = new Date();
		if (it.cameBackAt && it.cameBackFrom && sameDay(it.cameBackAt, now)) return backLabel(it.cameBackFrom, now);
		// What your server needs sits under its own heading, which says where it is from.
		if (it.attention) return '';
		if (it.task && it.kind === 'needs') return it.meta;
		const day = it.task ? taskDay(it.task) : null;
		if (it.task && !day) return '';
		if (section === 'Today' && day && day < isoDay(new Date())) return '';
		if (it.meta === section) return '';
		return it.meta.startsWith(`${section} `) ? it.meta.slice(section.length + 1) : it.meta;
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

<div class="list" class:dragging={!!drag} bind:this={listEl}>
{#each shown as s (s.key)}
	{@const open = !folded.has(s.key)}
	{@const head = s.thread ? threadById(s.thread) : null}
	{@const total = head ? minutes?.get(head.id) : undefined}
	<section aria-label={s.name} data-thread-section={s.thread} class:lifted={drag?.kind === 'thread' && drag.id === s.thread}>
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
					aria-pressed={pickedThread === head.id}
					onpointerdown={(e) => press(e, { kind: 'thread', id: head.id })}
					onkeydown={(e) => nudge(e, { kind: 'thread', id: head.id })}
					onclick={(e) => !justDragged && onThread(head.id, e.currentTarget)}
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
		{#if open}
			<div class="rows" transition:slide>
				<ul>
					{#each s.rows as it (it.key)}
						{@const thread = threadOf(it)}
						{@const mine = it.kind === 'task' && it.task}
						{@const when = whenOf(it, s.name)}
						{@const openUnder = !!under && !!(it.question || it.suggestion) && it.key === picked}
						{@const canLater = !!onLater && !!it.task && !it.reminded}
						{@const ghost = preview?.key === it.key && laterOpen(it.key) ? remindLabel(preview.when, new Date()) : null}
						<!-- Only a task under a thread's heading, or No thread, keeps an order you give it. -->
						{@const movable = it.kind === 'task' && !!it.task && (!!s.thread || s.key === 'thread:')}
						<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
						<li
							class="row"
							class:on={it.key === picked}
							class:lifted={drag?.kind === 'task' && drag.key === it.key}
							class:reminded={!!it.reminded}
							class:offers={canLater}
							class:later-open={laterOpen(it.key)}
							class:sweeping={sweeping === it.key}
							class:lit={lit === `k:${it.key}`}
							data-inbox-key={it.key}
							onmouseenter={() => onLink?.(`k:${it.key}`)}
							onmouseleave={() => onLink?.(null)}
							oncontextmenu={(e) => onMenu?.(e, it)}
							onpointerdown={(e) => press(e, { kind: 'task', key: it.key, section: s.key }, movable)}
							onclick={(e) => !justDragged && onPick(it.key, e.currentTarget)}
							transition:rowEase={{ triage: s.name === TRIAGE_SECTION, later: it.key === moving }}
							use:cameBack={it}
						>
							<!-- svelte-ignore a11y_no_static_element_interactions -->
							<span class="mk" class:swap={mine} onclick={(e) => mine && e.stopPropagation()}>
								{#if mine}
									<span class="dot" style:background={thread ? projectColor(thread) : 'var(--color-foreground-subtle)'}></span>
									<span class="check">
										<TaskCheck done={false} label={`Complete ${it.title}`} glyph onclick={() => (onDone ? onDone(it) : void toggleTaskDone(mine))} />
									</span>
								{:else if it.task}
									<span class="dot" style:background={thread ? projectColor(thread) : 'var(--color-foreground-subtle)'}></span>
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
								{it.title}
							</button>
							{#if ghost}
								<span class="when ghost">{ghost}</span>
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
					<p class="more"><TextAction quiet onclick={() => onShowAll?.(s.key, !all)}>{all ? 'Show less' : 'Show all'}</TextAction></p>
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
	/* A thread's heading is the thread: its icon and its name, which open it. */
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
	/* A thread's time on the calendar beside, at the far end of its heading. */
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
	/* A thread's color, as the dot its tasks and results start with. */
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
	}
	.check {
		display: grid;
		place-items: center;
	}
	/* A task shows its dot, in its thread's color or gray with no thread,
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
	.when {
		flex: none;
		margin-left: auto;
		font-size: var(--text-caption);
		line-height: 20px;
		white-space: nowrap;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}

	@media (prefers-reduced-motion: reduce) {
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
