<script lang="ts">
	/**
	 * The Pages door: every page you have written, in one list you can
	 * search, group and sort.
	 *
	 * On the phone New page is one wide control pinned under the list, above
	 * the door bar, and the search field takes a line of its own with Group
	 * and Sort on the next.
	 */
	import type { Tab } from "$lib/tabs/types";
	import type { PageSummary } from "$lib/api/client";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { pagesStore } from "$lib/stores/pages.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { contextMenu } from "$lib/stores/contextMenu.svelte";
	import type { ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { getProjectMenuItems } from "$lib/utils/contextMenuItems";
	import { notifyTrashed, notifyTrashedAll, routeIfOpen, type TrashedOptions } from "$lib/utils/toasts";
	import { toast } from "svelte-sonner";
	import { Button, Page } from "$lib";
	import Icon from "$lib/components/Icon.svelte";
	import { onMount } from "svelte";
	import ListRow from "$lib/components/datagrid/ListRow.svelte";
	import { formatRelativeTimestamp } from "$lib/utils/dateUtils";
	import UniversalDataGrid, { type Column, type GroupInfo, type SortChoice } from "$lib/components/datagrid/UniversalDataGrid.svelte";

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	const NO_THREAD = "Not in a thread";

	let creating = $state(false);
	const phone = $derived(mobileLayout.isMobile);

	const loading = $derived(pagesStore.pagesLoading);
	const error = $derived(pagesStore.pagesError);

	onMount(async () => {
		await pagesStore.loadPages();
	});

	function isBlank(page: PageSummary): boolean {
		const title = page.title.trim();
		return !page.excerpt && (title === "" || title === "Untitled");
	}

	// Blank drafts stay out of the list. They are still in search and in
	// the tab they were opened in.
	const pages = $derived(pagesStore.pages.filter((p) => !isBlank(p)));

	/** A thread's id by its name, for the group header's link. */
	const threadIds = $derived.by(() => {
		const ids = new Map<string, string>();
		// A server older than this app sends no `threads`.
		for (const p of pages) for (const t of p.threads ?? []) ids.set(t.name, t.id);
		return ids;
	});

	/** An untitled page shows its first line as its name. */
	function displayTitle(page: PageSummary): string {
		const title = page.title.trim();
		if (title && title !== "Untitled") return title;
		return page.excerpt || "Untitled";
	}

	const byTime = (key: "updated_at" | "created_at") => (a: PageSummary, b: PageSummary) =>
		new Date(b[key]).getTime() - new Date(a[key]).getTime();

	// Groups come in order of appearance, so the order chosen here also orders
	// the threads and months.
	const sortChoices: SortChoice<PageSummary>[] = [
		{ id: "edited", label: "Last edited", compare: byTime("updated_at") },
		{ id: "created", label: "Created", compare: byTime("created_at") },
		{
			id: "title",
			label: "Title",
			compare: (a, b) => displayTitle(a).localeCompare(displayTitle(b), undefined, { sensitivity: "base" }),
		},
	];

	function startOfDay(d: Date): number {
		return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
	}

	function daysAgo(dateStr: string): number {
		return Math.round((startOfDay(new Date()) - startOfDay(new Date(dateStr))) / 86_400_000);
	}

	function dateGroup(dateStr: string): string {
		const date = new Date(dateStr);
		const days = daysAgo(dateStr);
		if (days <= 0) return "Today";
		if (days === 1) return "Yesterday";
		if (days < 7) return "Earlier this week";
		const sameYear = date.getFullYear() === new Date().getFullYear();
		return date.toLocaleDateString("en-US", { month: "long", year: sameYear ? undefined : "numeric" });
	}

	// Groups come in order of appearance, so the Sort menu orders them too:
	// with Last edited, the thread or month with the latest page comes first.
	const columns: Column<PageSummary>[] = [
		{ key: "title", label: "Title", getValue: displayTitle },
		{ key: "excerpt", label: "Text", hidden: true },
		{
			key: "threads",
			label: "Thread",
			hidden: true,
			groupable: true,
			groupSort: "appearance",
			groupFallback: NO_THREAD,
			getValue: (p) => (p.threads ?? []).map((t) => t.name).join(", "),
			groupValues: (p) => (p.threads ?? []).map((t) => t.name),
		},
		{
			key: "updated_at",
			label: "Date",
			hidden: true,
			groupable: true,
			groupSort: "appearance",
			getValue: (p) => dateGroup(p.updated_at),
		},
	];

	function lastWritten(group: GroupInfo<PageSummary>): string {
		const latest = group.items[0];
		if (!latest) return "";
		return daysAgo(latest.updated_at) <= 0 ? "Last written today" : `Last written ${formatRelativeTimestamp(latest.updated_at)}`;
	}

	function openPage(page: PageSummary) {
		pagesStore.markAsRecent(page.id);
		windowShellStore.openTabFromRoute(`/page/${page.id}`, {
			label: page.title,
			preferEmptyPane: true,
		});
	}

	function openThread(name: string, e: MouseEvent) {
		const id = threadIds.get(name);
		if (!id) return;
		windowShellStore.openTabFromRoute(`/thread/${id}`, {
			forceNew: e.metaKey || e.ctrlKey,
			label: name,
			preferEmptyPane: true,
		});
	}

	function handleContextMenu(page: PageSummary, e: MouseEvent) {
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{
				id: "open-new-tab",
				label: "Open in New Tab",
				icon: "mynaui:external-link",
				action: () => {
					windowShellStore.openTabFromRoute(`/page/${page.id}`, {
						forceNew: true,
						label: page.title,
						preferEmptyPane: true,
					});
				},
			},
			...getProjectMenuItems(`/page/${page.id}`),
			{
				id: "delete",
				label: "Delete",
				icon: "mynaui:trash",
				variant: "destructive",
				dividerBefore: true,
				// No confirm: the page goes to Recently deleted and the toast
				// carries the Undo.
				action: async () => {
					const reopen = routeIfOpen(`/page/${page.id}`);
					await pagesStore.removePage(page.id);
					notifyTrashed({ kind: "page", id: page.id, name: page.title, reopen });
				},
			},
		];
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	let deleting = $state(false);

	/** Delete the selected pages. They go to Recently deleted, and one toast's Undo brings them all back. */
	async function deleteSelected(selected: PageSummary[], clear: () => void) {
		if (deleting || !selected.length) return;
		deleting = true;
		const reopen = new Map(selected.map((p) => [p.id, routeIfOpen(`/page/${p.id}`)]));
		const results = await Promise.allSettled(selected.map((p) => pagesStore.removePage(p.id)));
		deleting = false;
		clear();
		const done: TrashedOptions[] = [];
		results.forEach((r, i) => {
			const p = selected[i];
			if (r.status === "fulfilled") done.push({ kind: "page", id: p.id, name: displayTitle(p), reopen: reopen.get(p.id) });
		});
		notifyTrashedAll(done);
		const failed = results.length - done.length;
		if (failed) {
			toast.error(failed === 1 ? "Your server couldn't delete one page" : `Your server couldn't delete ${failed} pages`, {
				description: "They're still in the list. Try again",
			});
		}
	}

	async function createNewPage() {
		if (creating) return;
		creating = true;
		try {
			const page = await pagesStore.createNewPage("Untitled");
			pagesStore.addPage({ ...page, excerpt: "", threads: [] });
			pagesStore.markAsRecent(page.id);
			windowShellStore.openTabFromRoute(`/page/${page.id}`, {
				label: page.title,
				preferEmptyPane: true,
			});
		} catch (err) {
			console.error("Failed to create page:", err);
		} finally {
			creating = false;
		}
	}
</script>

<!-- New page beside the title, where the page has one to sit beside. -->
{#snippet newPageButton()}
	<Button
		variant="secondary"
		icon="mynaui:plus"
		loading={creating}
		onclick={createNewPage}>New page</Button
	>
{/snippet}

<Page title="Pages" maxWidth="reading" actions={phone ? undefined : newPageButton}>
	<div class:phone-list={phone}>
		<UniversalDataGrid
			items={pages}
			{columns}
			entityType="pages-list"
			viewModes={["list"]}
			defaultViewMode="list"
			defaultGroupBy="threads"
			showCounts={false}
			{sortChoices}
			selectable
			pageSize={100000}
			{loading}
			{error}
			emptyIcon="mynaui:file-text"
			emptyMessage="Pages you write show up here. Start one with New page."
			loadingMessage="Loading pages…"
			searchPlaceholder="Search pages"
			onItemClick={openPage}
			onItemContextMenu={handleContextMenu}
			onRetry={() => pagesStore.loadPages()}
		>
			{#snippet groupHeader(group: GroupInfo<PageSummary>)}
				{#if threadIds.has(group.key)}
					<button type="button" class="group-name link" onclick={(e) => openThread(group.key, e)}>{group.key}</button>
					<span class="group-note">{lastWritten(group)}</span>
				{:else}
					<h2 class="group-name">{group.key}</h2>
				{/if}
			{/snippet}

			{#snippet bulkActions(selected: PageSummary[], clear: () => void)}
				<Button variant="secondary" icon="mynaui:trash" loading={deleting} onclick={() => deleteSelected(selected, clear)}>Delete</Button>
			{/snippet}

			<!-- One line a page: the title is what you scan for. -->
			{#snippet listRow(page: PageSummary)}
				<ListRow
					icon={page.icon || "mynaui:file-text"}
					title={displayTitle(page)}
					note={formatRelativeTimestamp(page.updated_at)}
				/>
			{/snippet}
		</UniversalDataGrid>
	</div>
</Page>

<!-- On the phone New page is pinned under the list. The tab's body is a
     column, so the list above gives up the room and its last row ends above
     the control. -->
{#if phone}
	<div class="new-dock">
		<button type="button" class="new-page" disabled={creating} aria-busy={creating} onclick={createNewPage}>
			<Icon icon={creating ? "mynaui:spinner" : "mynaui:plus"} width="18" class={creating ? "spin" : undefined} />
			New page
		</button>
	</div>
{/if}

<style>
	.group-name {
		margin: 0;
		padding: 0;
		border: 0;
		background: none;
		font-family: var(--font-serif);
		font-size: var(--md-h2-size);
		font-weight: 400;
		color: var(--color-foreground);
		text-align: left;
	}
	.group-name.link {
		/* Room for the focus tint, given back so the name stays aligned. */
		margin: 0 -0.375rem;
		padding: 0 0.375rem;
		border-radius: var(--radius-sm);
		cursor: pointer;
	}
	.group-name.link:hover {
		color: var(--color-foreground-muted);
	}
	/* No focus rings: keyboard focus takes the same tint as a focused row. */
	.group-name.link:focus-visible {
		background: color-mix(in srgb, var(--wash-ink) 4%, transparent);
	}
	.group-note {
		font-size: 0.8125rem;
		color: var(--color-foreground-muted);
	}

	/* On the phone the search field takes the first line and Group and Sort
	   share the next, so the row fits a 375px screen. */
	.phone-list :global(.datagrid-toolbar) {
		flex-wrap: wrap;
		gap: 8px;
	}
	.phone-list :global(.search-container) {
		flex: 1 0 100%;
		max-width: none;
	}
	.phone-list :global(.toolbar-meta) {
		flex-wrap: wrap;
	}

	/* The phone's New page control, under the list and above the door bar.
	   The view ends 8px above the bar already. With the keyboard up the bar
	   is gone and the view ends at the keys, so the dock keeps that 8px
	   itself, and the home indicator's room when no keyboard covers it. */
	.new-dock {
		position: relative;
		z-index: 1;
		flex: none;
		padding: 0 16px;
		padding-bottom: max(
			0px,
			8px + max(env(safe-area-inset-bottom) - var(--keyboard-inset, 0px), 0px) - var(--shell-dock-inset, 0px)
		);
		background: var(--color-page);
	}
	/* The list fades out as it reaches the control. */
	.new-dock::before {
		content: "";
		position: absolute;
		left: 0;
		right: 0;
		bottom: 100%;
		height: 24px;
		background: linear-gradient(to top, var(--color-page), transparent);
		pointer-events: none;
	}
	/* A bordered box like a field, with the words in quiet ink. */
	.new-page {
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
		height: 48px;
		padding: 0 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-page);
		font: inherit;
		font-size: var(--text-body);
		color: var(--color-foreground-muted);
		text-align: left;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.new-page:active {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	.new-page:disabled {
		cursor: default;
	}
	@media (prefers-reduced-motion: reduce) {
		.new-page {
			transition: none;
		}
	}
</style>
