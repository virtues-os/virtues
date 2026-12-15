<script lang="ts">
	/**
	 * The phone's menu: what you were in lately, and your projects.
	 *
	 * It lies under the view and shows when the view slides aside
	 * (MobileShell), so it is as wide as the window less the sliver of the
	 * view that stays showing. It is the sidebar's list, drawn for the
	 * thumb:
	 *
	 * - The top row is ∴ and your assistant's name, which opens the server
	 *   menu the sidebar's top row opens (`serverMenuItems`), and New, which
	 *   opens the New menu and the three things you can put into the Inbox
	 *   (DrawerAdd).
	 * - Recents, named after what it sorts for: the open item's project, or
	 *   Today. Your pins come first, then everything you opened or changed
	 *   lately, sorted as the sidebar sorts it (`sidebar/earlier`). Rows that
	 *   went quiet fold into Earlier, which opens in place by day and ends in
	 *   Show all.
	 * - Projects: every active project, in your order. They fold while
	 *   Earlier is open, as they do in the sidebar.
	 * - The foot, where the thumb is, is search.
	 *
	 * The rows are placed while the menu is shut and keep their places while
	 * it shows, so nothing moves under your finger. A new chat or page still
	 * joins.
	 *
	 * Search happens here, in place (`mobileLayout.searchOpen`). The shell
	 * gives the menu the whole width, the foot becomes the field with Cancel
	 * beside it, and it rides above the keyboard because the shell's box
	 * shrinks with it. Before you type, the menu's own list stays, faded, and
	 * a tap on it goes back to the menu. Once you type, the app's results
	 * (SearchList) take its place, and the keyboard's Go opens the first.
	 *
	 * The places (Chat, Pages, Inbox, Wiki and Skills) are on the door bar,
	 * so the menu has none.
	 *
	 * Position, the slide and the gesture all belong to MobileShell; this
	 * component only renders content (the shell moves it for parallax).
	 */

	import Icon from "$lib/components/Icon.svelte";
	import Button from "$lib/components/Button.svelte";
	import IconButton from "$lib/components/IconButton.svelte";
	import ThinkingMark from "$lib/components/ThinkingMark.svelte";
	import ProjectGlyph from "$lib/components/ProjectGlyph.svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { getRelated, type Pin } from "$lib/api/client";
	import { identityOf } from "$lib/refs/identity.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { contextMenu } from "$lib/stores/contextMenu.svelte";
	import { assistantName } from "$lib/stores/assistantName.svelte";
	import { chatSessions } from "$lib/stores/chatSessions.svelte";
	import { chatActivity } from "$lib/stores/chatActivity.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import { pinIsAt, pinsStore } from "$lib/stores/pins.svelte";
	import { loadRecentSources, recentRows, type RecentRow } from "$lib/sidebar/recents.svelte";
	import { arrange, earlierDays, placeAll, placeNew, type Placement } from "$lib/sidebar/earlier";
	import { hasRelated, relatedRoutes } from "$lib/sidebar/related";
	import { projectOfTab } from "$lib/tabs/itemProject";
	import { kindGlyph } from "$lib/utils/iconHelpers";
	import { formatDateTime } from "$lib/utils/dateUtils";
	import type SearchList from "$lib/components/search/SearchList.svelte";
	import { onMount, tick, untrack } from "svelte";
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

	const activeRoute = $derived(windowShellStore.focusedTab?.route ?? "");

	// On open, the row you came from scrolls into view.
	let body: HTMLElement | null = $state(null);
	$effect(() => {
		if (!mobileLayout.drawerOpen || !body) return;
		void tick().then(() => {
			const row = body?.querySelector<HTMLElement>('[aria-current="page"]');
			row?.scrollIntoView({ block: "nearest" });
		});
	});

	function go(route: string, label: string) {
		windowShellStore.open(route, { label, focusExisting: true });
		mobileLayout.closeDrawer();
	}

	// ── The top row ──
	const name = $derived(assistantName.name);
	onMount(() => void assistantName.load());

	let serverOpen = $state(false);
	$effect(() => {
		if (!contextMenu.visible) serverOpen = false;
	});
	async function openServerMenu() {
		const { serverMenuItems } = await import("$lib/components/tabs/serverMenu");
		const items = await serverMenuItems();
		contextMenu.show({ x: 0, y: 0 }, mobileLayout.closingDrawer(items));
		serverOpen = true;
	}

	// ── Recents and Earlier ──
	// The same rows and order as the sidebar's Recents (HomePanel): what is
	// related to the open item first, then the rest by when they last
	// changed or you last opened them.
	loadRecentSources();
	const main = $derived(windowShellStore.main);
	const mainProject = $derived(main ? projectOfTab(main) : null);
	$effect(() => {
		const id = mainProject?.id;
		if (id && !projectStore.getCached(id)) void projectStore.get(id).catch(() => {});
	});
	// Skills are out of the sidebar's Recents, and web pages are the Mac's.
	const recentsLive = $derived(
		recentRows({ sidebar: true, project: mainProject?.id ?? null }).filter((r) => r.kind !== "skill" && r.kind !== "web"),
	);
	// What the server relates to the open item: links either way, and people
	// both name (`getRelated`). One read per open item, and the next aborts it.
	const mainRoute = $derived(main?.route ?? "");
	let linked = $state.raw<{ route: string; routes: readonly string[] }>({ route: "", routes: [] });
	$effect(() => {
		const route = mainRoute;
		if (!hasRelated(route)) return;
		const ask = new AbortController();
		getRelated(route, ask.signal).then(
			(answer) => {
				if (!ask.signal.aborted) linked = { route, routes: answer.routes };
			},
			// A server older than the read answers 404, and one out of reach
			// fails. Recents then sorts by the project alone.
			() => {},
		);
		return () => ask.abort();
	});
	const related = $derived(relatedRoutes(mainProject?.id ?? null, linked.route === mainRoute ? linked.routes : []));

	// Placed again on every change while the menu is shut. While it shows,
	// only a row it has not seen gets a place.
	let placed = $state.raw<ReadonlyMap<string, Placement>>(new Map());
	$effect.pre(() => {
		const rows = recentsLive;
		const ctx = { now: Date.now(), related, onScreen: new Set(mainRoute ? [mainRoute] : []) };
		const open = untrack(() => mobileLayout.drawerOpen);
		untrack(() => {
			const next = open ? placeNew(rows, placed, ctx) : placeAll(rows, ctx);
			if (next !== placed) placed = next;
		});
	});

	/** Recents shows up to ten rows below the pins, as the sidebar does at most. */
	const RECENTS_CAP = 10;
	/** Earlier's rows and day labels, before Show all. */
	const EARLIER_ROOM = 12;
	const pins = $derived(pinsStore.pins);
	const arranged = $derived(arrange(recentsLive, placed, { pins: pins.length }));
	const recentsShown = $derived(arranged.recent.slice(0, RECENTS_CAP));
	const earlierRows = $derived([...arranged.recent.slice(RECENTS_CAP), ...arranged.earlier]);
	const earlier = $derived(earlierDays(earlierRows, placed, EARLIER_ROOM, Date.now()));
	/** What Recents sorts for: the open item's project, or today. */
	const recentFor = $derived(mainProject?.label ?? "Today");

	let earlierOpen = $state(false);
	// Each time the menu opens, Earlier starts shut.
	$effect(() => {
		if (!mobileLayout.drawerOpen) earlierOpen = false;
	});

	/** A pin's name: the thing's own, as your server and the stores have it. */
	function pinTitle(pin: Pin): string {
		return identityOf(pin.url, { kind: pin.kind, title: pin.title ?? pin.label, icon: pin.icon, color: pin.color }).title;
	}
	function openPin(pin: Pin) {
		const title = pinTitle(pin);
		if (/^https?:\/\//i.test(pin.url)) {
			window.open(pin.url, "_blank", "noopener");
			return;
		}
		go(pin.url, title);
	}

	// Every active project in your order, the list the sidebar shows.
	const projects = $derived(projectStore.projects.filter((p) => !p.archived_at));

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
</script>

