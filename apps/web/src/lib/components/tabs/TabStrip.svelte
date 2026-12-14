<script lang="ts">
	/**
	 * Tabs on top: the strip across the window's top row while the sidebar
	 * is hidden with the tabs style (`sidebarState.tabsShown`). It stands on
	 * the desk, in the top strip's row, so the Mac app's traffic lights never
	 * move, and the main card starts under it.
	 *
	 * From the left: room for the lights, the ∴ with its server menu, Show
	 * the sidebar, Search and Go to, the doors as icon tabs, a thin rule,
	 * then the tabs, which shrink together to 112px and then scroll. + is the
	 * sidebar's Create, as a menu under it, and ⌄ lists every tab with
	 * Recently closed. ⌘T opens a new tab at once. Your pins are the bar
	 * under the main header (PinBar).
	 *
	 * The strip stands on the main card's top edge, and the tab you are on
	 * joins the card (TabRow's `joined`): its paper, or its web page's own
	 * color, runs on into the header under it.
	 *
	 * The tabs are the window's (`windowShellStore.stripTabs`); this draws
	 * them and says what clicking, closing and the menus do.
	 */
	import { untrack } from 'svelte';
	import { quintOut } from 'svelte/easing';
	import { toast } from 'svelte-sonner';
	import { windowShellStore, previewTab, type StripTab } from '$lib/stores/window-shell.svelte';
	import { sidebarState } from '$lib/stores/sidebarState.svelte';
	import { sidebarDoors, type Door } from '$lib/stores/sidebarDoors.svelte';
	import { pinsStore } from '$lib/stores/pins.svelte';
	import { inboxDot } from '$lib/stores/inboxDot.svelte';
	import { search } from '$lib/stores/search.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import type { ZoneId } from '$lib/stores/dndManager.svelte';
	import { trafficLights } from '$lib/tauri/trafficLights.svelte';
	import { showHiddenSidebarMenu } from '$lib/sidebar/hiddenMenu';
	import HeaderMark from './HeaderMark.svelte';
	import { DOOR_ROUTES } from '$lib/sidebar/doorRoutes';
	import { showSidebarMenu } from '$lib/utils/newActions';
	import { pinMenuItem, togglePin, canPin } from '$lib/pins/pinAction';
	import { copyText } from '$lib/utils/clipboard';
	import { shareableHref } from '$lib/document/share';
	import { identityOf } from '$lib/refs/identity.svelte';
	import { motionMs } from '$lib/utils/motion';
	import { closeStripTab } from '$lib/tabs/opening';
	import { tabList } from '$lib/tabs/tabList.svelte';
	import { Popover } from '$lib/floating';
	import type { Tab } from '$lib/tabs/types';
	import AtlasIcon, { SHELL_GLYPH_PX } from '$lib/components/sidebar/AtlasIcon.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import PanelGlyph from './PanelGlyph.svelte';
	import TabRow, { type RowTab } from './TabRow.svelte';
	import TabList from './TabList.svelte';
	import type { TabCardAction } from './TabHoverCard.svelte';

	/** Between the zoom button and the first icon, as in the main header. */
	const LIGHTS_GAP_PX = 12;
	/** The narrowest a tab gets before the strip scrolls. */
	const TAB_FLOOR_PX = 112;

	/** False while the window opens, when the strip is simply there. */
	let { animate = true }: { animate?: boolean } = $props();

	const zone: ZoneId = { type: 'tab-bar', surface: 'strip' };

	/** The doors shown, by the route each opens. */
	const doorAt = $derived(new Map<string, Door>(sidebarDoors.visible.map((d) => [DOOR_ROUTES[d.id], d])));

	// The doors are the strip's first tabs.
	$effect(() => {
		const routes = [...doorAt.keys()];
		// Only the doors drive this; the tabs it rearranges don't.
		untrack(() => windowShellStore.setHomes(routes));
	});

	/** What a door with no tab yet shows, made once per route. */
	const previews = new Map<string, Tab>();
	function previewOf(route: string): Tab {
		let tab = previews.get(route);
		if (!tab) {
			tab = previewTab(route);
			previews.set(route, tab);
		}
		return tab;
	}

	function rowOf(t: StripTab): RowTab | null {
		if (t.home) {
			const tab = t.front ?? previewOf(t.home);
			const door = doorAt.get(t.home);
			if (!door) return null;
			return {
				id: t.id,
				tab,
				size: 'icon',
				closable: false,
				title: door.label,
				glyph: `atlas:${door.glyph}`,
				dot: door.id === 'threads' && inboxDot.shown,
			};
		}
		return t.front ? { id: t.id, tab: t.front, size: 'flex', closable: true } : null;
	}

	const strip = $derived(windowShellStore.stripTabs);
	const homeRows = $derived(strip.filter((t) => t.home).map(rowOf).filter((r): r is RowTab => !!r));
	const plainRows = $derived(strip.filter((t) => !t.home).map(rowOf).filter((r): r is RowTab => !!r));
	const allRows = $derived([...homeRows, ...plainRows]);
	const selectedId = $derived(windowShellStore.selectedTabId);
	const inMain = $derived(windowShellStore.focus !== 'side');

	const lightsRoom = $derived(
		trafficLights.shown ? Math.max(0, trafficLights.end + LIGHTS_GAP_PX - sidebarState.hiddenWidth) : 0,
	);

	// ── Create and Go to ───────────────────────────────────────────────────
	// The sidebar's two rows as icons: + is Create (Chat, Page, Task, Project,
	// and Web page in the Mac app) and the compass is Go to, each thing in a
	// new tab or the tab it has. They follow the sidebar rows' rule: the
	// menu opens under the icon when the pointer rests there and goes when
	// it leaves both (`contextMenu.hoverOwned`); pressed, it stays.
	type Verb = 'create' | 'go-to';
	/** The sidebar rows' wait, so a pointer crossing the strip opens nothing. */
	const VERB_REST_MS = 120;
	let verbTimer: ReturnType<typeof setTimeout> | undefined;
	let verbOpen = $state<Verb | null>(null);
	/** The items the strip last showed, to tell its menu from any other that opened since. */
	let verbItems: ContextMenuItem[] | null = null;
	const menuOpen = $derived(contextMenu.visible && contextMenu.items === verbItems ? verbOpen : null);

	function showVerb(button: HTMLElement, verb: Verb, hover: boolean) {
		clearTimeout(verbTimer);
		// The strip can leave while the pointer was resting on the icon.
		if (!button.isConnected) return;
		const r = button.getBoundingClientRect();
		showSidebarMenu(verb, { x: r.left, y: r.top, width: r.width, height: r.height }, {
			hover,
			inbox: sidebarDoors.hidden.has('threads'),
			below: true,
		});
		verbItems = contextMenu.items;
		verbOpen = verb;
	}

	function restOnVerb(e: PointerEvent, verb: Verb) {
		// A pointer with a button down is dragging a tab across the strip.
		if (e.pointerType !== 'mouse' || e.buttons !== 0) return;
		// A menu that was pressed open is not replaced by a passing pointer.
		if (contextMenu.visible && !contextMenu.hoverOwned) return;
		if (menuOpen === verb) return;
		const button = e.currentTarget as HTMLElement;
		clearTimeout(verbTimer);
		// From one icon's open menu to the other's there is nothing to wait for.
		verbTimer = setTimeout(() => showVerb(button, verb, true), menuOpen ? 0 : VERB_REST_MS);
	}

	function pressVerb(e: MouseEvent, verb: Verb) {
		e.preventDefault();
		e.stopPropagation();
		showVerb(e.currentTarget as HTMLElement, verb, false);
	}

	function rowById(id: string): RowTab | undefined {
		return allRows.find((r) => r.id === id);
	}

	function titleOf(row: RowTab): string {
		return row.title ?? identityOf(row.tab.route, { title: row.tab.label, icon: null, color: null }).title;
	}

	async function copyLink(route: string) {
		try {
			await copyText(shareableHref(route));
			toast.success('Link copied');
		} catch {
			toast.error("Your browser didn't allow copying. Try again from the page.");
		}
	}

	/** A tab's menu: Pin, Copy link, Open beside, Close and Close other tabs. A door has no Pin and can't close. */
	function showTabMenu(e: MouseEvent, id: string) {
		const row = rowById(id);
		if (!row) return;
		const route = row.tab.route;
		const items: ContextMenuItem[] = [];
		if (row.size !== 'icon') {
			const pin = pinMenuItem({ url: route, label: titleOf(row), icon: row.tab.icon });
			if (pin) items.push(pin);
		}
		if (route) {
			items.push({ id: 'copy-link', label: 'Copy link', icon: 'mynaui:link', action: () => copyLink(route) });
		}
		items.push({
			id: 'open-beside',
			label: 'Open beside',
			icon: 'mynaui:panel-right',
			action: () => {
				windowShellStore.openBeside(route, { label: titleOf(row) });
			},
		});
		if (row.closable) {
			items.push({
				id: 'close',
				label: 'Close',
				icon: 'mynaui:x',
				dividerBefore: true,
				action: () => closeStripTab(id),
			});
			if (plainRows.length > 1) {
				items.push({
					id: 'close-others',
					label: 'Close other tabs',
					icon: 'mynaui:x-square',
					action: () => windowShellStore.closeOtherTabs(id),
				});
			}
		}
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	function cardActions(id: string, rename: (() => void) | null): TabCardAction[] {
		const row = rowById(id);
		if (!row || row.size === 'icon') return [];
		const route = row.tab.route;
		const actions: TabCardAction[] = [];
		if (rename) actions.push({ id: 'rename', label: 'Rename', icon: 'mynaui:edit', run: rename });
		actions.push({
			id: 'open-beside',
			label: 'Open beside',
			icon: 'mynaui:panel-right',
			run: () => {
				windowShellStore.openBeside(route, { label: titleOf(row) });
			},
		});
		if (canPin(route)) {
			const pinned = pinsStore.isPinned(route);
			actions.push({
				id: 'pin',
				label: pinned ? 'Unpin' : 'Pin',
				icon: pinned ? 'mynaui:pin-solid' : 'mynaui:pin',
				run: () =>
					void togglePin({ url: route, label: titleOf(row), icon: row.tab.icon }).catch(() =>
						toast.error(pinned ? "Your server couldn't unpin that" : "Your server couldn't pin that"),
					),
			});
		}
		if (row.closable) {
			actions.push({ id: 'close', label: 'Close', icon: 'mynaui:x', run: () => closeStripTab(id) });
		}
		return actions;
	}

	/**
	 * The strip comes down into the top row as the sidebar slides out, on
	 * the sidebar's clock, and the cards under it move with it.
	 */
	function reveal(node: HTMLElement) {
		if (!animate || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return { duration: 0 };
		const height = node.offsetHeight;
		return {
			duration: motionMs('--motion-sidebar', 380),
			easing: quintOut,
			css: (t: number) => `overflow: hidden; height: ${t * height}px; opacity: ${t};`,
		};
	}

	/** Right-click on the strip's empty parts: the hidden sidebar's menu. */
	function onStripMenu(e: MouseEvent) {
		if (e.target === e.currentTarget || (e.target as HTMLElement).dataset.stripEmpty !== undefined) {
			showHiddenSidebarMenu(e);
		}
	}
</script>

<!-- The empty parts move the window in the Mac app; the attribute marks
     an element, not its children, so each empty layer carries it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<nav
	class="tab-strip"
	aria-label="Tabs"
	data-tauri-drag-region
	style:padding-left="{lightsRoom}px"
	oncontextmenu={onStripMenu}
	transition:reveal
>
	<div class="tools" data-tauri-drag-region data-strip-empty>
		<!-- The ∴ and its server menu, which the hidden sidebar's first row had. -->
		<HeaderMark width={28} named={false} />
		<button
			type="button"
			class="tool"
			onclick={() => sidebarState.toggle()}
			oncontextmenu={(e) => {
				e.stopPropagation();
				showHiddenSidebarMenu(e);
			}}
			aria-label="Show the sidebar"
			data-tip="Show the sidebar"
			data-tip-key="mod+b"
		>
			<PanelGlyph dir="show" />
		</button>
		<button
			type="button"
			class="tool"
			onclick={() => search.show()}
			aria-label="Search"
			data-tip="Search"
			data-tip-key="mod+k"
		>
			<AtlasIcon name="search" size={SHELL_GLYPH_PX} bare />
		</button>
		<button
			type="button"
			class="tool"
			class:open={menuOpen === 'go-to'}
			onpointerenter={(e) => restOnVerb(e, 'go-to')}
			onpointerleave={() => clearTimeout(verbTimer)}
			onclick={(e) => pressVerb(e, 'go-to')}
			aria-label="Go to"
			aria-haspopup="menu"
			aria-expanded={menuOpen === 'go-to'}
		>
			<AtlasIcon name="go-to" size={SHELL_GLYPH_PX} bare />
		</button>
	</div>

	{#if homeRows.length}
		<TabRow
			items={homeRows}
			activeId={selectedId}
			zone={{ type: 'tab-bar', surface: 'strip' }}
			label="Doors"
			activeInPane={inMain}
			joined
			renamable
			dragDisabled
			takesDrops={false}
			onselect={(id) => windowShellStore.selectTab(id)}
			onmenu={showTabMenu}
			{cardActions}
		/>
		<span class="rule" aria-hidden="true"></span>
	{/if}

	<TabRow
		--tab-min="{TAB_FLOOR_PX}px"
		items={plainRows}
		activeId={selectedId}
		{zone}
		label="Tabs"
		activeInPane={inMain}
		joined
		renamable
		fadeEdges
		onselect={(id) => windowShellStore.selectTab(id)}
		onclose={(id) => closeStripTab(id)}
		onmenu={showTabMenu}
		{cardActions}
	/>

	<button
		type="button"
		class="tool create"
		class:open={menuOpen === 'create'}
		onpointerenter={(e) => restOnVerb(e, 'create')}
		onpointerleave={() => clearTimeout(verbTimer)}
		onclick={(e) => pressVerb(e, 'create')}
		oncontextmenu={(e) => pressVerb(e, 'create')}
		aria-label="Create"
		aria-haspopup="menu"
		aria-expanded={menuOpen === 'create'}
	>
		<AtlasIcon name="plus" size={16} bare />
	</button>

	<span class="fill" data-tauri-drag-region data-strip-empty></span>

	<Popover bind:open={tabList.open} placement="bottom-end" offset={6}>
		{#snippet trigger({ open, toggle })}
			<button
				type="button"
				class="tool"
				class:open
				onclick={toggle}
				aria-label="Every tab"
				aria-haspopup="dialog"
				aria-expanded={open}
				data-tip={open ? undefined : 'Every tab'}
				data-tip-key="mod+shift+a"
			>
				<Icon icon="mynaui:chevron-down" width="16" />
			</button>
		{/snippet}
		{#snippet children({ close })}
			<TabList rows={allRows} {close} />
		{/snippet}
	</Popover>
</nav>

<style>
	/* The strip stands on the main card's top edge and reaches 1px into
	   it, over the card's edge, so the tab you are on (TabRow's `joined`)
	   covers that edge and runs on into the card. Everything on it sits on
	   one line with the window's traffic lights, which stand at the main
	   header's middle, one card edge below the window's air. So the strip
	   is half a header tall, plus half a joined tab, plus the clear top
	   edge and the 1px it reaches in. */
	.tab-strip {
		--joined-tab-h: 34px;
		--tab-foot: 8px;
		/* How far the icons and pills stand above the strip's foot, to share the joined tab's middle. */
		--strip-lift: calc((var(--joined-tab-h) - 28px) / 2 + 1px);
		position: relative;
		z-index: 1;
		flex: none;
		box-sizing: border-box;
		height: calc(var(--main-header-h) / 2 + var(--joined-tab-h) / 2 + 2px);
		/* design-ok: over the card's 1px edge, which the tab you are on covers */
		margin-bottom: -1px;
		border-top: 1px solid transparent;
		padding-right: 4px;
		display: flex;
		align-items: flex-end;
		gap: 4px;
		min-width: 0;
	}

	/* As tall as a pill, so the ∴, which is taller, keeps the same middle. */
	.tools {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
		height: 28px;
		margin: 0 4px var(--strip-lift) 0;
	}

	.tab-strip > .tool {
		margin-bottom: var(--strip-lift);
	}

	/* + starts where the last tab's foot ends, so its hover clears the foot. */
	.create {
		margin-left: calc(var(--tab-foot) - 4px);
	}

	/* Squares the size of a tab's height, standing on the desk with no
	   surface of their own until the pointer is on them. */
	.tool {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 28px;
		height: 28px;
		padding: 0;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground-muted);
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	.tool:hover,
	.tool.open {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.tool:active {
		background: var(--press-bg);
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	/* Between the doors and the tabs. */
	.rule {
		flex: none;
		width: 1px;
		height: 16px;
		margin: 0 4px calc(var(--strip-lift) + 6px);
		background: var(--color-border);
	}

	.fill {
		flex: 1;
		align-self: stretch;
		min-width: 12px;
	}

	.tab-strip :global(.popover-trigger) {
		display: flex;
		margin-bottom: var(--strip-lift);
	}

	@media (prefers-reduced-motion: reduce) {
		.tool {
			transition: none;
		}

		.tool:active {
			transform: none;
		}
	}
</style>
