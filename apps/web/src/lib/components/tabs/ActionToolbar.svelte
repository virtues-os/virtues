<script lang="ts">
	/**
	 * The action toolbar at the top of every page on the desktop. TabContent
	 * draws it above each tab's view, so no view lays out its own.
	 *
	 * The left end moves this tab back and forward. The middle names the page:
	 * the last segment of its path (`tabs/crumbs.ts`, or the path a view
	 * publishes with `paneActions.setCrumbs`), or the tab's name when the path
	 * leaves the page out. The name shows only while the page's own heading is
	 * out of sight, so a page that opens on its heading starts with a quiet
	 * bar and the name comes in as the heading scrolls away; a page with no
	 * heading shows it all the time. The heading is the view's element marked
	 * `data-page-heading`; a bare `h1` would also catch one inside a chat's
	 * reply. Click the name to see where the page lives (`pathMenuItems`: its
	 * parents, then the page, then Rename); double-click it to rename in
	 * place, right-click for its actions. A view that gives its page
	 * `choices` (the Inbox's views) makes the name their menu instead. Search is not here:
	 * it searches everything, so it sits at the end of the open sidebar's
	 * first row (WindowHeader) and on ⌘K. The right end holds the page's status mark
	 * (`usePageStatus`), then what the page lets you do: the controls a
	 * view hands over with `usePageActions`, then the buttons it publishes
	 * with `paneActions.set`, two inline and the rest behind a `···`, since a
	 * split pane can be dragged to a third of the window. Last is the page's
	 * width (`usePageWidth`), on every page that has a column of content:
	 * whether the page fills the pane or fits its content, then how wide the
	 * content is.
	 */
	import Icon from "$lib/components/Icon.svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { paneActions } from "$lib/stores/paneActions.svelte";
	import { pageWidth, PAGE_WIDTHS } from "$lib/stores/pageWidth.svelte";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { crumbsForRoute, hasParentPages, pathMenuItems } from "$lib/tabs/crumbs";
	import { fadeWhenClipped } from "$lib/actions/fadeWhenClipped";
	import { getProjectMenuItems } from "$lib/utils/contextMenuItems";
	import { identityOf, ownedRef, renameRef } from "$lib/refs/identity.svelte";
	import type { Tab } from "$lib/tabs/types";

	let { tab }: { tab: Tab } = $props();

	const paneId = $derived(windowShellStore.findTabPane(tab.id) ?? undefined);
	/** With the side pane open, the surface you are not in: its bar dims, as its tab does. */
	const idle = $derived(
		windowShellStore.isSplit && !!paneId && windowShellStore.focus !== (paneId === "right" ? "side" : "main"),
	);
	const canGoBack = $derived(!!paneId && windowShellStore.canGoBack(paneId));
	const canGoForward = $derived(!!paneId && windowShellStore.canGoForward(paneId));

	// The page's name as its tab shows it (WindowTabBar's `tabLook`).
	const title = $derived(identityOf(tab.route, { title: tab.label, icon: null, color: null }).title);
	const path = $derived(paneActions.crumbsFor(tab.id) ?? crumbsForRoute(tab.route, title));
	const page = $derived(path.withoutPage ? undefined : path.crumbs.at(-1));
	/** The views a page offers on its name (the Inbox's), and then the name
	 *  is the segment before the view's. */
	const choices = $derived(page?.menu);
	const name = $derived((choices ? path.crumbs.at(-2)?.label : page?.label) ?? title);

	// Only a thing with a name of its own renames here, through the same
	// path as the tab and the sidebar (`renameRef`), so they all move together.
	const renamable = $derived(!!ownedRef(tab.route) && !choices);
	/** The name opens a menu: the page's views, or the pages above it. */
	const menu = $derived(!!choices || hasParentPages(path));
	/** The name being typed, while the name is a field. */
	let draft = $state<string | null>(null);

	function startRename() {
		if (renamable) draft = name;
	}

	function commitRename() {
		const next = draft?.trim();
		draft = null;
		if (!next || next === name) return;
		void renameRef(tab.route, next);
	}

	/** Whether the page's own heading is on screen, which makes the name in
	 *  the bar a repeat. */
	let headingInSight = $state(false);
	/** The page opens on a cover drawn under the bar (`CrumbPath.overCover`). */
	const over = $derived(!!path.overCover);
	const nameShown = $derived(!headingInSight || draft !== null || over);

	/**
	 * Watches the heading of the view drawn under the bar. The view can load
	 * late or swap its heading, so a change in the view looks for it again,
	 * at most once a frame.
	 */
	function watchHeading(bar: HTMLElement) {
		const view = bar.parentElement;
		if (!view) return;
		let heading: Element | null = null;
		let frame = 0;
		const sight = new IntersectionObserver((entries) => {
			const last = entries.at(-1);
			if (last && last.target === heading) headingInSight = last.isIntersecting;
		});
		const find = () => {
			frame = 0;
			const next = view.querySelector("[data-page-heading]");
			if (next === heading) return;
			if (heading) sight.unobserve(heading);
			heading = next;
			if (heading) sight.observe(heading);
			else headingInSight = false;
		};
		const changes = new MutationObserver(() => {
			if (!frame) frame = requestAnimationFrame(find);
		});
		find();
		changes.observe(view, { childList: true, subtree: true });
		return {
			destroy() {
				sight.disconnect();
				changes.disconnect();
				if (frame) cancelAnimationFrame(frame);
			},
		};
	}

	/** Whether the view under the bar has scrolled, so content passes under it. */
	let scrolled = $state(false);

	/**
	 * Watches scrolling anywhere in the view drawn under the bar. Scroll events
	 * do not bubble, so this listens in the capture phase. A view can hold more
	 * than one scroller, so each one scrolled away from its top is kept, and the
	 * bar counts as scrolled while any of them is.
	 */
	function watchScroll(bar: HTMLElement) {
		const view = bar.parentElement;
		if (!view) return;
		const away = new Set<Element>();
		const onScroll = (e: Event) => {
			const el = e.target;
			if (!(el instanceof Element)) return;
			if (el.scrollTop > 0) away.add(el);
			else away.delete(el);
			for (const other of away) if (!other.isConnected) away.delete(other);
			scrolled = away.size > 0;
		};
		view.addEventListener("scroll", onScroll, { capture: true, passive: true });
		return {
			destroy() {
				view.removeEventListener("scroll", onScroll, { capture: true });
			},
		};
	}

	function renameKeydown(e: KeyboardEvent) {
		if (e.key === "Enter") {
			e.preventDefault();
			commitRename();
		} else if (e.key === "Escape") {
			e.preventDefault();
			draft = null;
		}
	}

	// Selecting the name lets you type over it.
	function focusAndSelect(node: HTMLInputElement) {
		node.focus();
		node.select();
	}

	const status = $derived(paneActions.statusFor(tab.id));
	const statusIcon = $derived(status?.icon);
	const controls = $derived(paneActions.snippetsFor(tab.id));
	const actions = $derived(paneActions.for(tab.id));
	const INLINE_ACTION_LIMIT = 2;
	const inlineActions = $derived(actions.slice(0, INLINE_ACTION_LIMIT));
	const overflowActions = $derived(actions.slice(INLINE_ACTION_LIMIT));

	/** Whether the name's menu is open. */
	let menuOpen = $state(false);

	function showMenu(e: MouseEvent) {
		const items = choices
			? choices.items()
			: pathMenuItems(path, name, (route) => windowShellStore.navigate(route, { paneId }), renamable ? startRename : undefined);
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: rect.left, y: rect.bottom }, items, {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement: "bottom-start",
		});
		menuOpen = true;
	}

	// A double-click opens the menu on its first click; the rename wins.
	function renameFromMenu() {
		if (!renamable) return;
		contextMenu.hide();
		startRename();
	}

	// The menu closes on its own terms: a choice, a click elsewhere, Escape.
	$effect(() => {
		if (!contextMenu.visible) menuOpen = false;
	});

	/** The page's own actions, on the name's right-click. */
	function showPageMenu(e: MouseEvent) {
		if (!renamable) return;
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{ id: "rename", label: "Rename", icon: "mynaui:edit", action: startRename },
			...getProjectMenuItems(tab.route, title),
		];
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	const declared = $derived(pageWidth.declaredFor(tab.id));
	const width = $derived(declared ? pageWidth.widthFor(declared.kind, declared.initial, declared.sheet) : undefined);
	const widthLabel = $derived.by(() => {
		const label = PAGE_WIDTHS.find((w) => w.value === width)?.label;
		return declared && width !== "full" && pageWidth.fit ? `${label}, fitted` : label;
	});

	/**
	 * Fill or fit, which is one choice for every page, then the widths this
	 * page's content can take, the page's own marked as its default. Full content already fills the pane, so Fit
	 * waits for a narrower width.
	 */
	function showWidths(e: MouseEvent) {
		e.stopPropagation();
		const d = declared;
		if (!d) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const fits = pageWidth.fit;
		const items: ContextMenuItem[] = [
			{
				id: "page-fill",
				label: "Fill the pane",
				role: "menuitemradio",
				checked: !fits,
				action: () => pageWidth.setFit(false),
			},
			{
				id: "page-fit",
				label: "Fit the content",
				description: width === "full" ? "Pick a narrower width to use this." : "Your background shows either side.",
				role: "menuitemradio",
				checked: fits,
				disabled: width === "full",
				action: () => pageWidth.setFit(true),
				dividerAfter: true,
			},
			...PAGE_WIDTHS.filter((w) => w.value !== "sheet" || d.sheet).map((w) => ({
				id: `width-${w.value}`,
				label: w.value === d.initial ? `${w.label} (default)` : w.label,
				role: "menuitemradio" as const,
				checked: w.value === width,
				action: () => pageWidth.choose(d.kind, w.value, d.initial),
			})),
		];
		contextMenu.show(
			{ x: rect.right, y: rect.bottom + 4 },
			items,
			{
				anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
				placement: "bottom-end",
			},
		);
	}

	function showOverflow(e: MouseEvent) {
		e.stopPropagation();
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show(
			{ x: rect.left, y: rect.bottom + 4 },
			overflowActions.map((a) => ({
				id: a.id,
				label: a.label,
				icon: a.icon,
				disabled: a.disabled,
				checked: a.active,
				action: a.run,
			})),
		);
	}
