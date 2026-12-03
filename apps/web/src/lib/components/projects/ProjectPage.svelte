<script lang="ts">
	/**
	 * A project's page, wherever it is shown: in its own tab (`ProjectView`) and
	 * beside the Inbox's list (`ProjectPreview`, `embedded`). A short cover
	 * across the top when the project has one, the header (tile, name, and
	 * the property table: Goal, Description, Links), then what it holds
	 * (`ProjectList`): kind pills with search, its tasks, and every page,
	 * file, link, chat and record.
	 *
	 * A project with a goal has the Virtues Tracking rail beside the list
	 * (`ProjectTracking`). In a narrow column (a phone, one side of a split,
	 * the Inbox's preview) the rail folds into one row under the properties.
	 * A project with no goal has no rail, and its one column is centered at
	 * 48rem until you widen it from the page bar.
	 *
	 * Anything dropped on the page joins the project, and so does anything
	 * pasted while you are not typing: files are uploaded, a web address
	 * becomes a link, and other text becomes a page.
	 *
	 * A chat about the project opens beside it, never on this page
	 * (agents/plan/threads-plan.md, "The thread page and sidebar"): Ask in
	 * the page bar starts one.
	 *
	 * In its own tab the page scrolls itself, sits in the page frame at the
	 * tab's width, and takes the keys and a paste. `embedded` is the page
	 * inside another view's column: that view scrolls and sets the width, the
	 * cover is a band inside the column, and the page takes no keys and no
	 * paste, which belong to the view around it.
	 */
	import type { Note, ProjectDetail, ProjectGraphNode, Suggestion, Task } from '$lib/api/client';
	import DetailFrame from '$lib/components/DetailFrame.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import RefPicker from '$lib/components/RefPicker.svelte';
	import TaskList from '$lib/components/tasks/TaskList.svelte';
	import ProjectHeader from '$lib/components/projects/ProjectHeader.svelte';
	import ProjectList from '$lib/components/projects/ProjectList.svelte';
	import ProjectTracking from '$lib/components/projects/ProjectTracking.svelte';
	import { TextAction } from '$lib';
	import { projectStore } from '$lib/stores/project.svelte';
	import { newProjectDialog } from '$lib/stores/newProject.svelte';
	import { newTaskDialog } from '$lib/stores/newTask.svelte';
	import { notesStore } from '$lib/stores/notes.svelte';
	import { suggestionsStore } from '$lib/stores/suggestions.svelte';
	import { tasksStore } from '$lib/stores/tasks.svelte';
	import { thingsStore } from '$lib/stores/things.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { projectViewPrefs } from '$lib/projects/viewPrefs.svelte';
	import { toast } from 'svelte-sonner';
	import { onMount, type Snippet } from 'svelte';
	import { slide } from '$lib/utils/transitions';
	import { ApiError, uploadDriveFile, addProjectItem, createPage, getNotes, getProjectGraph, startSmartFolder } from '$lib/api/client';
	import { boxApiVersion } from '$lib/boxApi';
	import ProjectSmartFolder from '$lib/components/projects/ProjectSmartFolder.svelte';
	import { backendUrl } from '$lib/config/backend';
	import { dropZone, hasFiles } from '$lib/actions/dropZone';
	import { droppedRefUrl, fileIntoProject, projectMemberUrl, REF_DRAG_TYPE } from '$lib/utils/projectActions';
	import { openWebLink } from '$lib/utils/webLinks';

	let {
		projectId,
		active = false,
		route,
		embedded = false,
		onPickTask,
		headerExtra,
	}: {
		projectId: string | null;
		/** This page is the tab in front, so the keys and a paste are its. */
		active?: boolean;
		/** The tab's route, which can name a task to pick (`?task=`). */
		route?: string;
		embedded?: boolean;
		/**
		 * A task was chosen in the table. The view around the page answers
		 * true when it shows the task itself; otherwise the task opens on its
		 * own page.
		 */
		onPickTask?: (task: Task) => boolean;
		/** Controls the view around the page puts in the header, after the page's own. */
		headerExtra?: Snippet;
	} = $props();

	/**
	 * A live view of the store's copy, not a snapshot of it. A rename, recolor
	 * or ending from the sidebar, ⌘K or another pane lands in the store, and
	 * this page and its tab follow without being told.
	 */
	const detail = $derived<ProjectDetail | null>(projectId ? (projectStore.getCached(projectId) ?? null) : null);
	let loading = $state(false);
	let error = $state<string | null>(null);

	async function load(force = false) {
		const id = projectId;
		if (!id) return;
		loading = true;
		error = null;
		try {
			await projectStore.get(id, { force });
		} catch (e) {
			console.error('[ProjectPage] Failed to load project:', e);
			// A missing project was most likely deleted; anything else is the server not answering.
			error =
				e instanceof ApiError && e.status === 404
					? "This project isn't here. If you deleted it, you can restore it from Recently deleted."
					: "Your server couldn't open this project. Check that it's running, then try again.";
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		if (projectId) load();
	});

	// Opening the page is the look that clears the project's sidebar dot. A
	// tab restored behind others has not been looked at.
	$effect(() => {
		if (projectId && active && !embedded) void projectStore.markSeen(projectId);
	});

	const archived = $derived(!!detail?.archived_at);
	/** The Virtues Tracking rail is for a project with a goal. */
	const hasRail = $derived(!!detail?.goal);

	// ── Smart folder's setup ─────────────────────────────────────────────
	// Setting it up by example came with API 19.
	let boxApi = $state(0);
	$effect(() => {
		void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});
	/** The setup panel is open. It closes when you move to another project. */
	let setup = $state(false);
	$effect(() => {
		void projectId;
		setup = false;
	});
	const canSetUp = $derived(boxApi >= 19 && !embedded && !archived);
	// A project made in the dialog with Smart folder on and only a name opens
	// its setup here, once. Written after the reset above, so it runs after it.
	$effect(() => {
		if (!projectId || !canSetUp || newProjectDialog.setUpSmartFolderFor !== projectId) return;
		newProjectDialog.setUpSmartFolderFor = null;
		setup = true;
	});
	/** A goal turned Smart folder on and nobody has said how far back to look, so the page offers it once. */
	const offersLookBack = $derived(canSetUp && !!detail?.is_adding_automatic && detail.look_back == null);
	/** A look back is running: its records arrive as your server finds them. */
	const lookingBack = $derived(!!detail?.is_adding_automatic && !!detail.look_back && detail.look_back !== 'today' && !detail.looked_back_at);
	$effect(() => {
		if (!lookingBack || !projectId) return;
		const id = projectId;
		// A look back takes about five seconds on a real server, so the page asks often while one runs.
		const timer = setInterval(() => void projectStore.get(id, { force: true }).catch(() => {}), 2000);
		return () => clearInterval(timer);
	});
	/** "Not now" to the offer: nothing from before today, said once, so the offer does not come back. */
	async function declineLookBack() {
		if (!detail) return;
		try {
			await startSmartFolder(detail.id, { back: 'today' });
			await projectStore.get(detail.id, { force: true });
		} catch (e) {
			console.error('[ProjectPage] declining the look back failed:', e);
			toast.error("Your server couldn't save that", { description: 'Nothing changed. Try again' });
		}
	}

	// Notes about the project. The task list loads and refreshes its own tasks.
	onMount(() => {
		notesStore.start();
		thingsStore.ensure();
		void suggestionsStore.load();
		return () => notesStore.stop();
	});

	const notes = $derived(projectId ? notesStore.about(`/project/${projectId}`) : []);

	/**
	 * The insights about the project that you set aside. They have left the
	 * Inbox and stay listed here. Read again when the live list changes, so
	 * one you just set aside moves down at once.
	 */
	let pastNotes = $state<Note[]>([]);
	$effect(() => {
		const about = projectId ? `/project/${projectId}` : null;
		void notesStore.revision;
		void notesStore.items.length;
		if (!about) return;
		let stale = false;
		getNotes({ setAside: true })
			.then((all) => {
				if (!stale) pastNotes = all.filter((n) => n.subjects.includes(about));
			})
			.catch((e) => console.error('[ProjectPage] loading set-aside insights failed:', e));
		return () => {
			stale = true;
		};
	});

	// What your server suggests for this project. Accepting a task adds
	// it, so the task list is read again.
	const changes = $derived(projectId ? suggestionsStore.items.filter((s) => s.project_id === projectId) : []);
	async function acceptChange(change: Suggestion) {
		await suggestionsStore.accept(change);
		if (change.kind === 'task') void tasksStore.refresh();
	}

	// The people, places and organizations its items name or link, from the
	// project's graph. Nothing is inferred from free text.
	let links = $state<ProjectGraphNode[]>([]);
	/** The project whose links have been read, so an empty list can be told from one still loading. */
	let linksFor = $state<string | null>(null);
	async function loadLinks() {
		const id = projectId;
		if (!id) return;
		try {
			const graph = await getProjectGraph(id);
			if (id !== projectId) return;
			links = graph.nodes.filter((n) => ['person', 'place', 'org', 'object'].includes(n.entity_type));
			linksFor = id;
		} catch (e) {
			// An aid, not the content: the page stands without it, and without
			// the offer to link, since the list is unknown.
			console.error('[ProjectPage] Failed to load what the project links:', e);
			links = [];
		}
	}
	$effect(() => {
		void detail?.items.length;
		if (projectId) loadLinks();
	});

	/** Open a member beside the project, so the project stays in reach. */
	function openUrl(url: string) {
		if (url.startsWith('http://') || url.startsWith('https://')) {
			void openWebLink(url);
			return;
		}
		windowShellStore.openRouteBeside(url);
	}

	// ── adding: drops, uploads and the picker ─────────────────────────────
	let dropActive = $state(false);
	let reordering = $state(false);
	function acceptsDrop(data: DataTransfer): boolean {
		return !archived && !reordering && (hasFiles(data) || data.types.includes(REF_DRAG_TYPE));
	}

	async function upload(files: File[]) {
		const id = projectId;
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
				console.error('[ProjectPage] adding a file failed:', err);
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
	/** The picker adds anything, or only a person, place or organization to link. */
	let pickerLinks = $state(false);
	function openPicker(e: MouseEvent, linksOnly = false) {
		pickerLinks = linksOnly;
		// Add a link opens its picker under the button, so it covers neither
		// the button nor the row. The Add menu's row has closed by then, so
		// that picker opens where you pressed.
		const box = linksOnly ? (e.currentTarget as HTMLElement | null)?.getBoundingClientRect() : null;
		pickerPos = box ? { x: box.left, y: box.bottom + 4 } : { x: e.clientX, y: e.clientY };
	}
	const LINKABLE = /^\/(person|place|org|object)\//;
	async function addMember(entity: { url: string }) {
		pickerPos = null;
		// Only what can be filed: not a project, not Setup or the interview.
		const url = projectMemberUrl(entity.url);
		if (!url || !detail) return;
		await fileIntoProject(detail, url);
	}

	// ── the header's controls ─────────────────────────────────────────────
	let fileInput: HTMLInputElement | undefined = $state();

	/** A new page in the project, opened beside it so the project stays in reach. */
	async function newPage(title = 'Untitled', content = '', open = true) {
		const id = projectId;
		if (!id) return;
		try {
			const page = await createPage(title, content, id);
			windowShellStore.invalidateViewCache('page');
			await load(true);
			if (open) openUrl(`/page/${page.id}`);
			else toast(`Added a page to ${detail?.name ?? 'the project'}`);
		} catch (e) {
			console.error('[ProjectPage] creating a page failed:', e);
			toast.error("Your server couldn't create the page", { description: 'Nothing was added. Try again' });
		}
	}

	// ── paste anywhere ────────────────────────────────────────────────────
	const WEB_ADDRESS = /^https?:\/\/\S+$/i;
	async function onPaste(e: ClipboardEvent) {
		if (embedded || !active || !detail || archived || e.defaultPrevented) return;
		const t = e.target as HTMLElement | null;
		if (t && (t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName))) return;
		const data = e.clipboardData;
		if (!data) return;
		const files = [...data.files];
		if (files.length > 0) {
			e.preventDefault();
			await upload(files);
			return;
		}
		const text = data.getData('text/plain').trim();
		if (!text) return;
		e.preventDefault();
		const lines = text.split(/\s*\n\s*/).filter(Boolean);
		if (lines.every((l) => WEB_ADDRESS.test(l))) {
			for (const url of lines) await fileIntoProject(detail, url);
			return;
		}
		// The first line names the page, cut short enough to be a title.
		const first = lines[0].replace(/^#+\s*/, '');
		await newPage(first.length > 80 ? `${first.slice(0, 77)}…` : first, text, false);
	}
</script>

<svelte:window onpaste={onPaste} />

<div
	class="project-page"
	class:embedded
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
		{#if detail.cover_url}
			<div class="cover" transition:slide style:background-image={`url(${backendUrl(detail.cover_url)})`} aria-hidden="true"></div>
		{/if}
		{#if embedded}
			<div class="embed">{@render body(detail)}</div>
		{:else}
			<DetailFrame single={!hasRail} measure="48rem" flush={!!detail.cover_url}>{@render body(detail)}</DetailFrame>
		{/if}
	{:else}
		<div class="state">Project not found.</div>
	{/if}
</div>

{#snippet body(detail: ProjectDetail)}
	<main class="main">
		<ProjectHeader
			project={detail}
			inBar={!embedded}
			extra={headerExtra}
			links={linksFor === detail.id ? links : []}
			linksReady={linksFor === detail.id}
			onOpenLink={openUrl}
			onAddLink={(e) => openPicker(e, true)}
			onNewTask={() => newTaskDialog.open({ home: { kind: 'project', id: detail.id } })}
			onNewPage={() => newPage()}
			onUpload={() => fileInput?.click()}
			onPick={(e) => openPicker(e)}
			onSetUpSmartFolder={canSetUp ? () => (setup = true) : undefined}
			settingUp={setup && canSetUp}
			onCancelSetUp={() => (setup = false)}
		/>
		{#if setup && canSetUp}
			<ProjectSmartFolder project={detail} already={!!detail.is_adding_automatic} onOpen={openUrl} onClose={() => (setup = false)} />
		{:else if offersLookBack}
			<p class="sf-line">
				Smart folder adds what fits as it arrives. It can also look back for what you already have.
				<span class="sf-acts">
					<TextAction inline onclick={() => (setup = true)}>Look back</TextAction>
					<TextAction inline quiet onclick={() => void declineLookBack()}>Not now</TextAction>
				</span>
			</p>
		{:else if lookingBack}
			<p class="sf-line"><Icon icon="mynaui:spinner" width="14" class="spin" />Smart folder is looking back. Records show up here as it finds them.</p>
		{/if}
		{#if hasRail}
			<div class="rail-fold" class:always={embedded}><ProjectTracking project={detail} {notes} {pastNotes} folded /></div>
		{/if}
		<input
			bind:this={fileInput}
			type="file"
			multiple
			hidden
			onchange={(e) => {
				const picked = [...(e.currentTarget.files ?? [])];
				e.currentTarget.value = '';
				void upload(picked);
			}}
		/>

		<ProjectList
			project={detail}
			readonly={archived}
			{active}
			{changes}
			onAcceptChange={(c) => void acceptChange(c)}
			onSetAsideChange={(c) => void suggestionsStore.setAside(c)}
			onOpen={openUrl}
			onReorderDrag={(on) => (reordering = on)}
		>
			{#snippet tasks(find: string)}
				<TaskList
					{active}
					route={route ?? `/project/${detail.id}`}
					projectId={detail.id}
					onPick={onPickTask}
					readonly={archived}
					hideNew
					serif
					{find}
					finished={projectViewPrefs.finished ? 'shown' : 'hidden'}
					emptyText={null}
				/>
			{/snippet}
		</ProjectList>
	</main>

	{#if hasRail && !embedded}
		<div class="rail-side"><ProjectTracking project={detail} {notes} {pastNotes} /></div>
	{/if}

	{#if dropActive}
		<div class="drop-over" aria-hidden="true">
			<span class="drop-card"><Icon icon="mynaui:upload" width="16" />Drop to add it to {detail.name}</span>
		</div>
	{/if}
{/snippet}

{#if pickerPos && detail}
	<RefPicker
		mode="single"
		position={pickerPos}
		placeholder={pickerLinks ? 'A person, place, organization or object…' : 'Add a chat, page, person or link…'}
		excludeIds={detail.items.map((i) => i.url)}
		filter={(e) => (pickerLinks ? LINKABLE.test(e.url) : !!projectMemberUrl(e.url))}
		onSelect={addMember}
		onClose={() => (pickerPos = null)}
	/>
{/if}

<style>
	.project-page {
		width: 100%;
		height: 100%;
		overflow-y: auto;
	}
	/* The cover runs edge to edge with no padding and stays short, so the
	   list starts high on the page; the header's tile overlaps its bottom edge. */
	.cover {
		height: clamp(96px, 16vh, 120px);
		background-size: cover;
		background-position: center;
	}
	/* Inside another view's column: that view scrolls and gives the width.
	   The column is the container the header and list size themselves by. */
	.project-page.embedded {
		height: auto;
		overflow: visible;
		container-type: inline-size;
		/* The cover is a band with corners here, so the tile steps in from its edge. */
		--tile-inset: 16px;
	}
	.embedded .cover {
		border-radius: var(--radius-lg);
	}
	.embed {
		position: relative;
	}
	.embedded .state {
		padding: 0;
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
	/* The rail beside the list, and its folded row for a narrow column.
	   The frame is the container: it stacks its columns at 900px, and there
	   the rail folds instead of going under the list. */
	/* One line under the properties about Smart folder: its offer to look
	   back, or that a look back is running. */
	.sf-line {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 12px;
		margin: 16px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	/* The two answers stay together when the line wraps. */
	.sf-acts {
		display: inline-flex;
		gap: 12px;
		white-space: nowrap;
	}
	.rail-fold {
		display: none;
	}
	.rail-fold.always {
		display: block;
	}
	/* The frame's gutter is 64px; the rail's rule sits 48px from the list,
	   with 32px inside it, so the rule reads as the rail's own edge. */
	.rail-side {
		min-width: 0;
		margin-left: -16px;
	}
	@container (max-width: 900px) {
		.rail-fold {
			display: block;
		}
		.rail-side {
			display: none;
		}
	}
	/* Anything dragged over the page lands in the project. */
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
		.drop-over {
			animation: none;
		}
	}
</style>
