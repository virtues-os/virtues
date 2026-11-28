<script lang="ts">
	/**
	 * A thread's page, one column: the header (tile, name, state pill, Chat,
	 * ⋯, the description and the pills for who and what its items link), its
	 * status, any note your server raised about it, every open task in it,
	 * then two tabs. Folder is everything in it except tasks, in your order;
	 * Timeline is the thread over time. The page remembers which tab you last
	 * used on each thread. Anything dropped on the page joins the Folder.
	 *
	 * A chat about the thread opens beside it, never on this page
	 * (agents/plan/threads-plan.md, "The thread page and sidebar").
	 */
	import type { Tab } from '$lib/tabs/types';
	import type { ProjectDetail, ProjectGraphNode, Task, Week } from '$lib/api/client';
	import DetailFrame from '$lib/components/DetailFrame.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import RefPicker from '$lib/components/RefPicker.svelte';
	import TaskList from '$lib/components/tasks/TaskList.svelte';
	import NoteBox from '$lib/components/threads/NoteBox.svelte';
	import ThreadFolder from '$lib/components/threads/ThreadFolder.svelte';
	import ThreadHeader from '$lib/components/threads/ThreadHeader.svelte';
	import ThreadStatus from '$lib/components/threads/ThreadStatus.svelte';
	import ThreadTimeline from '$lib/components/threads/ThreadTimeline.svelte';
	import { THREAD_ICON } from '$lib/utils/iconHelpers';
	import { IconButton, TextAction } from '$lib';
	import { projectStore } from '$lib/stores/project.svelte';
	import { notesStore } from '$lib/stores/notes.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { thingsStore } from '$lib/stores/things.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { toast } from 'svelte-sonner';
	import { onMount } from 'svelte';
	import { ApiError, uploadDriveFile, addProjectItem, getProjectGraph, getThreadWeek } from '$lib/api/client';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { dropZone, hasFiles } from '$lib/actions/dropZone';
	import { homeOf } from '$lib/tasks/homes';
	import { droppedRefUrl, fileIntoProject, projectMemberUrl, REF_DRAG_TYPE } from '$lib/utils/projectActions';
	import { openWebLink } from '$lib/utils/webLinks';

	let { tab, active = false }: { tab: Tab; active?: boolean } = $props();

	const threadId = $derived.by(() => {
		const m = tab.route.match(/^\/thread\/([^/?#]+)/);
		return m?.[1] ?? null;
	});

	/**
	 * A live view of the store's copy, not a snapshot of it. A rename, recolor
	 * or ending from the sidebar, ⌘K or another pane lands in the store, and
	 * this page and its tab follow without being told.
	 */
	const detail = $derived<ProjectDetail | null>(threadId ? (projectStore.getCached(threadId) ?? null) : null);
	let loading = $state(false);
	let error = $state<string | null>(null);

	async function load(force = false) {
		const id = threadId;
		if (!id) return;
		loading = true;
		error = null;
		try {
			await projectStore.get(id, { force });
		} catch (e) {
			console.error('[ThreadView] Failed to load thread:', e);
			// A missing thread was most likely deleted; anything else is the server not answering.
			error =
				e instanceof ApiError && e.status === 404
					? "This thread isn't here. If you deleted it, you can restore it from Recently deleted."
					: "Your server couldn't open this thread. Check that it's running, then try again.";
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		if (threadId) load();
	});

	// The tab wears the thread's name and mark, whichever door opened it.
	$effect(() => {
		if (!detail) return;
		const icon = detail.icon || THREAD_ICON;
		if (tab.label !== detail.name || tab.icon !== icon) {
			windowShellStore.updateTab(tab.id, { label: detail.name, icon });
		}
	});

	const archived = $derived(!!detail?.archived_at);
	const color = $derived(detail ? projectColor(detail) : 'var(--color-foreground-muted)');

	// Finished tasks, for the Timeline, and notes about the thread. The task
	// list loads and refreshes the open ones.
	onMount(() => {
		notesStore.start();
		thingsStore.ensure();
		if (!tasksStore.closedLoaded) {
			tasksStore.loadClosed().catch((e) => console.error('[ThreadView] finished tasks failed:', e));
		}
		return () => notesStore.stop();
	});

	const notes = $derived(threadId ? notesStore.about(`/thread/${threadId}`) : []);

	// The people, places and organizations its items name or link, from the
	// thread's graph. Nothing is inferred from free text.
	let links = $state<ProjectGraphNode[]>([]);
	async function loadLinks() {
		const id = threadId;
		if (!id) return;
		try {
			const graph = await getProjectGraph(id);
			links = graph.nodes.filter((n) => ['person', 'place', 'org'].includes(n.entity_type));
		} catch (e) {
			// An aid, not the content: the page stands without it.
			console.error('[ThreadView] Failed to load what the thread links:', e);
			links = [];
		}
	}
	$effect(() => {
		void detail?.items.length;
		if (threadId) loadLinks();
	});

	// ── this week ──────────────────────────────────────────────────────────
	let week = $state<Week | null>(null);
	$effect(() => {
		void detail?.items.length;
		if (!threadId) return;
		getThreadWeek()
			.then((w) => (week = w))
			.catch((e) => {
				// An aid, not the content: the page stands without it.
				console.error('[ThreadView] week failed:', e);
				week = null;
			});
	});
	const weekDays = $derived(week?.threads.find((t) => t.id === threadId)?.days ?? null);

	/** A task homed here, or homed elsewhere and also about this thread. */
	function inThread(t: Task): boolean {
		const home = homeOf(t);
		if (home?.kind === 'thread' && home.id === threadId) return true;
		return (t.also_about ?? []).some((l) => l.kind === 'thread' && l.id === threadId);
	}
	const doneTasks = $derived(tasksStore.closed.filter((t) => t.status === 'done' && t.closed_at && inThread(t)));

	/** Open a member beside the thread, so the thread stays in reach. */
	function openUrl(url: string) {
		if (url.startsWith('http://') || url.startsWith('https://')) {
			void openWebLink(url);
			return;
		}
		windowShellStore.openRouteBeside(url);
	}

	/** A task opens in a tab, as it does from every list. */
	function openTask(t: Task) {
		windowShellStore.openTabFromRoute(`/task/${t.id}`, { label: t.title, focusExisting: true });
	}

	// ── tabs ───────────────────────────────────────────────────────────────
	type View = 'folder' | 'timeline';
	const VIEWS: { id: View; label: string }[] = [
		{ id: 'folder', label: 'Folder' },
		{ id: 'timeline', label: 'Timeline' },
	];
	/** The last tab used on this thread, kept in this browser only. */
	function storedView(id: string | null): View {
		if (!id) return 'folder';
		try {
			const v = localStorage.getItem(`thread-view:${id}`);
			return v === 'timeline' ? 'timeline' : 'folder';
		} catch {
			return 'folder';
		}
	}
	let view = $state<View>('folder');
	$effect(() => {
		view = storedView(threadId);
	});
	function pick(v: View) {
		view = v;
		try {
			if (threadId) localStorage.setItem(`thread-view:${threadId}`, v);
		} catch {
			// Not kept in a private window; the page still works.
		}
	}
	let tabEls = $state<Record<View, HTMLButtonElement | undefined>>({ folder: undefined, timeline: undefined });
	function tabKey(e: KeyboardEvent) {
		if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
		e.preventDefault();
		const next: View = view === 'folder' ? 'timeline' : 'folder';
		pick(next);
		tabEls[next]?.focus();
	}

	// ── adding: drops, uploads and the picker ─────────────────────────────
	let dropActive = $state(false);
	let reordering = $state(false);
	function acceptsDrop(data: DataTransfer): boolean {
		return !archived && !reordering && (hasFiles(data) || data.types.includes(REF_DRAG_TYPE));
	}

	async function upload(files: File[]) {
		const id = threadId;
		if (!id || files.length === 0) return;
		// An upload can take a while and the row only appears at the end, so
		// the drop says it was taken before it says it is done.
		const pending = toast.loading(files.length === 1 ? `Adding ${files[0].name}…` : `Adding ${files.length} files…`);
		let failed = 0;
		for (const f of files) {
			try {
				const uploaded = await uploadDriveFile('uploads', f);
				await addProjectItem(id, `/drive/${uploaded.id}`);
			} catch (err) {
				failed += 1;
				console.error('[ThreadView] adding a file failed:', err);
			}
		}
		toast.dismiss(pending);
		if (failed > 0) {
			toast.error(
				failed === 1 && files.length === 1
					? `Your server couldn't add ${files[0].name}`
					: `Your server couldn't add ${failed} of ${files.length} files`,
				{ description: 'Try adding them again' },
			);
		}
		await Promise.all([load(true), projectStore.load()]);
	}

	async function handleDrop(e: DragEvent) {
		const ref = droppedRefUrl(e);
		if (ref) {
			if (detail) await fileIntoProject(detail, ref);
			return;
		}
		const dropped = e.dataTransfer?.files;
		if (dropped && dropped.length > 0) await upload([...dropped]);
	}

	let pickerPos = $state<{ x: number; y: number } | null>(null);
	function openPicker(e: MouseEvent) {
		pickerPos = { x: e.clientX, y: e.clientY };
	}
	async function addMember(entity: { url: string }) {
		pickerPos = null;
		// Only what can be filed: not a thread, not Setup or the interview.
		const url = projectMemberUrl(entity.url);
		if (!url || !detail) return;
		await fileIntoProject(detail, url);
	}
</script>

<div
	class="thread-page"
	use:dropZone={{
		accepts: acceptsDrop,
		onActive: (on) => (dropActive = on),
		onDrop: handleDrop,
		// A sidebar row allows only a link, and a drop whose effect it does
		// not allow never fires.
		effect: (data) => (data.types.includes(REF_DRAG_TYPE) ? 'link' : 'copy'),
	}}
>
	{#if loading && !detail}
		<div class="state"><Icon icon="mynaui:spinner" width="18" class="spin" /> Loading…</div>
	{:else if error}
		<div class="state">{error} <TextAction inline onclick={() => load(true)}>Try again</TextAction></div>
	{:else if detail}
		<DetailFrame single>
			<main class="main">
				<ThreadHeader thread={detail} {links} onOpenLink={openUrl} />

				<ThreadStatus thread={detail} />

				{#each notes as n (n.key)}
					<div class="note"><NoteBox note={n} here={`/thread/${detail.id}`} /></div>
				{/each}

				<section class="tasks" aria-labelledby="tasks-h">
					<div class="head">
						<h2 id="tasks-h" class="label">Tasks</h2>
						{#if !archived}
							<IconButton
								icon="mynaui:plus"
								label="New task"
								size="nested"
								onclick={() => newTaskDialog.open({ home: { kind: 'thread', id: detail.id } })}
							/>
						{/if}
					</div>
					<TaskList
						{active}
						route={tab.route}
						projectId={detail.id}
						readonly={archived}
						hideNew
						emptyText={archived ? 'No open tasks were left.' : 'No open tasks. Use + to add one.'}
					/>
				</section>

				<div class="tabs" role="tablist" aria-label="Thread views">
					{#each VIEWS as v (v.id)}
						<button
							bind:this={tabEls[v.id]}
							type="button"
							class="tb"
							class:on={view === v.id}
							role="tab"
							id={`thread-tab-${v.id}`}
							aria-selected={view === v.id}
							aria-controls={`thread-panel-${v.id}`}
							tabindex={view === v.id ? 0 : -1}
							onclick={() => pick(v.id)}
							onkeydown={tabKey}>{v.label}</button
						>
					{/each}
				</div>

				<div class="panel" role="tabpanel" id={`thread-panel-${view}`} aria-labelledby={`thread-tab-${view}`}>
					{#if view === 'folder'}
						<ThreadFolder
							thread={detail}
							readonly={archived}
							onOpen={openUrl}
							onAdd={openPicker}
							onUpload={upload}
							onReorderDrag={(on) => (reordering = on)}
						/>
					{:else}
						<ThreadTimeline
							thread={detail}
							{weekDays}
							today={week?.today ?? null}
							{color}
							{doneTasks}
							onOpen={openUrl}
							onOpenTask={openTask}
						/>
					{/if}
				</div>
			</main>

			{#if dropActive}
				<div class="drop-over" aria-hidden="true">
					<span class="drop-card"><Icon icon="mynaui:upload" width="16" />Drop to add it to {detail.name}</span>
				</div>
			{/if}
		</DetailFrame>
	{:else}
		<div class="state">Thread not found.</div>
	{/if}
</div>

{#if pickerPos && detail}
	<RefPicker
		mode="single"
		position={pickerPos}
		placeholder="Add a chat, page, person or link…"
		excludeIds={detail.items.map((i) => i.url)}
		filter={(e) => !!projectMemberUrl(e.url)}
		onSelect={addMember}
		onClose={() => (pickerPos = null)}
	/>
{/if}

<style>
	.thread-page {
		width: 100%;
		height: 100%;
		overflow-y: auto;
	}
	.main {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.state {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 48px 32px;
		color: var(--color-foreground-muted);
	}
	.note {
		margin-top: 16px;
	}
	.tasks {
		margin-top: 32px;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		min-height: 28px;
		margin-bottom: 4px;
	}
	.label {
		margin: 0;
		font-size: var(--text-small);
		font-weight: 400;
		line-height: 20px;
		color: var(--color-foreground-muted);
	}

	/* The two views: real tabs, the chosen one darker and filled. */
	.tabs {
		display: flex;
		gap: 4px;
		margin-top: 36px;
	}
	.tb {
		height: 34px;
		padding: 0 14px;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.tb:hover,
	.tb:focus-visible {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.tb.on {
		background: var(--active-bg);
		color: var(--color-foreground);
	}
	.panel {
		min-height: 120px;
	}

	/* Anything dragged over the page lands in the thread. */
	.drop-over {
		position: absolute;
		inset: 16px;
		display: grid;
		place-items: center;
		border: 2px dashed var(--drop-line);
		border-radius: var(--radius-xl);
		background: var(--drop-tint);
		pointer-events: none;
		animation: drop-in var(--motion-hover-in) var(--ease-premium) both;
		z-index: 2;
	}
	.drop-card {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 8px 16px;
		border-radius: var(--radius-full);
		background: var(--color-surface);
		box-shadow: var(--shadow-float);
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	@keyframes drop-in {
		from {
			opacity: 0;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.tb {
			transition: none;
		}
		.drop-over {
			animation: none;
		}
	}
</style>
