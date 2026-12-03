<script lang="ts">
	/**
	 * The Projects page: every project you have, under two tabs.
	 *
	 *   Active    open projects
	 *   Archived  projects you archived, and ones an older app marked finished
	 *
	 * Graph, beside the tabs, shows the same projects as a field of points.
	 * Tasks live in Tasks. The sidebar's Projects heading opens this page. A click opens a project, J and K
	 * walk the list, Enter opens the chosen one, F2 renames it, C makes a new
	 * project. A row takes a dropped chat, page or pin.
	 */
	import type { Tab } from '$lib/tabs/types';
	import type { ProjectSummary } from '$lib/api/client';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import PageHeading from '$lib/components/PageHeading.svelte';
	import { Button, Page } from '$lib';
	import { projectStore } from '$lib/stores/project.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import { dialogStore } from '$lib/stores/dialog.svelte';
	import { newProjectDialog } from '$lib/stores/newProject.svelte';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { dropZone } from '$lib/actions/dropZone';
	import { formatRelativeTimestamp } from '$lib/utils/dateUtils';
	import {
		droppedRefUrl,
		fileIntoProject,
		newProject,
		openProject,
		outcomeLabel,
		projectRowMenuItems,
		REF_DRAG_TYPE,
	} from '$lib/utils/projectActions';
	import { renameRef } from '$lib/refs/identity.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { notesStore } from '$lib/stores/notes.svelte';
	import { taskDay, taskWhen } from '$lib/tasks/due';
	import Icon from '$lib/components/Icon.svelte';
	import InboxView from './InboxView.svelte';
	import { onMount } from 'svelte';

	let { tab, active = false }: { tab: Tab; active?: boolean } = $props();

	/**
	 * The page's two views: this List, and the Graph (`?view=graph`), which
	 * is the split page the Inbox and Tasks draw, with the Graph alone.
	 */
	const graph = $derived(new URLSearchParams(tab.route.split('?')[1] ?? '').get('view') === 'graph');
	function showGraph() {
		windowShellStore.updateTab(tab.id, { route: '/projects?view=graph' });
	}

	type Filter = 'active' | 'archived';
	const FILTERS: { id: Filter; label: string }[] = [
		{ id: 'active', label: 'Active' },
		{ id: 'archived', label: 'Archived' },
	];
	let filter = $state<Filter>('active');

	onMount(() => {
		projectStore.load();
		void tasksStore.load();
		notesStore.start();
		return () => notesStore.stop();
	});

	/**
	 * What a project's row says under its name: the newest thing your server
	 * noticed about it, else its next task and that task's day. A project with
	 * neither says where it stands, if you wrote that.
	 */
	function rowLine(p: ProjectSummary): { insight: boolean; text: string } | null {
		const note = notesStore.about(`/project/${p.id}`)[0];
		if (note) return { insight: true, text: note.title || note.text };
		const next = tasksStore.open
			.filter((t) => t.project_id === p.id)
			.sort((a, b) => (taskDay(a) ?? '9').localeCompare(taskDay(b) ?? '9'))[0];
		if (next) {
			const when = taskWhen(next);
			return { insight: false, text: when ? `${next.title}, ${when}` : next.title };
		}
		const said = p.current_status || p.instructions;
		return said ? { insight: false, text: said } : null;
	}

	const firstLoad = $derived(!projectStore.loaded && projectStore.loading);
	const rows = $derived<ProjectSummary[]>(filter === 'archived' ? projectStore.archived : projectStore.projects);

	// ── choosing with the keys ─────────────────────────────────────────────
	let chosenId = $state<string | null>(null);
	$effect(() => {
		void filter;
		chosenId = null;
	});

	function step(by: number) {
		if (rows.length === 0) return;
		const from = Math.max(
			0,
			rows.findIndex((r) => r.id === chosenId),
		);
		const next = chosenId ? rows[(from + by + rows.length) % rows.length] : rows[0];
		chosenId = next.id;
		const el = document.getElementById(`project-row-${next.id}`);
		el?.scrollIntoView({ block: 'nearest' });
		if (document.activeElement?.closest('[role="listbox"]')) el?.focus();
	}

	function onKey(e: KeyboardEvent) {
		if (!active || graph || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || e.repeat) return;
		if (e.key === 'Enter' && e.target instanceof Element && e.target.closest('button, a, [role="dialog"]')) return;
		if (newTaskDialog.isOpen || newProjectDialog.isOpen || dialogStore.pending) return;
		const target = e.target;
		if (target instanceof Element && target.closest('input, textarea, [contenteditable="true"], [role="menu"]')) return;
		if (e.key === 'c' || e.key === 'C') {
			e.preventDefault();
			void newProject();
		} else if (e.key === 'j' || e.key === 'ArrowDown') {
			e.preventDefault();
			step(1);
		} else if (e.key === 'k' || e.key === 'ArrowUp') {
			e.preventDefault();
			step(-1);
		} else if (e.key === 'Escape' && chosenId) {
			chosenId = null;
		} else if (e.key === 'Enter' && chosenId) {
			const p = rows.find((r) => r.id === chosenId);
			if (p) {
				e.preventDefault();
				openProject(p);
			}
		}
	}

	function rowMenu(p: ProjectSummary, e: MouseEvent) {
		e.preventDefault();
		contextMenu.show({ x: e.clientX, y: e.clientY }, projectRowMenuItems(p, { rename: () => startRename(p) }));
	}

	// ── renaming a row in place ───────────────────────────────────────────
	// Rename (the row's menu) or F2 makes the name a field. A click opens the
	// project, so it does not rename.
	let renaming = $state<{ id: string; draft: string; original: string } | null>(null);

	function startRename(p: ProjectSummary) {
		renaming = { id: p.id, draft: p.name, original: p.name };
	}

	async function commitRename() {
		const r = renaming;
		renaming = null;
		const name = r?.draft.trim();
		if (!r || !name || name === r.original) return;
		await renameRef(`/project/${r.id}`, name);
	}

	function focusAndSelect(node: HTMLInputElement) {
		node.focus();
		node.select();
	}

	let dropTarget = $state<string | null>(null);

	function dayOf(iso: string): string {
		const d = new Date(iso);
		const sameYear = d.getFullYear() === new Date().getFullYear();
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: sameYear ? undefined : 'numeric' });
	}
