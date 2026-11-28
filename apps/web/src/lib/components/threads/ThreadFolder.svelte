<script lang="ts">
	/**
	 * A thread's Folder: everything in it except its tasks. Files, links,
	 * pages, chats, events and messages, in one list.
	 *
	 * The Folder keeps your order and never says so: a new item arrives at
	 * the top, and a row you drag (or move with Alt+Up and Alt+Down) stays
	 * where you put it. The order is `app_thread_items.sort_order`, shown
	 * highest first. Every chat filed in a thread has a row there; one that
	 * somehow has none is listed after the rest so nothing goes missing.
	 *
	 * A row can also be dragged out, onto a thread in the sidebar or into a
	 * page, like any other row. Its menu opens it, marks a page as your draft
	 * or a source, files it in another thread, or takes it out of this one.
	 */
	import type { ProjectDetail, ProjectItemRole } from '$lib/api/client';
	import { reextractDriveFile } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import { IconButton, TextAction } from '$lib';
	import { projectStore } from '$lib/stores/project.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { getProjectMenuItems } from '$lib/utils/contextMenuItems';
	import { memberIcon, memberName, removeFromProject, startRefDrag } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';

	let {
		thread,
		readonly = false,
		onOpen,
		onAdd,
		onUpload,
		onReorderDrag,
	}: {
		thread: ProjectDetail;
		readonly?: boolean;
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
		/** `YYYY-MM-DD`-able time the row is dated by. */
		at: string;
		role?: string;
		status?: string;
		/** Has a row in `app_thread_items`, so it takes part in the order. */
		ordered: boolean;
	}

	/** What a member is, from its route, in a word. */
	function kindOf(url: string): string {
		if (url.startsWith('/chat/')) return 'Chat';
		if (url.startsWith('/record/calendar_event/')) return 'Event';
		if (url.startsWith('/record/communication_message/') || url.startsWith('/record/communication_email/')) return 'Message';
		if (url.startsWith('/record/')) return 'Record';
		if (/^https?:\/\//.test(url)) return 'Link';
		const kinds: Record<string, string> = { page: 'Page', drive: 'File', person: 'Person', place: 'Place', org: 'Organization', thing: 'Thing', day: 'Day' };
		return kinds[url.split('/')[1] ?? ''] ?? 'Added';
	}

	let statusOverride = $state<Record<string, string>>({});

	const rows = $derived.by<Row[]>(() => {
		const chats = new Map((thread.chats ?? []).map((c) => [`/chat/${c.id}`, c]));
		const ordered = [...thread.items]
			.sort((a, b) => b.sort_order - a.sort_order || b.added_at.localeCompare(a.added_at))
			.map((i): Row => {
				const chat = chats.get(i.url);
				return {
					url: i.url,
					title: chat ? chat.title || 'Untitled chat' : memberName(i),
					kind: kindOf(i.url),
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
				at: c.created_at ?? c.last_message_at,
				ordered: false,
			}));
		return [...ordered, ...loose];
	});

	/** The row's second words: its kind, a draft or reading note, and its date. */
	function meta(r: Row): string {
		const parts = [r.kind];
		if (r.role === 'manuscript') parts.push('Your draft');
		if (r.status === 'pending' || r.status === 'extracting') parts.push('Reading…');
		if (r.status === 'no_text') parts.push('No text layer');
		if (r.status !== 'pending' && r.status !== 'extracting') parts.push(day(r.at));
		return parts.join(' · ');
	}

	function day(iso: string): string {
		const d = new Date(iso);
		const sameYear = d.getFullYear() === new Date().getFullYear();
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: sameYear ? undefined : 'numeric' });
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

	// ── your order ─────────────────────────────────────────────────────────
	let dragging = $state<string | null>(null);
	/** Where a dragged row would land: before the row at this index. */
	let dropAt = $state<number | null>(null);

	/** Saves an order given highest first, as the Folder shows it. */
	async function saveOrder(urls: string[]) {
		try {
			await projectStore.reorderItems(thread.id, [...urls].reverse());
		} catch (e) {
			console.error('[ThreadFolder] reorder failed:', e);
			toast.error("Your server couldn't keep that order", { description: 'Try moving it again' });
		}
	}

	function move(from: number, to: number) {
		const urls = rows.filter((r) => r.ordered).map((r) => r.url);
		if (from < 0 || from >= urls.length) return;
		const [url] = urls.splice(from, 1);
		urls.splice(Math.max(0, Math.min(to, urls.length)), 0, url);
		void saveOrder(urls);
	}

	function onDragStart(e: DragEvent, r: Row) {
		startRefDrag(e, r.url, r.title);
		if (r.ordered && !readonly) {
			dragging = r.url;
			onReorderDrag?.(true);
		}
	}

	function endDrag() {
		dragging = null;
		dropAt = null;
		onReorderDrag?.(false);
	}

	function onDragOver(e: DragEvent, index: number) {
		if (!dragging) return;
		e.preventDefault();
		e.stopPropagation();
		if (e.dataTransfer) e.dataTransfer.dropEffect = 'link';
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		dropAt = e.clientY < box.top + box.height / 2 ? index : index + 1;
	}

	function onDrop(e: DragEvent) {
		if (!dragging || dropAt === null) return;
		e.preventDefault();
		e.stopPropagation();
		const from = rows.findIndex((r) => r.url === dragging);
		const to = dropAt > from ? dropAt - 1 : dropAt;
		if (to !== from) move(from, to);
		endDrag();
	}

	function onKey(e: KeyboardEvent, index: number, r: Row) {
		if (e.key === 'Enter') {
			e.preventDefault();
			onOpen(r.url);
		} else if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown') && r.ordered && !readonly) {
			e.preventDefault();
			move(index, index + (e.key === 'ArrowUp' ? -1 : 1));
		}
	}

	let fileInput: HTMLInputElement | undefined = $state();
