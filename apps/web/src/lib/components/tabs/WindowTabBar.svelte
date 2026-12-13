<script lang="ts">
	/**
	 * The side pane's strip, the first row of the side card (SplitContainer)
	 * and level with the main header: the window's browser first, then the
	 * main item's own side tabs, then +, and the pane's close at the right
	 * end. The tabs themselves are a TabRow, as the top strip's are
	 * (TabStrip).
	 *
	 * The strip stands on the card's paper. When the card is clear (a page
	 * that fits its content), it stands on the desk and draws no rule.
	 */
	import { onMount } from "svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import type { ZoneId } from "$lib/stores/dndManager.svelte";
	import { contextMenu } from "$lib/stores/contextMenu.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { identityOf } from "$lib/refs/identity.svelte";
	import type { ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { newTabMenuItems } from "$lib/utils/newActions";
	import { search } from "$lib/stores/search.svelte";
	import { canBrowserPane } from "$lib/tauri/bridge";
	import type { TabCardAction } from "./TabHoverCard.svelte";
	import TabRow, { type RowTab } from "./TabRow.svelte";
	import { pinMenuItem } from "$lib/pins/pinAction";
	import { copyText } from "$lib/utils/clipboard";
	import { shareableHref } from "$lib/document/share";
	import { toast } from "svelte-sonner";

	/** Whether the side card's paper is clear, so the strip stands on the desk. */
	let { clear = false }: { clear?: boolean } = $props();

	// Zone identifier for the strip
	const zoneId: ZoneId = { type: "tab-bar", surface: "side" };

	// Tabs shrink together as they fill the strip. Once each would get less
	// than COMPACT_TAB_PX, the tabs you are not on drop their labels and show
	// only their icon, as a browser's do.
	const COMPACT_TAB_PX = 80;
	/** The strip's room besides its tabs: the + and the gaps. */
	const STRIP_RESERVE_PX = 120;
	let barWidth = $state(0);

	const tabs = $derived(windowShellStore.sideTabs);
	const activeTabId = $derived(windowShellStore.sideTab?.id ?? null);
	const isActivePane = $derived(windowShellStore.focus === "side");
	const rows = $derived<RowTab[]>(
		tabs.map((tab) => ({ id: tab.id, tab, size: tab.pinned ? "icon" : "flex", closable: !tab.pinned })),
	);
	const tabsCompact = $derived(
		barWidth > 0 && rows.length > 1 && (barWidth - STRIP_RESERVE_PX) / rows.length < COMPACT_TAB_PX,
	);

	// The + opens search, and what you pick there opens as a tab in this
	// pane. A right-click on the + offers the new things as a menu.
	let browserAvailable = $state(false);
	onMount(() => {
		void canBrowserPane().then((ok) => (browserAvailable = ok));
	});

	let newTabMenuOpen = $state(false);
	$effect(() => {
		if (!contextMenu.visible) newTabMenuOpen = false;
	});

	const searchingHere = $derived(search.open && search.into === "side");

	function showNewTabMenu(e: MouseEvent) {
		e.preventDefault();
		e.stopPropagation();
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: rect.left, y: rect.bottom }, newTabMenuItems("side", { browser: browserAvailable }), {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement: "bottom-start",
		});
		newTabMenuOpen = true;
	}

	/**
	 * A side tab's menu: Open here, Copy link, Pin and Close. Rename and
	 * Compact are on the tab's hover card, and a double-click renames.
	 */
	function handleContextMenu(e: MouseEvent, tabId: string) {
		const tab = tabs.find((t) => t.id === tabId);
		if (!tab) return;
		const look = identityOf(tab.route, { title: tab.label, icon: null, color: null });
		const items: ContextMenuItem[] = [];

		// Open here makes the tab the main item. Dragging it onto the main
		// view does the same. The browser stays beside.
		if (!mobileLayout.isMobile && tab.type !== "browser") {
			items.push({
				id: "open-here",
				label: "Open here",
				icon: "mynaui:panel-left",
				action: () => windowShellStore.moveToMain(tabId),
			});
		}
		if (tab.route) {
			items.push({
				id: "copy-link",
				label: "Copy link",
				icon: "mynaui:link",
				action: async () => {
					try {
						await copyText(shareableHref(tab.route));
						toast.success("Link copied");
					} catch {
						toast.error("Your browser didn't allow copying. Try again from the page.");
					}
				},
			});
			const pin = pinMenuItem({ url: tab.route, label: look.title, icon: tab.icon });
			if (pin) items.push(pin);
		}
		items.push({
			id: "close",
			label: "Close",
			icon: "mynaui:x",
			dividerBefore: items.length > 0,
			action: () => windowShellStore.closeTab(tabId),
		});

		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	function cardActions(tabId: string, rename: (() => void) | null): TabCardAction[] {
		const tab = tabs.find((t) => t.id === tabId);
		if (!tab) return [];
		const actions: TabCardAction[] = [];
		if (!tab.pinned && rename) {
			actions.push({ id: "rename", label: "Rename", icon: "mynaui:edit", run: rename });
		}
		if (tab.type !== "browser") {
			actions.push({
				id: "open-here",
				label: "Open here",
				icon: "mynaui:panel-left",
				run: () => windowShellStore.moveToMain(tab.id),
			});
		}
		actions.push({
			id: "close",
			label: "Close",
			icon: "mynaui:x",
			run: () => windowShellStore.closeTab(tab.id),
		});
		// Compact fills the row when the tab has room for it, so the card
		// keeps three or four actions.
		if (actions.length < 4) {
			actions.splice(actions.length - 1, 0, {
				id: "compact",
				label: tab.pinned ? "Expand" : "Compact",
				icon: "mynaui:move-horizontal",
				run: () => windowShellStore.toggleCompact(tab.id),
			});
		}
		return actions;
	}
</script>

<div
	data-tauri-drag-region
	class="tab-bar"
	class:clear
	bind:clientWidth={barWidth}
	role="toolbar"
	aria-label="Side pane tabs"
	tabindex="0"
>
	<TabRow
		items={rows}
		activeId={activeTabId}
		zone={zoneId}
		label="Side pane tabs"
		activeInPane={isActivePane}
		compact={tabsCompact}
		renamable
		onselect={(id) => windowShellStore.showTab(id)}
		onclose={(id) => windowShellStore.closeTab(id)}
		onmenu={handleContextMenu}
		{cardActions}
	/>

	<button
		class="new-tab-btn"
		class:open={newTabMenuOpen || searchingHere}
		onclick={() => search.show("", { into: "side" })}
		oncontextmenu={showNewTabMenu}
		aria-label="Add a tab"
		aria-haspopup="dialog"
		aria-expanded={newTabMenuOpen || searchingHere}
		data-tip={newTabMenuOpen || searchingHere ? undefined : "Add a tab"}
	>
		<AtlasIcon name="plus" size={16} bare />
	</button>

	<!-- Closes the side pane. Its tabs stay with the main item. -->
	<button
		class="new-tab-btn close-pane-btn"
		onclick={() => windowShellStore.closeSidePane()}
		aria-label="Close the side pane"
		data-tip="Close the side pane"
	>
		<AtlasIcon name="close" size={16} bare />
	</button>
</div>

<style>
	/* The strip is as tall as the main header beside it, with the same
	   rule under it, so the two rows read as one line across the window. */
	.tab-bar {
		container-type: inline-size;
		container-name: tabbar;
		--strip-tab-h: 28px;
		display: flex;
		gap: 2px;
		padding: 0 8px;
		height: var(--main-header-h, 48px);
		align-items: center;
		background: transparent;
		border-bottom: 1px solid var(--color-border);
		flex-shrink: 0;
		position: relative;
		z-index: var(--z-overlay); /* Above global drag overlays */
	}

	/* On the desk there is no paper for a rule to divide. */
	.tab-bar.clear {
		border-bottom-color: transparent;
	}

	.new-tab-btn {
		display: flex;
		align-items: center;
		justify-content: center;
		width: var(--strip-tab-h);
		height: var(--strip-tab-h);
		padding: 0;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground-muted);
		font-size: 16px;
		cursor: pointer;
		flex-shrink: 0;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	/* A foreground mix is legible in every theme instead of depending on
	   two surface tokens staying far enough apart. */
	.new-tab-btn:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	/* Lit while its menu is open, as a hovered + is. */
	.new-tab-btn.open {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}

	.new-tab-btn:active {
		background: var(--press-bg);
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	.new-tab-btn:focus-visible {
		color: var(--color-foreground);
	}

	@media (prefers-reduced-motion: reduce) {
		.new-tab-btn {
			transition: none;
		}

		.new-tab-btn:active {
			transform: none;
		}
	}

	/* The pane's close stands at the strip's right end. */
	.close-pane-btn {
		margin-left: auto;
	}
</style>
