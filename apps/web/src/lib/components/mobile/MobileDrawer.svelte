<script lang="ts">
	/**
	 * The phone's menu: your threads and chats, with search and settings.
	 *
	 * It lies under the view and shows when the view slides aside
	 * (MobileShell), so it is as wide as the window less the sliver of the
	 * view that stays showing. The mark and Virtues sit small at the top with
	 * Settings and New chat. The list is every active thread in your order,
	 * as the sidebar lists them, then the chats outside any thread. The
	 * thread you are in shows its latest chats along a tree line; any other
	 * thread's chats are on its page. The foot, where the thumb is, holds
	 * search and the + for making something new (DrawerAdd).
	 *
	 * The places (Inbox, Pages, Wiki) are on the door bar, so the menu has
	 * none.
	 *
	 * Position, the slide and the gesture all belong to MobileShell; this
	 * component only renders content (the shell moves it for parallax).
	 */


	import { threadState } from "$lib/api/client";
	import { untitled } from "$lib/refs/identity.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { chatSessions } from "$lib/stores/chatSessions.svelte";
	import { chatActivity } from "$lib/stores/chatActivity.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import ProjectGlyph from "$lib/components/ProjectGlyph.svelte";
	import { search } from "$lib/stores/search.svelte";
	import { tick } from "svelte";
	import DrawerAdd from "./DrawerAdd.svelte";

	// Refresh the list whenever the drawer opens: it is the moment the user is
	// looking at it, the GET is small, and a stale list here reads as lost
	// conversations. The layout's boot-time load covers first paint.
	$effect(() => {
		if (mobileLayout.drawerOpen) {
			void chatSessions.refresh();
			void projectStore.load();
		}
	});

	const activeRoute = $derived(windowShellStore.activeTab?.route ?? "");

	// On open, the row you came from scrolls into view, so a chat from last
	// week is not hidden below the fold.
	let body: HTMLElement | null = $state(null);
	$effect(() => {
		if (!mobileLayout.drawerOpen || !body) return;
		void tick().then(() => {
			const row = body?.querySelector<HTMLElement>('[aria-current="page"]');
			row?.scrollIntoView({ block: "center" });
		});
	});


	function go(route: string, label: string) {
		windowShellStore.openTabFromRoute(route, { label });
		mobileLayout.closeDrawer();
	}

	function openSearch() {
		mobileLayout.closeDrawer();
		search.show();
	}


	/**
	 * A server timestamp as a Date. The parse is Safari-proof: WebKit returns
	 * NaN for the Postgres-style shapes Chromium accepts ("2026-08-27
	 * 18:22:33", a bare "+00" offset, no timezone at all). Space becomes T,
	 * "+00" becomes "+00:00", and a timestamp with no zone is declared UTC,
	 * which is what the server writes.
	 */
	function parseTs(iso: string): Date | null {
		let s = iso || "";
		if (!s.includes("T")) s = s.replace(" ", "T");
		if (/[+-]\d\d$/.test(s)) s += ":00";
		else if (!/([zZ]|[+-]\d\d:\d\d)$/.test(s)) s += "Z";
		const d = new Date(s);
		return Number.isNaN(d.getTime()) ? null : d;
	}

	/** The day a chat was last used, said the way a person would. */
	function dayLabel(iso: string): string {
		const d = parseTs(iso);
		if (!d) return "Earlier";
		const midnight = new Date();
		midnight.setHours(0, 0, 0, 0);
		const day = 24 * 60 * 60 * 1000;
		const t = d.getTime();
		if (t >= midnight.getTime()) return "Today";
		if (t >= midnight.getTime() - day) return "Yesterday";
		// The short weekday: the label shares the row with the chat's title.
		if (t >= midnight.getTime() - 6 * day) return d.toLocaleDateString(undefined, { weekday: "short" });
		return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
	}

	const THREAD_CHATS = 3;
	const OTHER_CAP = 8;
	const activeChatId = $derived(activeRoute.startsWith("/chat/") ? activeRoute.slice("/chat/".length) : null);
	const activeThreadId = $derived(
		activeRoute.startsWith("/thread/")
			? activeRoute.slice("/thread/".length)
			: (chatSessions.sessions.find((s) => s.conversation_id === activeChatId)?.thread_id ?? null),
	);
	// Every active thread in your order, the list the sidebar shows; All
	// threads holds the rest (background and ended).
	const threads = $derived(projectStore.projects.filter((p) => threadState(p) === "active"));
	const otherChats = $derived(chatSessions.sessions.filter((s) => !s.thread_id).slice(0, OTHER_CAP));
	function chatsIn(threadId: string) {
		return chatSessions.sessions.filter((s) => s.thread_id === threadId).slice(0, THREAD_CHATS);
	}

	function newChat() {
		go("/chat", "Chat");
	}