</script>

<div class="bar">
	{#if !readonly}
		<IconButton icon="mynaui:upload" label="Upload files" size="nested" onclick={() => fileInput?.click()} />
		<IconButton icon="mynaui:plus" label="Add to folder" size="nested" onclick={(e: MouseEvent) => onAdd(e)} />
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
		{readonly ? 'Nothing was added to this thread.' : 'Drop files, links or pages here, or use + to add them. Chats here answer from what you add.'}
	</p>
{:else}
	<ul class="rows" aria-label="Folder" ondragleave={() => (dropAt = null)}>
		{#each rows as r, i (r.url)}
			<li
				class="row"
				class:drop-before={dragging && dropAt === i}
				class:drop-after={dragging && dropAt === rows.length && i === rows.length - 1}
				class:dragging={dragging === r.url}
				draggable="true"
				ondragstart={(e) => onDragStart(e, r)}
				ondragend={endDrag}
				ondragover={(e) => onDragOver(e, i)}
				ondrop={onDrop}
			>
				<button
					type="button"
					class="open"
					onclick={() => onOpen(r.url)}
					oncontextmenu={(e) => menu(r, e)}
					onkeydown={(e) => onKey(e, i, r)}
					aria-keyshortcuts={r.ordered && !readonly ? 'Alt+ArrowUp Alt+ArrowDown' : undefined}
				>
					<Icon icon={r.url.startsWith('/chat/') ? 'atlas:chats' : memberIcon(r.url)} width="16" />
					<span class="t">{r.title}</span>
					<span class="d">{meta(r)}</span>
				</button>
				{#if r.status === 'failed'}
					<span class="retry">Reading failed. <TextAction inline onclick={() => retry(r.url)}>Try again</TextAction></span>
				{/if}
			</li>
		{/each}
	</ul>
{/if}

<style>
	.bar {
		display: flex;
		justify-content: flex-end;
		gap: 2px;
		margin-top: 12px;
		min-height: 28px;
	}
	.empty {
		margin: 8px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.rows {
		list-style: none;
		margin: 4px 0 0;
		padding: 0;
	}
	.row {
		position: relative;
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0 -10px;
	}
	.row.dragging {
		opacity: 0.5;
	}
	/* Where a dragged row would land. */
	.row.drop-before::before,
	.row.drop-after::after {
		content: '';
		position: absolute;
		left: 10px;
		right: 10px;
		height: 2px;
		border-radius: var(--radius-full);
		background: var(--drop-line);
	}
	.row.drop-before::before {
		top: -1px;
	}
	.row.drop-after::after {
		bottom: -1px;
	}
	.open {
		display: flex;
		align-items: center;
		gap: 12px;
		flex: 1 1 auto;
		min-width: 0;
		height: 40px;
		padding: 0 10px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.open:hover,
	.open:focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.open :global(svg) {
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
	.d {
		flex: none;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.retry {
		flex: none;
		padding-right: 10px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	/* A thumb's target on a narrow screen. */
	@container (max-width: 560px) {
		.open {
			height: 44px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.open {
			transition: none;
		}
	}
</style>