<nav class="drawer" aria-label="Recents and projects">
	{#if !searching}
	<header class="mast">
		<button
			class="mark-word"
			class:open={serverOpen}
			onclick={() => void openServerMenu()}
			aria-label={name}
			aria-haspopup="menu"
			aria-expanded={serverOpen}
		>
			<svg viewBox="0 0 24 24" width="14" height="14" fill="currentColor" aria-hidden="true">
				<circle cx="12" cy="6" r="3" />
				<circle cx="5.36" cy="17.5" r="3" />
				<circle cx="18.64" cy="17.5" r="3" />
			</svg>
			<span>{name}</span>
			<Icon icon="mynaui:chevron-down" width={14} class="mark-chev" />
		</button>
		<DrawerAdd />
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
		<button class="section" onclick={() => go("/recents", "Recents")}>
			<span>Recents</span><span class="for">{recentFor}</span>
		</button>
		{#each pins as pin (pin.id)}
			{@const title = pinTitle(pin)}
			<button
				class="row"
				class:active={pinIsAt(pin, activeRoute)}
				aria-current={pinIsAt(pin, activeRoute) ? "page" : undefined}
				onclick={() => openPin(pin)}
			>
				<span class="mark"><AtlasIcon name={kindGlyph(pin.url)} size={18} bare /></span>
				<span class="text">{title}</span>
				<span class="end" role="img" aria-label="Pinned"><Icon icon="mynaui:pin" width={14} /></span>
			</button>
		{/each}
		{#each recentsShown as row (row.url)}
			{@render recent(row)}
		{:else}
			{#if pins.length === 0 && earlierRows.length === 0}
				<div class="empty">What you open and change shows here.</div>
			{/if}
		{/each}
		{#if earlierRows.length > 0}
			<button class="row quiet" aria-expanded={earlierOpen} onclick={() => (earlierOpen = !earlierOpen)}>
				<span class="mark"><AtlasIcon name="earlier" size={18} bare /></span>
				<span class="text">Earlier</span>
				<span class="end"><Icon icon={earlierOpen ? "mynaui:chevron-down" : "mynaui:chevron-right"} width={14} /></span>
			</button>
			{#if earlierOpen}
				<div role="group" aria-label="Earlier">
					{#each earlier as day (day.label)}
						<div class="day">{day.label}</div>
						{#each day.rows as { row, at } (row.url)}
							{@render recent(row, at)}
						{/each}
					{/each}
					<button class="row quiet all" onclick={() => go("/recents", "Recents")}>
						<span class="text">Show all</span>
					</button>
				</div>
			{/if}
		{/if}

		{#if projects.length > 0}
			<button class="section" onclick={() => go("/projects", "Projects")}>
				<span>Projects</span>
				{#if earlierOpen}<Icon icon="mynaui:chevron-right" width={12} />{/if}
			</button>
			{#if !earlierOpen}
				{#each projects as t (t.id)}
					{@const route = `/project/${t.id}`}
					<button
						class="row"
						class:active={activeRoute === route}
						aria-current={activeRoute === route ? "page" : undefined}
						onclick={() => go(route, t.name)}
					>
						<span class="mark"><ProjectGlyph project={t} size={18} /></span>
						<span class="text">{t.name}</span>
					</button>
				{/each}
			{/if}
		{/if}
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
					<IconButton icon="mynaui:x" label="Clear" class="clear" onclick={() => (query = "")} />
				{/if}
			</label>
			<Button variant="ghost" class="cancel" onclick={() => mobileLayout.closeSearch()}>Cancel</Button>
		{:else}
			<!-- Looks like a field, and says what the field will say; a tap
			     turns the menu into search. -->
			<button class="find" onclick={() => mobileLayout.openSearch()}>
				<AtlasIcon name="search" size={18} bare />
				<span>Search or ask</span>
			</button>
		{/if}
	</footer>
</nav>

<!-- One row for every kind: its kind's icon, its title, and at the end a
     chat's state (writing a reply, or a reply unread). Under Earlier (`at`)
     it ends in the time it was last opened or changed. -->
{#snippet recent(row: RecentRow, at?: number)}
	{@const chatId = row.kind === "chat" ? row.session.conversation_id : null}
	<button
		class="row"
		class:active={activeRoute === row.url}
		aria-current={activeRoute === row.url ? "page" : undefined}
		onclick={() => go(row.url, row.title)}
	>
		<span class="mark"><AtlasIcon name={kindGlyph(row.url)} size={18} bare /></span>
		<span class="text" class:untitled={row.untitled}>{row.title}</span>
		{#if chatId && chatActivity.running(chatId)}
			<span class="end" role="img" aria-label="Replying"><ThinkingMark depth={3} size={14} /></span>
		{:else if chatId && chatActivity.unread(chatId)}
			<span class="end"><span class="row-unread" role="img" aria-label="New reply"></span></span>
		{/if}
		{#if at !== undefined}
			<span class="when">{formatDateTime(at, { hour: "numeric", minute: "2-digit" })}</span>
		{/if}
	</button>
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
		justify-content: space-between;
		height: 48px;
		margin: 8px 12px 0;
	}
	/* ∴ and the name, as large as a page's title, with the chevron that
	   says it opens a menu. */
	.mark-word {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		height: 44px;
		/* The ∴ stands over the rows' icons. */
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-xl);
		background: transparent;
		color: var(--color-foreground);
		font-family: var(--font-serif);
		font-size: 1.3125rem;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}
	.mark-word span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.mark-word svg {
		flex: none;
	}
	.mark-word :global(.mark-chev) {
		flex: none;
		color: var(--color-foreground-muted);
	}
	.mark-word.open {
		background: color-mix(in srgb, var(--wash-ink) 6%, transparent);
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
	.find > :global(:first-child) {
		color: var(--sidebar-ink);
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

	/* A group's label, which opens its page: Recents, then what it sorts
	   for; Projects. */
	.section {
		display: flex;
		align-items: center;
		gap: 6px;
		width: 100%;
		min-height: 32px;
		padding: 8px 8px 4px;
		border: 0;
		background: transparent;
		color: var(--color-foreground-muted);
		font: inherit;
		font-size: 0.75rem;
		text-align: left;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}
	.section .for {
		color: var(--color-foreground-subtle);
	}
	.section .for::before {
		content: "·";
		margin-right: 6px;
	}
	.row + .section,
	[role="group"] + .section {
		margin-top: 12px;
	}

	/* Rows are mid-gray, as in the sidebar. The one you are in is in full
	   ink on the wash. */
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
		color: var(--sidebar-ink);
		font: inherit;
		font-size: 1rem;
		text-align: left;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
	}
	.row.active {
		background: color-mix(in srgb, var(--wash-ink) 6%, transparent);
		color: var(--sidebar-ink-strong);
	}
	.row.quiet {
		color: var(--color-foreground-muted);
	}
	/* Show all starts where the titles above it start. */
	.row.all {
		padding-left: 40px;
	}

	.mark {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 20px;
		color: var(--color-foreground-muted);
	}
	.row.active .mark {
		color: inherit;
	}
	.text {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.text.untitled {
		color: var(--color-foreground-subtle);
	}
	/* What a row ends with: the pin, a chat's state, Earlier's chevron. */
	.end {
		flex: none;
		display: flex;
		align-items: center;
		color: var(--color-foreground-muted);
	}
	.row-unread {
		width: 8px;
		height: 8px;
		margin-right: 4px;
		border-radius: var(--radius-full);
		background: var(--color-primary);
	}
	/* Under Earlier, the time a row was last opened or changed. */
	.when {
		flex: none;
		font-size: var(--text-caption);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-muted);
	}
	/* A day under Earlier, over the titles of its rows. */
	.day {
		padding: 12px 8px 4px 40px;
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
	}
	.empty {
		padding: 8px;
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}

	/* The list fades out above the dock. */
	.dock {
		position: relative;
		flex: none;
		display: flex;
		gap: 8px;
		padding: 8px 12px calc(16px + env(safe-area-inset-bottom));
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
	.find :global(.clear) {
		margin-right: -4px;
	}
	.dock :global(.cancel) {
		flex: none;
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
	/* The press. The name sinks under the finger and springs back; a row
	   and the search field take the wash only, since a wide control that
	   shrank would wobble (Button.svelte says the same). */
	.mark-word {
		transition:
			transform 0.32s cubic-bezier(0.34, 1.56, 0.64, 1),
			background-color 0.2s ease-out;
	}
	.row,
	.section,
	.find {
		transition: background-color 0.2s ease-out;
	}
	.mark-word:active {
		transform: scale(var(--press-scale));
		transition-duration: 0.08s;
	}
	.row:active,
	.find:active {
		background: color-mix(in srgb, var(--wash-ink) 6%, transparent);
		transition-duration: 0.08s;
	}
	@media (prefers-reduced-motion: reduce) {
		.row,
		.section,
		.mark-word,
		.find,
		.body {
			transition: none;
		}
		.mark-word:active {
			transform: none;
		}
	}
</style>
