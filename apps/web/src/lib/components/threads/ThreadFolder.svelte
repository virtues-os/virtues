<script lang="ts">
	/**
	 * A thread's Folder: everything in it except its tasks. Files, links,
	 * pages, chats, events and messages, in three views you switch between:
	 *
	 *   list     rows grouped by kind; a group folds
	 *   sheets   each thing as a small sheet showing its own first words
	 *   beside   a narrow list with the chosen thing readable beside it
	 *
	 * The view is remembered in this browser. Find narrows any view as you
	 * type: it matches names, and the first words of a page, file, link or
	 * chat, and its last row searches everything you have.
	 *
	 * The Folder keeps your order and never says so: a new item arrives at
	 * the top, and a row you drag (or move with Alt+Up and Alt+Down) stays
	 * where you put it. The order is `app_thread_items.sort_order`, highest
	 * first; in the list it holds inside each kind.
	 *
	 * A row can be dragged out, onto a thread in the sidebar or into a page.
	 * Its menu opens it, marks a page as your draft or a source, files it in
	 * another thread, or takes it out of this one.
	 */
	import type { ItemPreview, ProjectDetail, ProjectItemRole } from '$lib/api/client';
	import { getThreadPreviews, reextractDriveFile } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import { IconButton, TextAction } from '$lib';
	import { projectStore } from '$lib/stores/project.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { search } from '$lib/stores/search.svelte';
	import { getProjectMenuItems } from '$lib/utils/contextMenuItems';
	import { memberIcon, memberName, removeFromProject, startRefDrag } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';

	let {
		thread,
		readonly = false,
		active = false,
		onOpen,
		onAdd,
		onUpload,
		onReorderDrag,
	}: {
		thread: ProjectDetail;
		readonly?: boolean;
		/** This tab is the one in front, so its keys are the Folder's. */
		active?: boolean;
		onOpen: (url: string) => void;
		onAdd: (e: MouseEvent) => void;
		onUpload: (files: File[]) => void;
		/** Says when a row is being dragged to reorder, so the page does not offer to add it. */
		onReorderDrag?: (active: boolean) => void;
	} = $props();

	interface Row {
		url: string;
		title: string;
		kind: string;
		group: string;
		icon: string;
		/** The time the row is dated by. */
		at: string;
		role?: string;
		status?: string;
		/** Has a row in `app_thread_items`, so it takes part in the order. */
		ordered: boolean;
	}

	/** What a member is, from its route: its word, and the group it is listed in. */
	function kindOf(url: string): [string, string] {
		if (url.startsWith('/chat/')) return ['Chat', 'Chats'];
		if (url.startsWith('/record/calendar_event/')) return ['Event', 'Events'];
		if (url.startsWith('/record/communication_message/') || url.startsWith('/record/communication_email/')) return ['Message', 'Messages'];
		if (url.startsWith('/record/')) return ['Record', 'Records'];
		if (/^https?:\/\//.test(url)) return ['Link', 'Links'];
		const kinds: Record<string, [string, string]> = {
			page: ['Page', 'Pages'],
			drive: ['File', 'Files'],
			person: ['Person', 'People'],
			place: ['Place', 'Places'],
			org: ['Organization', 'Organizations'],
			thing: ['Thing', 'Things'],
			day: ['Day', 'Days'],
		};
		return kinds[url.split('/')[1] ?? ''] ?? ['Added', 'Other'];
	}
	const GROUP_ORDER = ['Pages', 'Files', 'Links', 'Chats', 'Events', 'Messages', 'Records', 'People', 'Places', 'Organizations', 'Things', 'Days', 'Other'];

	let statusOverride = $state<Record<string, string>>({});

	const rows = $derived.by<Row[]>(() => {
		const chats = new Map((thread.chats ?? []).map((c) => [`/chat/${c.id}`, c]));
		const ordered = [...thread.items]
			.sort((a, b) => b.sort_order - a.sort_order || b.added_at.localeCompare(a.added_at))
			.map((i): Row => {
				const chat = chats.get(i.url);
				const [kind, group] = kindOf(i.url);
				return {
					url: i.url,
					title: chat ? chat.title || 'Untitled chat' : memberName(i),
					kind,
					group,
					icon: chat ? 'atlas:chats' : memberIcon(i.url),
					at: chat?.created_at ?? i.occurred_at ?? i.added_at,
					role: i.role,
					status: statusOverride[i.url] ?? i.status ?? undefined,
					ordered: true,
				};
			});
		const listed = new Set(ordered.map((r) => r.url));
		const loose = (thread.chats ?? [])
			.filter((c) => !listed.has(`/chat/${c.id}`))
			.map((c): Row => ({
				url: `/chat/${c.id}`,
				title: c.title || 'Untitled chat',
				kind: 'Chat',
				group: 'Chats',
				icon: 'atlas:chats',
				at: c.created_at ?? c.last_message_at,
				ordered: false,
			}));
		return [...ordered, ...loose];
	});

	// ── the first words of each thing ──────────────────────────────────────
	let previews = $state<Record<string, ItemPreview>>({});
	$effect(() => {
		void thread.items.length;
		void (thread.chats ?? []).length;
		const id = thread.id;
		getThreadPreviews(id)
			.then((p) => {
				if (id === thread.id) previews = p;
			})
			.catch((e) => {
				// An aid, not the content: sheets fall back to the kind's mark,
				// and a server older than previews answers 404.
				console.error('[ThreadFolder] previews failed:', e);
				previews = {};
			});
	});

	// ── the view ───────────────────────────────────────────────────────────
	type View = 'list' | 'sheets' | 'beside';
	const VIEWS: { id: View; label: string; icon: string }[] = [
		{ id: 'list', label: 'List', icon: 'mynaui:list' },
		{ id: 'sheets', label: 'Sheets', icon: 'mynaui:grid' },
		{ id: 'beside', label: 'List with a preview', icon: 'mynaui:sidebar' },
	];
	function storedView(): View {
		try {
			const v = localStorage.getItem('thread-folder-view');
			return v === 'sheets' || v === 'beside' ? v : 'list';
		} catch {
			return 'list';
		}
	}
	let view = $state<View>(storedView());
	function pickView(v: View) {
		view = v;
		try {
			localStorage.setItem('thread-folder-view', v);
		} catch {
			// Not kept in a private window; the Folder still works.
		}
	}

	// ── find ───────────────────────────────────────────────────────────────
	let finding = $state(false);
	let query = $state('');
	let findEl: HTMLInputElement | undefined = $state();
	const q = $derived(query.trim().toLowerCase());

	function openFind() {
		finding = true;
		queueMicrotask(() => findEl?.focus());
	}
	function closeFind() {
		finding = false;
		query = '';
	}

	/** Where a row answers the query: in its name, or in its first words. */
	function whereOf(r: Row): { inTitle: boolean; snippet: string | null } | null {
		if (!q) return { inTitle: false, snippet: null };
		const inTitle = r.title.toLowerCase().includes(q);
		const p = previews[r.url];
		const body = p ? [p.title, p.question, p.text].filter(Boolean).join(' ') : '';
		const at = body.toLowerCase().indexOf(q);
		if (!inTitle && at < 0) return null;
		if (inTitle || at < 0) return { inTitle, snippet: null };
		const from = Math.max(0, at - 24);
		const to = Math.min(body.length, at + q.length + 32);
		return { inTitle, snippet: `${from > 0 ? '…' : ''}${body.slice(from, to).replace(/\s+/g, ' ')}${to < body.length ? '…' : ''}` };
	}

	const shown = $derived(rows.filter((r) => whereOf(r) !== null));

	/** A string cut at each match, so the match can be marked. */
	function marked(text: string): { text: string; hit: boolean }[] {
		if (!q) return [{ text, hit: false }];
		const out: { text: string; hit: boolean }[] = [];
		const lower = text.toLowerCase();
		let i = 0;
		for (;;) {
			const at = lower.indexOf(q, i);
			if (at < 0) break;
			if (at > i) out.push({ text: text.slice(i, at), hit: false });
			out.push({ text: text.slice(at, at + q.length), hit: true });
			i = at + q.length;
		}
		if (i < text.length) out.push({ text: text.slice(i), hit: false });
		return out;
	}

	// ── groups ─────────────────────────────────────────────────────────────
	function storedFolded(): string[] {
		try {
			return JSON.parse(localStorage.getItem('thread-folder-folded') ?? '[]');
		} catch {
			return [];
		}
	}
	let folded = $state<string[]>(storedFolded());
	function toggleGroup(g: string) {
		folded = folded.includes(g) ? folded.filter((x) => x !== g) : [...folded, g];
		try {
			localStorage.setItem('thread-folder-folded', JSON.stringify(folded));
		} catch {
			// Not kept in a private window.
		}
	}
	const groups = $derived(
		GROUP_ORDER.map((g) => ({ name: g, rows: shown.filter((r) => r.group === g) })).filter((g) => g.rows.length > 0),
	);

	// ── a row's words ──────────────────────────────────────────────────────
	function day(iso: string): string {
		const d = new Date(iso);
		const sameYear = d.getFullYear() === new Date().getFullYear();
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: sameYear ? undefined : 'numeric' });
	}
	/** What is said after a name, quietly: a draft, or how reading a file is going. */
	function aside(r: Row): string | null {
		if (r.role === 'manuscript') return 'Your draft';
		if (r.status === 'pending' || r.status === 'extracting') return 'Reading…';
		if (r.status === 'no_text') return 'No text layer';
		return null;
	}
	function host(url: string): string {
		try {
			return new URL(url).host.replace(/^www\./, '');
		} catch {
			return url;
		}
	}

	async function retry(url: string) {
		const fileId = url.split('/')[2];
		if (!fileId) return;
		try {
			await reextractDriveFile(fileId);
			statusOverride = { ...statusOverride, [url]: 'pending' };
		} catch (e) {
			console.error('[ThreadFolder] reading the file again failed:', e);
			toast.error("Your server couldn't read that file again", { description: 'Try again in a moment' });
		}
	}

	async function setRole(url: string, role: ProjectItemRole) {
		try {
			await projectStore.setItemRole(thread.id, url, role);
		} catch (e) {
			console.error('[ThreadFolder] role change failed:', e);
			toast.error("Your server couldn't change that", { description: 'Nothing changed. Try again' });
		}
	}

	function menu(r: Row, e: MouseEvent) {
		e.preventDefault();
		const items: ContextMenuItem[] = [{ id: 'open', label: 'Open', icon: 'mynaui:external-link', action: () => onOpen(r.url) }];
		if (r.url.startsWith('/page/') && !readonly) {
			const draft = r.role === 'manuscript';
			items.push({
				id: 'draft',
				label: draft ? 'Use as a source' : 'Mark as your draft',
				description: draft ? 'Chats here can draw on it again' : "Chats here won't cite it back to you",
				icon: draft ? 'mynaui:book-open' : 'mynaui:pen',
				dividerBefore: true,
				action: () => setRole(r.url, draft ? 'library' : 'manuscript'),
			});
		}
		items.push(
			...getProjectMenuItems(r.url).map((i) => ({
				...i,
				submenu: i.submenu?.filter((s) => s.id !== 'remove-from-project'),
			})),
		);
		if (!readonly) {
			items.push({
				id: 'remove',
				label: 'Remove from thread',
				icon: 'mynaui:x',
				dividerBefore: true,
				variant: 'destructive',
				action: () => void removeFromProject(thread, r.url),
			});
		}
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	function addMenu(e: MouseEvent) {
		const at = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: at.left, y: at.bottom + 4 }, [
			{ id: 'pick', label: 'A chat, page, person or link…', icon: 'mynaui:plus', action: () => onAdd(e) },
			{ id: 'upload', label: 'Upload files…', icon: 'mynaui:upload', action: () => fileInput?.click() },
		]);
	}

	// ── your order ─────────────────────────────────────────────────────────
	let dragging = $state<string | null>(null);
	/** A dragged row would land before this row, or after it. */
	let dropAt = $state<{ url: string; after: boolean } | null>(null);
	const canOrder = $derived(!readonly && !q && view === 'list');

	async function saveOrder(urls: string[]) {
		try {
			// Shown highest first, stored lowest first.
			await projectStore.reorderItems(thread.id, [...urls].reverse());
		} catch (e) {
			console.error('[ThreadFolder] reorder failed:', e);
			toast.error("Your server couldn't keep that order", { description: 'Try moving it again' });
		}
	}
	/** Put `url` just before or after `target` in your order. */
	function place(url: string, target: string, after: boolean) {
		if (url === target) return;
		const urls = rows.filter((r) => r.ordered).map((r) => r.url);
		const from = urls.indexOf(url);
		if (from < 0) return;
		urls.splice(from, 1);
		const to = urls.indexOf(target);
		if (to < 0) return;
		urls.splice(after ? to + 1 : to, 0, url);
		void saveOrder(urls);
	}

	function onDragStart(e: DragEvent, r: Row) {
		startRefDrag(e, r.url, r.title);
		if (r.ordered && canOrder) {
			dragging = r.url;
			onReorderDrag?.(true);
		}
	}
	function endDrag() {
		dragging = null;
		dropAt = null;
		onReorderDrag?.(false);
	}
	function onDragOver(e: DragEvent, r: Row) {
		const moving = rows.find((x) => x.url === dragging);
		// A row moves among its own kind: that is where the list shows it.
		if (!moving || moving.group !== r.group) return;
		e.preventDefault();
		e.stopPropagation();
		if (e.dataTransfer) e.dataTransfer.dropEffect = 'link';
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		dropAt = { url: r.url, after: e.clientY >= box.top + box.height / 2 };
	}
	function onDrop(e: DragEvent) {
		if (!dragging || !dropAt) return;
		e.preventDefault();
		e.stopPropagation();
		place(dragging, dropAt.url, dropAt.after);
		endDrag();
	}

	// ── keys ───────────────────────────────────────────────────────────────
	let chosen = $state<string | null>(null);
	const chosenRow = $derived(shown.find((r) => r.url === chosen) ?? shown[0] ?? null);

	function rowKey(e: KeyboardEvent, r: Row, peers: Row[]) {
		if (e.key === 'Enter') {
			e.preventDefault();
			onOpen(r.url);
			return;
		}
		const i = peers.findIndex((x) => x.url === r.url);
		if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
			if (!canOrder || !r.ordered) return;
			e.preventDefault();
			const target = peers[i + (e.key === 'ArrowUp' ? -1 : 1)];
			if (target?.ordered) place(r.url, target.url, e.key === 'ArrowDown');
			return;
		}
		if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
			const next = peers[i + (e.key === 'ArrowUp' ? -1 : 1)];
			if (!next) return;
			e.preventDefault();
			chosen = next.url;
			const list = (e.currentTarget as HTMLElement).closest('[data-rows]');
			list?.querySelector<HTMLElement>(`[data-url="${CSS.escape(next.url)}"]`)?.focus();
		}
	}

	function windowKey(e: KeyboardEvent) {
		if (!active || e.defaultPrevented) return;
		const t = e.target as HTMLElement | null;
		const typing = !!t && (t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName));
		if (e.key === '/' && !typing && !e.metaKey && !e.ctrlKey && !e.altKey) {
			e.preventDefault();
			openFind();
		}
	}

	let fileInput: HTMLInputElement | undefined = $state();
