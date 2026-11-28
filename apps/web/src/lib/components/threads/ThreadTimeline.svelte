<script lang="ts">
	/**
	 * A thread's Timeline: the thread over time, built only from what is in
	 * it. This week's bars first, then Coming up (items dated after today),
	 * then one heading per month, newest first. Each month lists its moments:
	 * a chat on the day it began, an item on the day it was added (a record on
	 * the day it happened), a task on the day it was finished, and the day the
	 * thread was started.
	 *
	 * A closed month carries the paragraph your server wrote for it, from
	 * `months`, with its citations. The current month has none: the status
	 * covers it.
	 */
	import type { ProjectDetail, Task, ThreadWeekDay } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import ThreadWeekBars from '$lib/components/threads/ThreadWeekBars.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { memberIcon, memberName } from '$lib/utils/projectActions';

	let {
		thread,
		weekDays = null,
		today = null,
		color,
		doneTasks = [],
		onOpen,
		onOpenTask,
	}: {
		thread: ProjectDetail;
		weekDays?: ThreadWeekDay[] | null;
		today?: string | null;
		color: string;
		/** Finished tasks in this thread, homed here or linked. */
		doneTasks?: Task[];
		onOpen: (url: string) => void;
		onOpenTask: (task: Task) => void;
	} = $props();

	interface Moment {
		key: string;
		at: string;
		label: string;
		kind: string;
		icon: string;
		open?: () => void;
	}

	function localDay(d: Date): string {
		return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
	}
	const nowIso = new Date().toISOString();
	const thisMonth = localDay(new Date()).slice(0, 7);

	const chatTitles = $derived(new Map((thread.chats ?? []).map((c) => [`/chat/${c.id}`, c.title || 'Untitled chat'])));

	const moments = $derived.by<Moment[]>(() => {
		const list: Moment[] = [
			{ key: 'start', at: thread.created_at, label: 'You started this thread', kind: 'Started', icon: 'mynaui:flag' },
		];
		for (const i of thread.items) {
			if (i.url.startsWith('/chat/')) continue;
			const at = i.occurred_at ?? i.added_at;
			list.push({
				key: i.url,
				at,
				label: memberName(i),
				kind: i.occurred_at ? 'Event' : 'Added',
				icon: memberIcon(i.url),
				open: () => onOpen(i.url),
			});
		}
		for (const c of thread.chats ?? []) {
			list.push({
				key: `/chat/${c.id}`,
				at: c.created_at ?? c.last_message_at,
				label: chatTitles.get(`/chat/${c.id}`) ?? 'Untitled chat',
				kind: 'Chat',
				icon: 'atlas:chats',
				open: () => onOpen(`/chat/${c.id}`),
			});
		}
		for (const t of doneTasks) {
			if (!t.closed_at) continue;
			list.push({ key: t.id, at: t.closed_at, label: t.title, kind: 'Done', icon: 'mynaui:check-circle', open: () => onOpenTask(t) });
		}
		return list.sort((a, b) => b.at.localeCompare(a.at));
	});

	const comingUp = $derived(moments.filter((m) => m.at > nowIso));

	interface Month {
		key: string;
		title: string;
		paragraph: { text: string; refs: string[] } | null;
		moments: Moment[];
	}
	const months = $derived.by<Month[]>(() => {
		const by = new Map<string, Moment[]>();
		for (const m of moments) {
			if (m.at > nowIso) continue;
			const key = localDay(new Date(m.at)).slice(0, 7);
			if (!by.has(key)) by.set(key, []);
			by.get(key)!.push(m);
		}
		const written = thread.months ?? {};
		return [...by.keys()]
			.sort((a, b) => b.localeCompare(a))
			.map((key) => {
				const d = new Date(`${key}-15T12:00:00`);
				const sameYear = d.getFullYear() === new Date().getFullYear();
				const w = key !== thisMonth ? written[key] : undefined;
				return {
					key,
					title: d.toLocaleDateString('en-US', { month: 'long', year: sameYear ? undefined : 'numeric' }),
					paragraph: w?.text ? { text: w.text, refs: w.refs ?? [] } : null,
					moments: by.get(key)!,
				};
			});
	});

	function day(iso: string): string {
		return new Date(iso).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
	}
</script>

{#if weekDays && !thread.archived_at}
	<div class="week">
		<ThreadWeekBars days={weekDays} {today} {color} />
	</div>
{/if}

{#if comingUp.length > 0}
	<h2 class="month">Coming up</h2>
	<ul class="moments">
		{#each [...comingUp].reverse() as m (m.key)}
			{@render moment(m)}
		{/each}
	</ul>
{/if}

{#each months as month (month.key)}
	<h2 class="month">{month.title}</h2>
	{#if month.paragraph}
		<p class="para">
			{month.paragraph.text}{#each month.paragraph.refs as ref, i (ref)}<button
					type="button"
					class="cite"
					aria-label={`Source ${i + 1}`}
					onclick={() => windowShellStore.openRouteBeside(ref)}>{i + 1}</button
				>{/each}
		</p>
	{/if}
	<ul class="moments">
		{#each month.moments as m (m.key)}
			{@render moment(m)}
		{/each}
	</ul>
{/each}

{#snippet moment(m: Moment)}
	<li>
		<button type="button" class="moment" onclick={m.open} disabled={!m.open}>
			<span class="when">{day(m.at)}</span>
			<Icon icon={m.icon} width="14" />
			<span class="what">{m.label}</span>
			<span class="kind">{m.kind}</span>
		</button>
	</li>
{/snippet}

<style>
	.week {
		margin-top: 20px;
		padding: 16px 20px;
		border-radius: var(--radius-xl);
		background: var(--fill-bg);
	}
	.month {
		margin: 28px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-heading);
		line-height: 32px;
		color: var(--color-foreground);
	}
	.para {
		margin: 8px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 28px;
		color: var(--color-foreground);
	}
	.cite {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-width: 18px;
		height: 18px;
		margin-left: 4px;
		padding: 0 4px;
		border: 0;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--color-primary) 10%, transparent);
		font-family: var(--font-sans);
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-primary);
		vertical-align: 3px;
		cursor: pointer;
	}
	.moments {
		list-style: none;
		margin: 8px 0 0;
		padding: 0;
	}
	.moment {
		display: flex;
		align-items: center;
		gap: 12px;
		width: calc(100% + 20px);
		min-height: 36px;
		margin: 0 -10px;
		padding: 0 10px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		text-align: left;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.moment:disabled {
		cursor: default;
	}
	.moment:not(:disabled):hover,
	.moment:not(:disabled):focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.when {
		flex: none;
		width: 52px;
		font-size: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.moment :global(svg) {
		flex: none;
	}
	.what {
		flex: 1 1 auto;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.kind {
		flex: none;
		font-size: var(--text-caption);
	}
	@media (prefers-reduced-motion: reduce) {
		.moment {
			transition: none;
		}
	}
</style>
