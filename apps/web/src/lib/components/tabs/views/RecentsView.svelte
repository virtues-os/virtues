<script lang="ts">
	/**
	 * Recents: your chats and pages, newest first, in one list you can
	 * search. The sidebar's Recents row opens it. The sidebar lists only as
	 * many as fit, and leaves out pins and chats filed in a project; this
	 * page lists those too.
	 *
	 * TODO(2026-12-02): the server sends the newest 25 chats and 50 pages
	 * (`GET /chats`, `GET /pages` with no limit). Page through both so this
	 * page reaches older ones.
	 *
	 * A chat is as recent as its last message and a page as its last edit.
	 */
	import { untitled } from "$lib/refs/identity.svelte";
	import type { Tab } from "$lib/tabs/types";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { Page } from "$lib";
	import UniversalDataGrid, { type Column } from "$lib/components/datagrid/UniversalDataGrid.svelte";
	import { onMount } from "svelte";
	import { formatRelativeTimestamp } from "$lib/utils/dateUtils";
	import { listChats } from "$lib/api/client";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { pagesStore } from "$lib/stores/pages.svelte";

	let { tab: _tab, active: _active }: { tab: Tab; active: boolean } = $props();

	interface Session {
		conversation_id: string;
		title: string | null;
		first_message_at: string;
		last_message_at: string | null;
	}

	interface Item {
		/** The thing's route, which is unique across chats and pages. */
		id: string;
		title: string;
		kind: "Chat" | "Page";
		updated_at: string;
	}

	let sessions = $state<Session[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);

	onMount(() => void load());

	async function load() {
		loading = true;
		error = null;
		try {
			const [chats] = await Promise.all([listChats<{ conversations?: Session[] }>(), pagesStore.loadPages()]);
			sessions = chats.conversations || [];
		} catch (e) {
			error = e instanceof Error ? e.message : "Your recents did not load. Try again.";
		} finally {
			loading = false;
		}
	}

	const items = $derived<Item[]>(
		[
			...sessions.map(
				(s): Item => ({
					id: `/chat/${s.conversation_id}`,
					title: s.title?.trim() || untitled("chat"),
					kind: "Chat",
					updated_at: s.last_message_at || s.first_message_at,
				}),
			),
			...pagesStore.pages.map(
				(p): Item => ({
					id: `/page/${p.id}`,
					title: p.title?.trim() || untitled("page"),
					kind: "Page",
					updated_at: p.updated_at,
				}),
			),
		].sort((a, b) => b.updated_at.localeCompare(a.updated_at)),
	);

	const columns: Column<Item>[] = [
		{ key: "title", label: "Title", icon: "mynaui:text-align-left", width: "60%", minWidth: "200px" },
		{ key: "kind", label: "Kind", icon: "mynaui:tag", width: "14%", minWidth: "80px", hideOnMobile: true },
		{ key: "updated_at", label: "Updated", icon: "mynaui:clock-circle", width: "26%", minWidth: "140px", format: "relative-date", hideOnMobile: true },
	];

	function open(item: Item) {
		windowShellStore.openTabFromRoute(item.id, { label: item.title });
	}
</script>

<Page title="Recents" maxWidth="full">
	<UniversalDataGrid
		{items}
		{columns}
		entityType="recents"
		{loading}
		{error}
		emptyIcon="mynaui:clock-circle"
		emptyMessage="Nothing yet. Chats and pages you make show here."
		loadingMessage="Loading your recents..."
		searchPlaceholder="Search recents..."
		mobileViewMode="table"
		onItemClick={open}
		rowHref={(i) => i.id}
		onRetry={load}
	>
		{#snippet tableRow(item: Item)}
			<td class="col-title">
				<span class="title-text">{item.title}</span>
				{#if mobileLayout.isMobile}
					<span class="quiet row-when">{item.kind}, {formatRelativeTimestamp(item.updated_at)}</span>
				{/if}
			</td>
			<td class="col-kind hide-mobile"><span class="quiet">{item.kind}</span></td>
			<td class="col-updated hide-mobile"><span class="quiet">{formatRelativeTimestamp(item.updated_at)}</span></td>
		{/snippet}

		{#snippet card(item: Item)}
			<div class="card-content">
				<span class="title-text">{item.title}</span>
				<span class="quiet">{item.kind}, {formatRelativeTimestamp(item.updated_at)}</span>
			</div>
		{/snippet}
	</UniversalDataGrid>
</Page>

<style>
	.title-text {
		font-weight: 500;
		color: var(--color-foreground);
	}

	.quiet {
		color: var(--color-foreground-muted);
		font-size: 0.8125rem;
	}

	.row-when {
		display: block;
		margin-top: 2px;
	}

	.card-content {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.5rem;
		text-align: center;
	}

	.col-title {
		width: 60%;
		min-width: 200px;
		padding: 0.625rem 0.75rem;
		padding-left: 0;
	}

	.col-kind {
		width: 14%;
		min-width: 80px;
		padding: 0.625rem 0.75rem;
	}

	.col-updated {
		width: 26%;
		min-width: 140px;
		padding: 0.625rem 0.75rem;
		padding-right: 0;
	}

	@media (max-width: 768px) {
		.hide-mobile {
			display: none;
		}

		.col-title {
			width: 100%;
			padding: 0.5rem 0;
		}

		.title-text {
			font-size: 1rem;
			font-weight: 400;
		}
	}
</style>