</script>

<svelte:window onkeydown={windowKey} />

<div class="bar">
	<h2 class="label">Folder</h2>
	<div class="views" role="radiogroup" aria-label="View">
		{#each VIEWS as v (v.id)}
			<button
				type="button"
				class="view"
				class:on={view === v.id}
				role="radio"
				aria-checked={view === v.id}
				aria-label={v.label}
				data-tip={v.label}
				onclick={() => pickView(v.id)}
			>
				<Icon icon={v.icon} width="16" />
			</button>
		{/each}
	</div>
	<span class="grow"></span>
	{#if finding}
		<label class="find">
			<Icon icon="mynaui:search" width="16" />
			<input
				bind:this={findEl}
				bind:value={query}
				placeholder={`Find in ${thread.name}`}
				aria-label={`Find in ${thread.name}`}
				onkeydown={(e) => {
					if (e.key === 'Escape') {
						e.preventDefault();
						closeFind();
					}
				}}
			/>
			<button type="button" class="esc" onclick={closeFind}>Esc</button>
		</label>
	{:else}
		<IconButton icon="mynaui:search" label="Find in this thread" size="nested" onclick={openFind} />
	{/if}
	{#if !readonly}
		<button type="button" class="add" onclick={addMenu}><Icon icon="mynaui:plus" width="14" />Add</button>
		<input
			bind:this={fileInput}
			type="file"
			multiple
			hidden
			onchange={(e) => {
				const files = [...((e.currentTarget as HTMLInputElement).files ?? [])];
				(e.currentTarget as HTMLInputElement).value = '';
				if (files.length) onUpload(files);
			}}
		/>
	{/if}
</div>

{#if rows.length === 0}
	<p class="empty">
		{readonly ? 'Nothing was added to this thread.' : 'Drop files, links or pages here, or use Add. Chats here answer from what you add.'}
	</p>
{:else if shown.length === 0}
	<p class="empty">Nothing in this thread matches “{query.trim()}”.</p>
{:else if view === 'sheets'}
	<ul class="sheets" data-rows aria-label="Folder">
		{#each shown as r (r.url)}
			{@const p = previews[r.url]}
			<li>
				<button
					type="button"
					class="cell"
					data-url={r.url}
					draggable="true"
					ondragstart={(e) => startRefDrag(e, r.url, r.title)}
					onclick={() => onOpen(r.url)}
					oncontextmenu={(e) => menu(r, e)}
				>
					<span class="sheet" aria-hidden="true">
						{#if r.kind === 'Chat' && p}
							{#if p.question}<span class="q">{p.question.slice(0, 120)}</span>{/if}
							<span class="x">{p.text.slice(0, 260)}</span>
						{:else if r.kind === 'Link'}
							<span class="dom">{host(r.url)}</span>
							{#if p?.title}<span class="h">{p.title}</span>{/if}
							{#if p?.text}<span class="x">{p.text.slice(0, 320)}</span>{/if}
						{:else if p?.text}
							<span class="h">{r.title}</span>
							<span class="x">{p.text.slice(0, 420)}</span>
						{:else}
							<span class="mark"><Icon icon={r.icon} width="26" /></span>
						{/if}
					</span>
					<span class="cap">{#each marked(r.title) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span>
					<span class="cap2">{r.kind} · {aside(r) ?? day(r.at)}</span>
				</button>
			</li>
		{/each}
	</ul>
{:else if view === 'beside'}
	<div class="beside">
		<ul class="rows narrow" data-rows aria-label="Folder">
			{#each shown as r (r.url)}
				<li>
					<button
						type="button"
						class="row"
						class:on={chosenRow?.url === r.url}
						data-url={r.url}
						draggable="true"
						ondragstart={(e) => startRefDrag(e, r.url, r.title)}
						onclick={() => (chosen = r.url)}
						ondblclick={() => onOpen(r.url)}
						oncontextmenu={(e) => menu(r, e)}
						onkeydown={(e) => rowKey(e, r, shown)}
					>
						<Icon icon={r.icon} width="16" />
						<span class="t">{#each marked(r.title) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span>
					</button>
				</li>
			{/each}
			<li class="hint">Return opens.</li>
		</ul>
		{#if chosenRow}
			{@const p = previews[chosenRow.url]}
			<article class="pane" aria-label={chosenRow.title}>
				<div class="by">
					<span>{chosenRow.kind} · {aside(chosenRow) ?? day(chosenRow.at)}</span>
					<span class="grow"></span>
					<TextAction inline onclick={() => onOpen(chosenRow.url)}>Open</TextAction>
				</div>
				<h3>{p?.title ?? chosenRow.title}</h3>
				{#if p?.question}<p class="asked">{p.question}</p>{/if}
				{#if p?.text}
					{#each p.text.split('\n').filter(Boolean).slice(0, 6) as para}
						<p>{para}</p>
					{/each}
				{:else}
					<p class="none">
						{chosenRow.status === 'pending' || chosenRow.status === 'extracting'
							? 'Your server is still reading this.'
							: 'Open it to see what is inside.'}
					</p>
				{/if}
			</article>
		{/if}
	</div>
{:else}
	<div data-rows>
		{#each groups as g (g.name)}
			{@const open = !!q || !folded.includes(g.name)}
			<button type="button" class="group" aria-expanded={open} onclick={() => toggleGroup(g.name)}>
				<Icon icon={open ? 'mynaui:chevron-down' : 'mynaui:chevron-right'} width="12" />
				{g.name}
			</button>
			{#if open}
				<ul class="rows" aria-label={g.name} ondragleave={() => (dropAt = null)}>
					{#each g.rows as r (r.url)}
						{@const where = whereOf(r)}
						<li
							class:drop-before={dragging && dropAt?.url === r.url && !dropAt.after}
							class:drop-after={dragging && dropAt?.url === r.url && dropAt.after}
							class:dragging={dragging === r.url}
						>
							<button
								type="button"
								class="row"
								data-url={r.url}
								draggable="true"
								ondragstart={(e) => onDragStart(e, r)}
								ondragend={endDrag}
								ondragover={(e) => onDragOver(e, r)}
								ondrop={onDrop}
								onclick={() => onOpen(r.url)}
								oncontextmenu={(e) => menu(r, e)}
								onkeydown={(e) => rowKey(e, r, g.rows)}
								aria-keyshortcuts={r.ordered && canOrder ? 'Alt+ArrowUp Alt+ArrowDown' : undefined}
							>
								<Icon icon={r.icon} width="16" />
								<span class="t"
									>{#each marked(r.title) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}{#if where?.snippet}<span class="sub"
											>{#each marked(where.snippet) as part}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span
										>{:else if aside(r)}<span class="sub">{aside(r)}</span>{/if}</span
								>
								<span class="m">{day(r.at)}</span>
							</button>
							{#if r.status === 'failed'}
								<span class="retry">Reading failed. <TextAction inline onclick={() => retry(r.url)}>Try again</TextAction></span>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		{/each}
	</div>
{/if}

{#if q}
	<button type="button" class="row everywhere" onclick={() => search.show(query.trim())}>
		<Icon icon="mynaui:search" width="16" />
		<span>Search everything for “{query.trim()}”</span>
	</button>
{/if}

<style>
	.bar {
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: 34px;
		margin-top: 32px;
	}
	.label {
		margin: 0;
		font-size: var(--text-small);
		font-weight: 400;
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.grow {
		flex: 1 1 auto;
	}
	.views {
		display: inline-flex;
		gap: 4px;
	}
	.view {
		display: grid;
		place-items: center;
		width: 28px;
		height: 26px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground-subtle);
		cursor: pointer;
	}
	.view:hover,
	.view:focus-visible {
		color: var(--color-foreground);
		background: var(--hover-bg);
	}
	.view.on {
		background: var(--active-bg);
		color: var(--color-foreground);
	}
	.add {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		height: 28px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.add:hover,
	.add:focus-visible {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	/* Find: a quiet field with no edge. */
	.find {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		width: 260px;
		max-width: 50%;
		height: 32px;
		padding: 0 12px;
		border-radius: var(--radius-md);
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
	}
	.find input {
		flex: 1 1 auto;
		min-width: 0;
		border: 0;
		background: transparent;
		outline: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.find input::placeholder {
		color: var(--color-foreground-subtle);
	}
	.esc {
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
		cursor: pointer;
	}
	.empty {
		margin: 8px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}

	/* The list: no lines between rows, air between kinds. */
	.group {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 28px;
		margin-top: 16px;
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.group:first-child {
		margin-top: 6px;
	}
	.group:hover,
	.group:focus-visible {
		color: var(--color-foreground);
	}
	.rows {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.rows li {
		position: relative;
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0 -12px;
	}
	.rows li.dragging {
		opacity: 0.4;
	}
	.rows li.drop-before::before,
	.rows li.drop-after::after {
		content: '';
		position: absolute;
		left: 12px;
		right: 12px;
		height: 2px;
		border-radius: var(--radius-full);
		background: var(--drop-line);
	}
	.rows li.drop-before::before {
		top: -1px;
	}
	.rows li.drop-after::after {
		bottom: -1px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		flex: 1 1 auto;
		min-width: 0;
		height: 36px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.row:hover,
	.row:focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.row.on {
		background: var(--active-bg);
	}
	.row :global(svg) {
		flex: none;
		color: var(--color-foreground-muted);
	}
	.t {
		flex: 1 1 auto;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.sub {
		margin-left: 8px;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.m {
		flex: none;
		min-width: 52px;
		text-align: right;
		font-size: var(--text-small);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-muted);
	}
	mark {
		background: transparent;
		color: var(--color-primary);
		text-decoration: underline;
		text-decoration-thickness: 1.5px;
		text-underline-offset: 3px;
	}
	.retry {
		flex: none;
		padding-right: 12px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.everywhere {
		width: calc(100% + 24px);
		margin: 8px -12px 0;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	/* Sheets: each thing as a small piece of paper with its own first words. */
	.sheets {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(132px, 1fr));
		gap: 16px 0;
		list-style: none;
		margin: 8px -12px 0;
		padding: 0;
	}
	.cell {
		display: flex;
		flex-direction: column;
		width: 100%;
		padding: 12px;
		border: 0;
		border-radius: var(--radius-lg);
		background: transparent;
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.cell:hover,
	.cell:focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.sheet {
		display: block;
		height: 172px;
		box-sizing: border-box;
		padding: 16px 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-sm);
		background: var(--color-page);
		overflow: hidden;
		font-family: var(--font-serif);
		color: var(--color-foreground);
	}
	/* design-ok: a sheet is a miniature of the thing, so its words are set far under the type scale on purpose. */
	.sheet .h {
		display: block;
		margin-bottom: 8px;
		font-size: 10.5px; /* design-ok: miniature */
		line-height: 13px;
	}
	.sheet .x {
		display: block;
		font-size: 6.5px; /* design-ok: miniature */
		line-height: 9.5px;
		color: var(--color-foreground-muted);
		white-space: pre-line;
	}
	.sheet .dom {
		display: block;
		margin-bottom: 8px;
		font-family: var(--font-sans);
		font-size: 6.5px; /* design-ok: miniature */
		color: var(--color-foreground-muted);
	}
	.sheet .q {
		display: block;
		width: fit-content;
		max-width: 86%;
		margin: 0 0 6px auto;
		padding: 4px 6px;
		border-radius: var(--radius-md);
		background: var(--fill-bg);
		font-family: var(--font-sans);
		font-size: 6.5px; /* design-ok: miniature */
		line-height: 9.5px;
	}
	.sheet .mark {
		display: grid;
		place-items: center;
		height: 100%;
		color: var(--color-foreground-subtle);
	}
	.cap {
		display: -webkit-box;
		margin-top: 12px;
		overflow: hidden;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		font-family: var(--font-serif);
		font-size: var(--text-body);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.cap2 {
		margin-top: 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}

	/* Beside: the list stays, the chosen thing is read next to it. */
	.beside {
		display: grid;
		grid-template-columns: minmax(200px, 300px) minmax(0, 1fr);
		gap: 0 28px;
		margin-top: 6px;
	}
	.rows.narrow li {
		margin: 0 0 0 -12px;
	}
	.hint {
		margin: 12px 0 0 12px !important;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	.pane {
		min-width: 0;
		padding: 4px 0 8px 28px;
		border-left: 1px solid var(--color-border);
	}
	.by {
		display: flex;
		align-items: baseline;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.pane h3 {
		margin: 12px 0 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-heading);
		line-height: 32px;
		color: var(--color-foreground);
	}
	.pane p {
		margin: 12px 0 0;
		max-width: 560px;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 28px;
		color: var(--color-foreground);
	}
	.pane .asked,
	.pane .none {
		color: var(--color-foreground-muted);
	}
	/* Narrow (a phone, or one side of a split): the preview goes under the
	   list, and rows take a thumb. */
	@container (max-width: 700px) {
		.beside {
			grid-template-columns: minmax(0, 1fr);
		}
		.pane {
			margin-top: 16px;
			padding: 16px 0 0;
			border-left: 0;
			border-top: 1px solid var(--color-border);
		}
		.row {
			height: 44px;
		}
		/* No Return key on a phone. */
		.hint {
			display: none;
		}
		.sheets {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.cell {
			transition: none;
		}
	}
</style>
