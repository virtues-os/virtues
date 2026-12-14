<script lang="ts">
	/**
	 * WikiDetailView - Tab wrapper for WikiContent
	 *
	 * It passes tab data to the platform-agnostic WikiContent component and
	 * handles tab-specific concerns like label updates.
	 *
	 * A day page has your days listed beside it (WikiListPane), as a mail app
	 * keeps its list beside the message, and a person, place, organization or
	 * object page has the others of its kind. The list's head switches it to
	 * another kind; a row you pick opens in place, so the list stays put. You
	 * can hide the list (⌘⇧D) and drag its edge; both choices are kept in
	 * this browser. A pane narrower than the list and a page together, and
	 * the phone, show the page alone.
	 */
	import { untrack } from 'svelte';
	import type { Tab } from '$lib/tabs/types';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { WikiContent } from '$lib/components/views';
	import PaneDivider from '$lib/components/PaneDivider.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import WikiListPane from '$lib/components/wiki/WikiListPane.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { paneActions, usePageActions } from '$lib/stores/paneActions.svelte';
	import { pageWidth } from '$lib/stores/pageWidth.svelte';
	import { shortcuts } from '$lib/shortcuts/registry.svelte';
	import { isListKind, type ListKind } from '$lib/wiki/subjectsList';

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	// Derive entityId from route
	// Route format: /person/person_abc123 → entityId = person_abc123
	// Route format: /day/day_2026-01-25 → entityId = day_2026-01-25
	const routeMatch = $derived(tab.route.match(/^\/([a-z]+)\/(.+)$/));
	const kind = $derived(routeMatch?.[1]);
	const entityId = $derived(routeMatch?.[2]);

	function handleLabelChange(label: string) {
		windowShellStore.updateTab(tab.id, { label });
	}

	// ── The list beside the page ──────────────────────────────────────────

	const SHOWN_KEY = 'virtues-wiki-list';
	const WIDTH_KEY = 'virtues-wiki-list-width';
	const LIST_MIN = 260;
	const LIST_DEFAULT = 340;
	/** The page keeps at least this much beside the list. */
	const PAGE_MIN = 560;

	const hasList = $derived(isListKind(kind));
	/** The list's kind: the page's own, until you pick another in the list's head. */
	let listKind = $derived<ListKind>(isListKind(kind) ? kind : 'day');
	/** The row whose page this is, when it is in the list shown. */
	const current = $derived(
		kind !== listKind || !entityId ? null : listKind === 'day' ? (entityId.startsWith('day_') ? entityId.slice(4) : null) : entityId,
	);

	let paneWidth = $state(0);
	let hidden = $state(read(SHOWN_KEY) === 'hidden');
	let chosenWidth = $state<number | null>(Number(read(WIDTH_KEY)) || null);
	let pane = $state<ReturnType<typeof WikiListPane> | null>(null);

	/** Room for the list and a page beside it. Before the pane is measured, assume there is. */
	const roomy = $derived(!mobileLayout.isMobile && (paneWidth === 0 || paneWidth >= LIST_MIN + PAGE_MIN));
	const listShown = $derived(hasList && roomy && !hidden);
	const listMax = $derived(Math.max(LIST_MIN, paneWidth - PAGE_MIN));
	const listWidth = $derived(Math.min(chosenWidth ?? LIST_DEFAULT, listMax));

	function read(key: string): string | null {
		try {
			return localStorage.getItem(key);
		} catch {
			// Storage can be off (a private window): the list shows at its own width.
			return null;
		}
	}
	function write(key: string, value: string | null) {
		try {
			if (value === null) localStorage.removeItem(key);
			else localStorage.setItem(key, value);
		} catch {
			// Storage can be off: the choice lasts until the page is left.
		}
	}

	function setHidden(h: boolean) {
		hidden = h;
		write(SHOWN_KEY, h ? 'hidden' : null);
	}
	function setWidth(w: number | null) {
		chosenWidth = w;
		write(WIDTH_KEY, w === null ? null : String(w));
	}

	function openDay(date: string) {
		if (kind === 'day' && date === current) return;
		windowShellStore.openInPlace(`/day/day_${date}`);
	}
	function openSubject(id: string) {
		const route = `/${listKind}/${id}`;
		if (route !== tab.route) windowShellStore.openInPlace(route);
	}

	// A fitted page makes room for the list.
	$effect(() => {
		if (!listShown) return;
		return pageWidth.besideFor(tab.id, listWidth);
	});

	// With the list hidden, the page's toolbar has the button that shows it.
	usePageActions(() => (hasList && roomy && hidden ? showList : null));

	// The registry is state, and registering reads it: untracked, or this
	// effect would run again on its own write.
	$effect(() => {
		if (!hasList) return;
		return untrack(() => shortcuts.register(
			{
				id: 'wiki.list.toggle',
				keys: 'mod+shift+d',
				label: 'Show or hide the list',
				group: 'Wiki',
				when: () => active && roomy,
				run: () => setHidden(!hidden),
			},
			{
				id: 'wiki.list.date',
				keys: 'mod+g',
				label: 'Go to a date',
				group: 'Wiki',
				when: () => active && roomy,
				run: () => {
					setHidden(false);
					listKind = 'day';
					queueMicrotask(() => pane?.openCalendar());
				},
			},
			{
				id: 'wiki.list.search',
				keys: 'mod+f',
				label: 'Search the list',
				group: 'Wiki',
				when: () => active && roomy,
				run: () => {
					setHidden(false);
					queueMicrotask(() => void pane?.startSearch());
				},
			},
		));
	});
</script>

{#snippet showList()}
	<IconButton icon="mynaui:sidebar" label="Show the list" shortcut={shortcuts.hint('mod+shift+d')} onclick={() => setHidden(false)} />
{/snippet}

<div class="split" bind:clientWidth={paneWidth}>
	{#if listShown}
		<div class="list" class:under-bar={paneActions.crumbsFor(tab.id)?.overCover} style:width="{listWidth}px">
			<WikiListPane
				bind:this={pane}
				kind={listKind}
				{current}
				onKind={(k) => (listKind = k)}
				onOpenDay={openDay}
				onOpenSubject={openSubject}
				onHide={() => setHidden(true)}
			/>
		</div>
		<PaneDivider
			width={listWidth}
			min={LIST_MIN}
			max={listMax}
			label="Resize the list. Double-click to put it back"
			onchange={setWidth}
			onreset={() => setWidth(null)}
		/>
	{/if}
	<div class="page">
		<WikiContent {kind} {entityId} {active} onLabelChange={handleLabelChange} />
	</div>
</div>

<style>
	.split {
		display: flex;
		height: 100%;
		min-height: 0;
	}
	.list {
		flex: none;
		height: 100%;
		min-width: 0;
		border-right: 1px solid var(--color-border-subtle);
	}
	/* A page that opens on a cover (a day's painting, a place's map) lays the
	   toolbar over its top, so the bar takes no room (ActionToolbar `.over`).
	   The list keeps the bar's row free, as it has when the bar is solid.
	   TODO(2026-12-14): the bar also stands solid when the pins bar is under
	   it; match that here once the pins bar's check is committed. */
	.list.under-bar {
		box-sizing: border-box;
		padding-top: var(--main-header-h, 48px);
	}
	.page {
		position: relative;
		flex: 1;
		min-width: 0;
		height: 100%;
	}
</style>