</script>

<svelte:window onkeydown={onKey} />

{#snippet newProjectButton()}
	<Button variant="secondary" icon="mynaui:plus" onclick={() => newProject()} tip="New project" tipKey="c">New project</Button>
{/snippet}
{#snippet heading()}
	<!-- The page keeps its own title on the desktop too: the list reads as a
	     page of its own, not a toolbar view. -->
	<PageHeading
		title="Projects"
		description="Each project gathers the chats, pages, events and emails about one part of your life."
		actions={newProjectButton}
	/>
{/snippet}

{#if graph}
<InboxView {tab} {active} home="threads" />
{:else}
<Page title="Projects" maxWidth="medium" {heading}>

	<div class="tools">
		<div class="filters" role="tablist" aria-label="Show">
			{#each FILTERS as f (f.id)}
				<button class="vt" role="tab" aria-selected={filter === f.id} onclick={() => (filter = f.id)}>{f.label}</button>
			{/each}
		</div>
		<button type="button" class="vt" onclick={showGraph}>Graph</button>
	</div>

	{#if firstLoad}
		<div class="rows" aria-hidden="true">
			{#each [0, 1, 2] as i (i)}<div class="row placeholder"></div>{/each}
		</div>
	{:else if projectStore.error}
		<p class="empty">Your server couldn't load your projects. Check that it's running, then try again.</p>
	{:else if rows.length === 0}
		<p class="empty">
			{#if filter === 'active'}
				A project is something happening in your life that you follow. It keeps its tasks, chats, pages and files together.
			{:else}
				Projects you finish or drop wait here.
			{/if}
		</p>
	{:else}
		<div class="rows" role="listbox" tabindex="-1" aria-label="Projects">
			{#each rows as p (p.id)}
				{@const line = rowLine(p)}
				<div
					id={`project-row-${p.id}`}
					class="row"
					class:drop-on={dropTarget === p.id}
					class:renaming={renaming?.id === p.id}
					role="option"
					tabindex={p.id === chosenId ? 0 : -1}
					aria-selected={p.id === chosenId}
					onfocus={() => (chosenId = p.id)}
					onclick={() => openProject(p)}
					onkeydown={(e) => {
						if (e.key === 'Enter') {
							e.preventDefault();
							openProject(p);
						} else if (e.key === 'F2') {
							e.preventDefault();
							startRename(p);
						}
					}}
					oncontextmenu={(e) => rowMenu(p, e)}
					use:dropZone={{
						accepts: (data) => !p.archived_at && data.types.includes(REF_DRAG_TYPE),
						onActive: (on) => (dropTarget = on ? p.id : dropTarget === p.id ? null : dropTarget),
						onDrop: async (e) => {
							const url = droppedRefUrl(e);
							if (url) await fileIntoProject(p, url);
						},
						effect: () => 'link',
					}}
				>
					<span class="glyph"><ProjectGlyph project={p} size={16} tinted /></span>
					<span class="text">
						{#if renaming?.id === p.id}
							<!-- The field keeps its keys and clicks: the row's own Enter
							     and click would open the project. -->
							<input
								class="rename-input name name-field"
								aria-label="Name"
								placeholder="Untitled project"
								bind:value={renaming.draft}
								use:focusAndSelect
								onclick={(e) => e.stopPropagation()}
								ondblclick={(e) => e.stopPropagation()}
								onkeydown={(e) => {
									e.stopPropagation();
									if (e.key === 'Enter') {
										e.preventDefault();
										void commitRename();
									} else if (e.key === 'Escape') {
										e.preventDefault();
										renaming = null;
									}
								}}
								onblur={() => void commitRename()}
							/>
						{:else}
							<span class="name">{p.name || 'Untitled project'}</span>
						{/if}
						{#if line}
							<span class="line" class:insight={line.insight}>
								{#if line.insight}<Icon icon="mynaui:sparkles" width="14" />{/if}
								{line.text}
							</span>
						{/if}
					</span>
					<span class="when">
						{p.archived_at ? `${outcomeLabel(p)} ${dayOf(p.archived_at)}` : formatRelativeTimestamp(p.updated_at)}
					</span>
				</div>
			{/each}
		</div>
	{/if}
</Page>
{/if}

<style>
	.tools {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 4px;
		margin: 24px 0 8px;
	}
	.filters {
		display: flex;
		gap: 4px;
	}
	.vt {
		height: 28px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.vt:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.vt[aria-selected='true'] {
		background: var(--active-bg);
		color: var(--color-foreground);
	}

	.rows {
		display: flex;
		flex-direction: column;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 52px;
		padding: 8px 12px;
		margin: 0 -12px;
		border-radius: var(--radius-md);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.row:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.row[aria-selected='true'] {
		background: var(--active-bg);
	}
	.row.drop-on {
		background: var(--drop-tint);
	}
	.row.renaming {
		cursor: default;
	}
	/* Where rows will be while they load. */
	.row.placeholder {
		height: 40px;
		margin: 4px 0;
		background: var(--fill-bg);
		cursor: default;
	}
	.glyph {
		display: inline-flex;
		flex: none;
	}
	.text {
		display: flex;
		flex-direction: column;
		min-width: 0;
		flex: 1 1 auto;
	}
	.name {
		font-family: var(--font-serif-ui);
		font-size: var(--text-body);
		line-height: 20px;
		color: var(--color-foreground);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* Renaming: the name alone becomes the field (app.css). Its padding and
	   height are taken back by equal negative margins, so nothing moves. */
	.name-field {
		flex: none;
		height: 24px;
		margin: -2px -6px;
		padding: 0 6px;
		border-radius: var(--radius-sm);
		background: var(--rename-fill);
		outline: 1px solid var(--rename-edge);
		outline-offset: -1px;
	}
	.line {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* Something your server noticed wears its mark, in the accent like the
	   project page's insights. */
	.line.insight :global(svg) {
		display: inline-block;
		vertical-align: -2px;
		margin-right: 4px;
		color: var(--color-primary);
	}
	.when {
		flex: none;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.empty {
		margin: 16px 0 0;
		font-size: var(--text-label);
		line-height: 24px;
		color: var(--color-foreground-muted);
		max-width: 520px;
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.vt {
			transition: none;
		}
	}
</style>