</script>

<nav class="drawer" aria-label="Threads and chats">
	<header class="mast">
		<span class="mark-word">
			<svg viewBox="0 0 12 10.5" width="13" height="11" fill="currentColor" aria-hidden="true">
				<circle cx="6" cy="2.4" r="1.5" />
				<circle cx="2.6" cy="8.1" r="1.5" />
				<circle cx="9.4" cy="8.1" r="1.5" />
			</svg>
			Virtues
		</span>
		<button class="square" onclick={() => go("/virtues/devices/this", "Settings")} aria-label="Settings">
			<AtlasIcon name="settings" size={20} bare />
		</button>
		<button class="square" onclick={newChat} aria-label="New chat">
			<AtlasIcon name="new-chat" size={20} bare />
		</button>
	</header>

	<div class="body" bind:this={body}>
		<div class="section">
			<span>Threads</span>
			<button class="more" onclick={() => go("/threads", "Threads")}>
				All threads<Icon icon="mynaui:chevron-right" width={12} />
			</button>
		</div>
		{#each threads as t (t.id)}
			{@const route = `/thread/${t.id}`}
			<button
				class="row"
				class:active={activeRoute === route}
				aria-current={activeRoute === route ? "page" : undefined}
				onclick={() => go(route, t.name)}
			>
				<span class="mark"><ProjectGlyph project={t} size={16} /></span>
				<span class="text">{t.name}</span>
			</button>
			{#if t.id === activeThreadId}
				<!-- The thread you are in shows its chats along a tree line. -->
				<div class="branch">
					{#each chatsIn(t.id) as s (s.conversation_id)}
						{@const chatRoute = `/chat/${s.conversation_id}`}
						<button
							class="row nested"
							class:active={activeRoute === chatRoute}
							aria-current={activeRoute === chatRoute ? "page" : undefined}
							onclick={() => go(chatRoute, s.title || "Chat")}
						>
							<span class="text">{s.title || untitled("chat")}</span>
							{@render state(s.conversation_id)}
						</button>
					{:else}
						<div class="empty">No chats in this thread yet.</div>
					{/each}
				</div>
			{/if}
		{/each}

		<div class="section">
			<span>Chats</span>
			<button class="more" onclick={() => go("/chat-history", "All Chats")}>
				All chats<Icon icon="mynaui:chevron-right" width={12} />
			</button>
		</div>
		{#each otherChats as s (s.conversation_id)}
			{@const route = `/chat/${s.conversation_id}`}
			<button
				class="row"
				class:active={activeRoute === route}
				aria-current={activeRoute === route ? "page" : undefined}
				onclick={() => go(route, s.title || "Chat")}
			>
				<!-- An empty mark, so a chat's title starts where a thread's name does. -->
				<span class="mark"></span>
				<span class="text">{s.title || untitled("chat")}</span>
				<span class="when">{dayLabel(s.last_message_at || s.first_message_at)}</span>
				{@render state(s.conversation_id)}
			</button>
		{:else}
			<div class="empty">Chats you start outside a thread collect here.</div>
		{/each}
	</div>

	<footer class="dock">
		<!-- Looks like a field; opens the app's search, which searches chats,
		     threads, pages and your records. One word, because the + beside
		     it leaves no room for a list of what it searches. -->
		<button class="find" onclick={openSearch} aria-label="Search chats, threads and pages">
			<AtlasIcon name="search" size={18} bare />
			<span>Search</span>
		</button>
		<DrawerAdd />
	</footer>
</nav>

<!-- What a chat's row ends with: a spinner while a reply is being written, a
     dot when one is waiting unread. The slot is kept either way, so the days
     line up down the list. -->
{#snippet state(id: string)}
	<span class="state">
		{#if chatActivity.running(id)}
			<Icon icon="mynaui:spinner" width="14" class="spin state-mark" />
		{:else if chatActivity.unread(id)}
			<span class="row-unread" role="img" aria-label="New reply"></span>
		{/if}
	</span>
{/snippet}

<style>
	.drawer {
		display: flex;
		flex-direction: column;
		height: 100%;
		/* The desk, like the plane the sheet lies on (MobileShell). */
		background-color: var(--desk);
		color: var(--color-foreground);
	}

	.mast {
		flex: none;
		display: flex;
		align-items: center;
		height: 48px;
		margin: 8px 12px 0;
	}
	.mark-word {
		flex: 1;
		display: flex;
		align-items: center;
		gap: 8px;
		padding-left: 4px;
		font-family: var(--font-serif);
		font-size: 1.25rem;
	}

	.square {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 44px;
		height: 44px;
		margin: 2px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		color: var(--color-foreground);
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}

	.find {
		display: flex;
		align-items: center;
		gap: 12px;
		flex: 1;
		min-width: 0;
		height: 48px;
		padding: 0 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		color: var(--color-foreground-muted);
		font: inherit;
		font-size: 1rem;
		text-align: left;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}

	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		/* Clears the fade above the foot, so the last row can be reached. */
		padding: 4px 12px 32px;
	}

	.section {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 12px 8px 4px;
		font-size: 0.75rem;
		color: var(--color-foreground-muted);
	}
	.more {
		display: flex;
		align-items: center;
		gap: 2px;
		min-height: 32px;
		border: 0;
		background: transparent;
		color: var(--color-foreground);
		font: inherit;
		font-size: 0.75rem;
		cursor: pointer;
	}

	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-height: 44px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-lg);
		background: transparent;
		color: var(--color-foreground);
		font: inherit;
		font-size: 1rem;
		text-align: left;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}
	.row.active {
		background: color-mix(in srgb, var(--wash-ink) 6%, transparent);
	}

	/* The tree line starts under the thread's icon. */
	.branch {
		margin: 0 0 4px 16px;
		padding-left: 12px;
		border-left: 1px solid var(--color-border);
	}
	.row.nested {
		min-height: 40px;
		font-size: 0.9375rem;
		color: var(--color-foreground-muted);
	}
	.row.nested.active {
		color: var(--color-foreground);
	}

	.mark {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 16px;
	}
	.text {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.empty {
		padding: 8px;
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}
	/* The day a chat was last used, quiet at the end of its row. */
	.when {
		flex: none;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	/* The slot for a row's spinner or unread dot. */
	.state {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 8px;
		margin-left: -4px;
	}
	.nested .state {
		margin-left: 0;
	}
	.row-unread {
		width: 8px;
		height: 8px;
		border-radius: var(--radius-full);
		background: var(--color-primary);
	}
	.row :global(.state-mark) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	/* The list fades out above the dock. */
	.dock {
		position: relative;
		flex: none;
		display: flex;
		gap: 8px;
		padding: 8px 16px calc(16px + env(safe-area-inset-bottom));
		background: var(--desk);
	}
	.dock::before {
		content: "";
		position: absolute;
		left: 0;
		right: 0;
		bottom: 100%;
		height: 24px;
		background: linear-gradient(transparent, var(--desk));
		pointer-events: none;
	}
	/* The press: a quick shrink under the finger and a spring back. */
	.row,
	.square,
	.find {
		transition:
			transform 0.32s cubic-bezier(0.34, 1.56, 0.64, 1),
			background-color 0.2s ease-out;
	}
	.square:active {
		transform: scale(0.94);
		transition-duration: 0.08s;
	}
	.row:active,
	.find:active {
		transform: scale(0.98);
		background: color-mix(in srgb, var(--wash-ink) 6%, transparent);
		transition-duration: 0.08s;
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.square,
		.find {
			transition: none;
		}
		.row:active,
		.find:active,
		.square:active {
			transform: none;
		}
	}
</style>