</script>

<div class="action-toolbar" class:idle class:scrolled class:over role="toolbar" aria-label="Page" use:watchHeading use:watchScroll>
	<div class="history">
		<button
			class="action"
			onclick={() => windowShellStore.goBack(paneId)}
			disabled={!canGoBack}
			aria-label="Back"
			data-tip="Back"
		>
			<AtlasIcon name="back" size={16} bare />
		</button>
		<button
			class="action"
			onclick={() => windowShellStore.goForward(paneId)}
			disabled={!canGoForward}
			aria-label="Forward"
			data-tip="Forward"
		>
			<AtlasIcon name="forward" size={16} bare />
		</button>
	</div>

	<div class="page-name" class:shown={nameShown} aria-hidden={nameShown ? undefined : "true"}>
		{#if draft !== null}
			<span class="rename-sizer name-field" data-value={draft}>
				<input
					class="name rename"
					size="1"
					bind:value={draft}
					onkeydown={renameKeydown}
					onblur={commitRename}
					aria-label="Name"
					use:focusAndSelect
				/>
			</span>
		{:else if menu}
			<button
				class="name choices"
				class:open={menuOpen}
				aria-haspopup="menu"
				aria-expanded={menuOpen}
				tabindex={nameShown ? undefined : -1}
				use:fadeWhenClipped={name}
				onclick={showMenu}
				ondblclick={renameFromMenu}
				oncontextmenu={showPageMenu}>{#if over}<AtlasIcon name={path.glyph} size={14} bare />{/if}<span class="name-text">{name}</span><Icon icon="mynaui:chevron-down" width="12" class="name-chev" /></button
			>
		{:else}
			<!-- svelte-ignore a11y_no_static_element_interactions -->
			<span
				class="name"
				class:renamable
				aria-current="page"
				use:fadeWhenClipped={name}
				ondblclick={startRename}
				oncontextmenu={showPageMenu}><span class="name-text">{name}</span></span
			>
		{/if}
	</div>

	{#if status || controls.length > 0 || actions.length > 0 || declared}
		<div class="actions">
			{#if status}
				<svelte:element
					this={status.run ? "button" : "span"}
					class="status"
					class:error={status.tone === "error"}
					class:runnable={!!status.run}
					role={status.run ? undefined : "status"}
					onclick={status.run}
					data-tip={status.tip}
					aria-label={status.tip ? `${status.label}. ${status.tip}` : undefined}
				>
					{#if statusIcon}<Icon icon={statusIcon} width="14" />{/if}
					<span class="status-label">{status.label}</span>
				</svelte:element>
			{/if}
			{#each controls as control, i (i)}
				<div class="controls">{@render control()}</div>
			{/each}
			{#each inlineActions as action (action.id)}
				<button
					class="action"
					class:primary={action.primary}
					class:toggled={action.active}
					aria-pressed={action.active !== undefined ? action.active : undefined}
					disabled={action.disabled}
					onclick={action.run}
					aria-label={action.label}
					data-tip={action.label}
				>
					<Icon icon={action.icon} />
					{#if action.primary}<span class="action-label">{action.label}</span>{/if}
				</button>
			{/each}

			{#if overflowActions.length > 0}
				<button class="action" onclick={showOverflow} aria-label="More actions" data-tip="More actions">
					<Icon icon="mynaui:dots" />
				</button>
			{/if}

			{#if declared}
				<button
					class="action"
					onclick={showWidths}
					aria-haspopup="menu"
					aria-label="Page width: {widthLabel}"
					data-tip="Page width: {widthLabel}"
				>
					<Icon icon="mynaui:move-horizontal" />
				</button>
			{/if}
		</div>
	{/if}
</div>

<style>
	.action-toolbar {
		container-type: inline-size;
		container-name: actiontoolbar;
		flex: none;
		display: flex;
		align-items: center;
		gap: 12px;
		height: 48px;
		padding: 0 12px;
		/* At the top of the page the bar and the page are one sheet. Once the
		   view scrolls, a rule edge to edge across the pane marks where the
		   content passes under the bar. */
		border-bottom: 1px solid transparent;
		/* How strongly the bar's contents show. Every child takes it, the
		   page's name included, so they fade as one. */
		--bar-ink: 1;
		transition: border-bottom-color var(--motion-layout) var(--ease-premium);
	}

	.action-toolbar.scrolled:not(.idle) {
		border-bottom-color: var(--color-border);
	}

	/* Over a cover the bar takes no room, so the picture starts at the
	   pane's top edge and shows through the bar. Once the view scrolls the
	   bar takes the page's color, since text passes under it. */
	.action-toolbar.over {
		position: relative;
		z-index: 2;
		margin-bottom: -48px;
		transition:
			border-bottom-color var(--motion-layout) var(--ease-premium),
			background-color var(--motion-layout) var(--ease-premium);
	}

	.action-toolbar.over.scrolled {
		background-color: var(--color-page);
	}

	/* The bar of the pane you are not in keeps its layout and goes quiet:
	   it shows no rule, so the bar sinks into the page, and everything on it
	   fades together, the way a Mac window behind another greys its title.
	   Pointing at it brings the ink back, since a click there still works;
	   the rule stays clear, so hovering does not look like focusing. */
	.action-toolbar > :not(.page-name) {
		opacity: var(--bar-ink);
		transition: opacity var(--motion-layout) var(--ease-premium);
	}

	.action-toolbar.idle {
		--bar-ink: 0.4;
	}

	.action-toolbar.idle:hover {
		--bar-ink: 1;
	}

	.action-toolbar.idle:hover > * {
		transition-duration: var(--motion-hover-in);
	}

	.history {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
	}

	/* The page's name: the bar's middle, on the page's own ground. It fades
	   in and out with the page's heading, and keeps its room either way so
	   the actions never move. */
	.page-name {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		height: 32px;
		font-size: 13px;
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.page-name.shown {
		opacity: var(--bar-ink);
		pointer-events: auto;
		transition-duration: var(--motion-hover-in);
	}

	/* A long name fades over its last 24px, as a tab's does. */
	.name {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		max-width: 100%;
		height: 24px;
		padding: 0 6px;
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		font: inherit;
		font-weight: 400;
		color: var(--color-foreground);
		white-space: nowrap;
	}

	.name-text {
		min-width: 0;
		overflow: hidden;
	}

	.name:global(.clipped) .name-text {
		mask-image: linear-gradient(to right, black calc(100% - 24px), transparent);
	}

	.name.renamable {
		cursor: text;
	}

	/* A name that switches its page (the Inbox's views) is a button with a
	   chevron, and stays lit while its menu is open. */
	.name.choices {
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.name.choices :global(.name-chev) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	.name.choices:hover,
	.name.choices.open {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	.name.choices:active {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	/* The name as a field, in the same look as a renaming tab or sidebar
	   row (app.css). It keeps the name's type and padding, and the sizer
	   keeps it as wide as the name, so nothing jumps when it opens. The
	   sizer's hidden copy takes the same padding and weight. */
	.name-field {
		flex: none;
		max-width: 100%;
	}

	.name-field::after {
		padding: 0 6px;
		font-weight: 400;
	}

	.name.rename {
		min-width: 4ch;
		max-width: none;
		background: var(--rename-fill);
		caret-color: var(--color-primary);
		outline: 1px solid var(--rename-edge);
		outline-offset: -1px;
	}

	.actions {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
		max-width: 50%;
	}

	/* The page's state, or where its work runs. Quiet: it is read, not
	   pressed, unless it carries an action. */
	.status {
		display: flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		height: 28px;
		padding: 0 8px;
		margin-right: 4px;
		border: none;
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: 12px;
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}

	.status-label {
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.status.runnable {
		cursor: pointer;
	}

	.status.runnable:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}

	.status.error {
		color: var(--color-error);
	}

	/* A narrow pane keeps the mark's icon and drops its words. */
	@container actiontoolbar (max-width: 420px) {
		.status-label {
			display: none;
		}
	}

	/* A view's own controls: their own sizes, on the toolbar's centre line,
	   and the toolbar's text size for any that inherit it. */
	.controls {
		position: relative;
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		font-size: 13px;
		margin-right: 4px;
	}

	.action {
		display: flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 28px;
		height: 28px;
		padding: 0;
		border: none;
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-muted);
		font-size: 16px;
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	/* Hover comes on fast and goes off slow; a press fills at once, and a
	   square button sinks to 94% and springs back (design.md, Motion). */
	.action:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.action:active:not(:disabled) {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	/* A labelled action is wide, and a wide control that shrank would
	   wobble: it takes the fill only. */
	.action:not(.primary):active:not(:disabled) {
		transform: scale(var(--press-scale));
	}

	.action.primary {
		color: var(--color-primary);
		width: auto;
		gap: 4px;
		padding: 0 8px;
	}

	.action-label {
		font-size: 12px;
		white-space: nowrap;
	}

	/* The primary action keeps its label while the pane has room for it. */
	@container actiontoolbar (max-width: 520px) {
		.action-label {
			display: none;
		}
		.action.primary {
			width: 28px;
			padding: 0;
		}
	}

	/* A toggle that's on reads as held down, not as merely hovered. */
	.action.toggled {
		background: var(--active-bg);
		color: var(--color-foreground);
	}

	.action:disabled {
		opacity: 0.4;
		cursor: default;
	}

	/* Keep the fill, drop the sink. */
	@media (prefers-reduced-motion: reduce) {
		.action,
		.action-toolbar.over,
		.page-name,
		.name.choices {
			transition: none;
		}
		.action:active:not(:disabled) {
			transform: none;
		}
	}
</style>
