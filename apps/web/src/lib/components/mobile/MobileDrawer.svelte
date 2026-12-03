<script lang="ts">
	/**
	 * The phone's menu: your projects and chats, with search and settings.
	 *
	 * It lies under the view and shows when the view slides aside
	 * (MobileShell), so it is as wide as the window less the sliver of the
	 * view that stays showing. The mark and Virtues sit small at the top with
	 * Settings and New chat. The list is every active project in your order,
	 * as the sidebar lists them, then the chats outside any project. The
	 * project you are in shows its latest chats along a tree line; any other
	 * project's chats are on its page. The foot, where the thumb is, holds
	 * search and the + for making something new (DrawerAdd).
	 *
	 * Search happens here, in place (`mobileLayout.searchOpen`). The shell
	 * gives the menu the whole width, the foot becomes the field with Cancel
	 * beside it, and it rides above the keyboard because the shell's box
	 * shrinks with it. Before you type, the menu's own list stays, faded, and
	 * a tap on it goes back to the menu. Once you type, the app's results
	 * (SearchList) take its place, and the keyboard's Go opens the first.
	 *
	 * The places (Inbox, Pages, Wiki) are on the door bar, so the menu has
	 * none.
	 *
	 * Position, the slide and the gesture all belong to MobileShell; this
	 * component only renders content (the shell moves it for parallax).
	 */


	import { projectState } from "$lib/api/client";
	import { untitled } from "$lib/refs/identity.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { chatSessions } from "$lib/stores/chatSessions.svelte";
	import { chatActivity } from "$lib/stores/chatActivity.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import ProjectGlyph from "$lib/components/ProjectGlyph.svelte";
	import type SearchList from "$lib/components/search/SearchList.svelte";
	import { tick, untrack } from "svelte";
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

	// ── Search, in the menu's place ──
	const searching = $derived(mobileLayout.searchOpen);
	let query = $state("");
	let results = $state<SearchList | null>(null);
	// The results list loads when search first opens, so the menu does not
	// carry it into the app's first paint. It is there before you can type.
	let searchList = $state<Promise<typeof import("$lib/components/search/SearchList.svelte")> | null>(null);
	$effect(() => {
		if (searching && !searchList) searchList = import("$lib/components/search/SearchList.svelte");
	});
	const typed = $derived(query.trim().length > 0);
	// Each search starts empty.
	$effect(() => {
		if (!searching) query = "";
	});

	/** A result was opened, or search was dismissed from the keyboard: the view comes back. */
	function searchDone() {
		mobileLayout.closeDrawer();
	}

	// A result with a preview opens through the search card's hand-off
	// ($lib/search/handoff), which does not call `onClose`. So the menu also
	// shuts when the open view changes during a search.
	let routeSeen = "";
	$effect(() => {
		const route = activeRoute;
		if (route === routeSeen) return;
		routeSeen = route;
		if (untrack(() => mobileLayout.searchOpen)) mobileLayout.closeDrawer();
	});

	function focusField(node: HTMLInputElement) {
		node.focus();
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

	const PROJECT_CHATS = 3;
	const OTHER_CAP = 8;
	const activeChatId = $derived(activeRoute.startsWith("/chat/") ? activeRoute.slice("/chat/".length) : null);
	const activeProjectId = $derived(
		activeRoute.startsWith("/project/")
			? activeRoute.slice("/project/".length)
			: (chatSessions.sessions.find((s) => s.conversation_id === activeChatId)?.project_id ?? null),
	);
	// Every active project in your order, the list the sidebar shows; All
	// projects holds the rest (background and ended).
	const projects = $derived(projectStore.projects.filter((p) => projectState(p) === "active"));
	const otherChats = $derived(chatSessions.sessions.filter((s) => !s.project_id).slice(0, OTHER_CAP));
	function chatsIn(projectId: string) {
		return chatSessions.sessions.filter((s) => s.project_id === projectId).slice(0, PROJECT_CHATS);
	}

	function newChat() {
		go("/chat", "Chat");
	}
</script>

<nav class="drawer" aria-label="Projects and chats">
	{#if !searching}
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
	{/if}

	{#if searching && typed}
		<div class="results" data-search>
			{#await searchList then loaded}
				{#if loaded}
					<loaded.default bind:this={results} bind:query here={activeRoute || null} onClose={searchDone} />
				{/if}
			{/await}
		</div>
	{:else}
	<div class="list" class:faded={searching}>
	<div class="body" bind:this={body} inert={searching}>
		<div class="section">
			<span>Projects</span>
			<button class="more" onclick={() => go("/projects", "Projects")}>
				All projects<Icon icon="mynaui:chevron-right" width={12} />
			</button>
		</div>
		{#each projects as t (t.id)}
			{@const route = `/project/${t.id}`}
			<button
				class="row"
				class:active={activeRoute === route}
				aria-current={activeRoute === route ? "page" : undefined}
				onclick={() => go(route, t.name)}
			>
				<span class="mark"><ProjectGlyph project={t} size={16} /></span>
				<span class="text">{t.name}</span>
			</button>
			{#if t.id === activeProjectId}
				<!-- The project you are in shows its chats along a tree line. -->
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
						<div class="empty">No chats in this project yet.</div>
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
				<!-- An empty mark, so a chat's title starts where a project's name does. -->
				<span class="mark"></span>
				<span class="text">{s.title || untitled("chat")}</span>
				<span class="when">{dayLabel(s.last_message_at || s.first_message_at)}</span>
				{@render state(s.conversation_id)}
			</button>
		{:else}
			<div class="empty">Chats you start outside a project collect here.</div>
		{/each}
	</div>
	{#if searching}
		<!-- The faded list is not for tapping row by row: one tap on it goes
		     back to the menu. -->
		<button class="veil" onclick={() => mobileLayout.closeSearch()} aria-label="Back to the menu"></button>
	{/if}
	</div>
	{/if}

	<footer class="dock" class:over-results={searching && typed}>
		{#if searching}
			<label class="find typing">
				<AtlasIcon name="search" size={18} bare />
				<input
					bind:value={query}
					onkeydown={(e) => results?.keydown(e)}
					placeholder="Search or ask"
					aria-label="Search or ask"
					enterkeyhint="go"
					autocomplete="off"
					autocorrect="off"
					autocapitalize="off"
					spellcheck="false"
					use:focusField
				/>
				{#if query}
					<button class="clear" onclick={() => (query = "")} aria-label="Clear">
						<Icon icon="mynaui:x" width={16} />
					</button>
				{/if}
			</label>
			<button class="cancel" onclick={() => mobileLayout.closeSearch()}>Cancel</button>
		{:else}
			<!-- Looks like a field, and says what the field will say; a tap
			     turns the menu into search. -->
			<button class="find" onclick={() => mobileLayout.openSearch()}>
				<AtlasIcon name="search" size={18} bare />
				<span>Search or ask</span>
			</button>
			<DrawerAdd />
		{/if}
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

	/* The menu's list, and what covers it while search waits for a first letter. */
	.list {
		position: relative;
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.list.faded .body {
		opacity: 0.32;
		/* Under the top bar's height, where the masthead was. */
		padding-top: 56px;
	}
	.veil {
		position: absolute;
		inset: 0;
		border: 0;
		background: transparent;
		-webkit-tap-highlight-color: transparent;
	}
	.results {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding-top: 8px;
	}
	/* The search card's list, at the menu's row size and without the rule
	   that separates it from the card's field. */
	.results :global(.list) {
		border-top: 0;
	}
	.results :global(.row) {
		min-height: 44px;
		font-size: 1rem;
	}

	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		transition: opacity 0.2s ease-out;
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

	/* The tree line starts under the project's icon. */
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
	/* With the keyboard up the home-indicator gap is not needed. */
	.dock:has(.typing) {
		padding-bottom: calc(8px + max(env(safe-area-inset-bottom) - var(--keyboard-inset, 0px), 0px));
	}
	.find.typing {
		cursor: text;
	}
	.find.typing input {
		flex: 1;
		min-width: 0;
		border: 0;
		background: transparent;
		color: var(--color-foreground);
		font: inherit;
		/* 16px keeps iOS from zooming the page when the field takes focus. */
		font-size: 1rem;
		outline: none;
	}
	.find.typing input::placeholder {
		color: var(--color-foreground-subtle);
	}
	.clear {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 32px;
		height: 32px;
		margin-right: -4px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.cancel {
		flex: none;
		height: 48px;
		padding: 0 4px;
		border: 0;
		background: transparent;
		color: var(--color-foreground);
		font: inherit;
		font-size: 1rem;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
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
		.find,
		.body {
			transition: none;
		}
		.row:active,
		.find:active,
		.square:active {
			transform: none;
		}
	}
</style>
