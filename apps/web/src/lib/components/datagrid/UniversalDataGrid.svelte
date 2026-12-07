<!--
	UniversalDataGrid.svelte

	Reusable data grid with table/card view modes, built-in sort, density,
	and a diagonal top-left → bottom-right opacity stagger on mount.
-->

<script lang="ts" module>
	export interface Column<T> {
		key: keyof T;
		label: string;
		icon?: string;
		width?: string;
		minWidth?: string;
		hideOnMobile?: boolean;
		format?: 'text' | 'badge' | 'date' | 'relative-date' | 'avatar' | 'number';
		badgeColors?: Record<string, string>;
		getValue?: (item: T) => string | number | null | undefined;
		sortable?: boolean;
		/** Offer this column in the Group control. Its rendered value is the group key. */
		groupable?: boolean;
		/** Keep the field available for grouping, sorting and search, but don't
		 *  render a column for it — e.g. Kind, which the row icon already says. */
		hidden?: boolean;
		/** Order group keys explicitly; anything unlisted follows, alphabetically. */
		groupOrder?: string[];
		/** `appearance`: groups come in the order their first row appears, so a
		 *  list sorted newest first puts the group with the newest row on top. */
		groupSort?: 'appearance';
		/** The groups a row belongs to, when it can be in several (a page in
		 *  two projects). The row appears under each. Overrides the rendered value. */
		groupValues?: (item: T) => string[];
		/** The group for a row with no group value, listed last. Default '—'. */
		groupFallback?: string;
	}

	export interface GroupInfo<T> {
		key: string;
		items: T[];
	}

	export interface RowMeta {
		rowIndex: number;
		colIndex: number;
		total: number;
	}

	export type SortDir = 'asc' | 'desc' | null;

	/** One order in the Sort menu: "Last edited", "Title". */
	export interface SortChoice<T> {
		id: string;
		label: string;
		compare: (a: T, b: T) => number;
	}
</script>

<script lang="ts" generics="T extends { id: string }">
	import type { Snippet } from 'svelte';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import { flip, fly } from '$lib/utils/transitions';
	import { cubicOut } from 'svelte/easing';
	import Icon from '$lib/components/Icon.svelte';
	import SearchField from '$lib/components/SearchField.svelte';
	import Button from '$lib/components/Button.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import { dataGridPrefs, type ViewMode, type Density } from '$lib/stores/dataGridPrefs.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import DataGridFilterRail from './DataGridFilterRail.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import { openMenuItems } from '$lib/utils/openMenuItems';
	import { getProjectMenuItems } from '$lib/utils/contextMenuItems';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import type {
		FilterDef,
		FilterOption,
		FilterValue,
		GridPage,
		GridQuery,
		GridServerSource,
	} from './types';
	import { applyFilter, isFilterActive } from './types';
	import { usePageActions } from '$lib/stores/paneActions.svelte';

	interface Props {
		items: T[];
		columns: Column<T>[];
		entityType: string;
		loading?: boolean;
		error?: string | null;
		emptyIcon?: string;
		emptyMessage?: string;
		loadingMessage?: string;
		searchPlaceholder?: string;
		pageSize?: number;
		/** Default view mode when no stored preference exists for this entityType. */
		defaultViewMode?: ViewMode;
		/**
		 * What the phone shows in place of the table. Default 'grid', because a
		 * table needs width. A consumer whose table is already one column (All
		 * chats: a title and a time) passes 'table' and keeps its rows — the
		 * phone then renders the same list the desk does, and the mode is
		 * pinned: no stored preference and no toggle can put cards back.
		 */
		mobileViewMode?: ViewMode;
		/** Minimum card width in grid mode (CSS value). Default: '200px'. */
		gridMinWidth?: string;
		/** If provided, row click toggles an inline detail row instead of firing onItemClick. */
		expandDetail?: Snippet<[T, RowMeta]>;
		/** Diagonal fade-in stagger on first paint and on dataset identity change.
		 *  Default false: a per-cell staggered animation makes every list feel slow
		 *  and replays on each sort/filter change. Opt in per grid. */
		animateMount?: boolean;
		/** Enable built-in column sort. Default true. Set false to opt out per-grid. */
		sortable?: boolean;
		/** Orders offered in a Sort menu beside the group menu. The first is the
		 *  default; a column header sort, where there is one, overrides it. */
		sortChoices?: SortChoice<T>[];
		/** Declarative filters. Renders a chip rail in the toolbar; results are
		 *  filtered client-side via def.predicate (or equality on def.field). */
		filters?: FilterDef<T>[];
		/** Server-side pagination. When set, `items` is ignored and search/
		 *  sort/filter/page are forwarded to this source as a GridQuery — the
		 *  grid never holds more than one page. Grouping is unavailable (it
		 *  needs the whole set), selection is page-scoped, and only columns
		 *  the server can ORDER BY should be marked `sortable`. */
		server?: GridServerSource<T>;
		/** Consumer-owned query context passed through to GridQuery.extra
		 *  (e.g. an external chip row). Changing it refetches from page 1. */
		serverExtra?: Record<string, unknown>;
		onItemClick?: (item: T) => void;
		onItemContextMenu?: (item: T, e: MouseEvent) => void;
		onRefresh?: () => void;
		onRetry?: () => void;
		// Custom renderers — receive RowMeta for stagger / index-aware rendering.
		tableRow?: Snippet<[T, RowMeta]>;
		card?: Snippet<[T, RowMeta]>;
		/** Row renderer for the List view. Supplying it is what makes List
		 *  available: rows you read (a title, a line of text, one date) with no
		 *  column headers. */
		listRow?: Snippet<[T, RowMeta]>;
		/** Replaces a group's header. The group still collapses from its chevron. */
		groupHeader?: Snippet<[GroupInfo<T>]>;
		/** The grouping when no stored preference exists: a groupable column key. */
		defaultGroupBy?: string;
		/** Show "38 items" in the toolbar and a count on each group. Default true. */
		showCounts?: boolean;
		/**
		 * Tile renderer for the Wall. Supplying it is what makes the Wall mode
		 * available at all — the grid can pack tiles, but only the consumer
		 * knows which form a given item's content calls for.
		 */
		wallTile?: Snippet<[T, RowMeta]>;
		/** Limit the views on offer. A list whose rows carry controls (buttons,
		 *  a run-history strip) passes ['table'], which also hides the view
		 *  toggle; a stored preference for another view falls back to the table. */
		viewModes?: ViewMode[];
		/** Grid-level actions (add, import…). On the desktop they sit in the
		 *  tab's action toolbar; elsewhere beside the grid's view controls. */
		toolbarActions?: Snippet;
		/** Multi-select with checkboxes, shift-range, ⌘A and a bulk action bar. */
		selectable?: boolean;
		/** Rendered in the bulk bar while rows are selected. */
		bulkActions?: Snippet<[T[], () => void]>;
		/** Trailing per-row controls, revealed on hover/focus. Discoverable in a
		 *  way a right-click-only menu never is. In the List view they sit
		 *  beside the row and always show. */
		rowActions?: Snippet<[T]>;
		/** Leading glyph for a row. It shares one column with the select box:
		 *  the icon is what you see at rest, the checkbox is what you see on
		 *  hover — so selection costs no width and the icon isn't decoration. */
		rowIcon?: (item: T) => string | null | undefined;
		/**
		 * The route a row points at.
		 *
		 * Supplying it gives every row a right-click menu for free — "Open
		 * beside", "Add to project", "Add to desk" — without each of the
		 * fifteen grids in the app assembling the same menu by hand. Eleven of
		 * them had no menu at all, which meant whether you could keep a thing
		 * depended on which list you happened to be looking at.
		 *
		 * A consumer with its own `onItemContextMenu` keeps full control; this
		 * is the default, not an override.
		 */
		rowHref?: (item: T) => string | null | undefined;
		/** The search field's text, for a consumer that also searches
		 *  somewhere else with what the reader typed. */
		searchQuery?: string;
		/** On the phone, Group and Sort become one Arrange button in the
		 *  shell's top bar and the grid draws no toolbar of its own. For a
		 *  list the menu's search already covers, so it needs no search field. */
		arrangeInBar?: boolean;
	}

	let {
		items,
		columns,
		entityType,
		loading = false,
		error = null,
		emptyIcon = 'mynaui:database',
		emptyMessage = 'No items yet',
		loadingMessage = 'Loading...',
		searchPlaceholder = 'Search...',
		pageSize = 16,
		defaultViewMode = 'table',
		mobileViewMode = 'grid',
		gridMinWidth = '200px',
		expandDetail,
		animateMount = false,
		sortable = true,
		sortChoices,
		filters,
		server,
		serverExtra,
		onItemClick,
		onItemContextMenu,
		onRefresh,
		onRetry,
		tableRow,
		card,
		listRow,
		groupHeader,
		defaultGroupBy = '',
		showCounts = true,
		wallTile,
		viewModes,
		toolbarActions,
		selectable = false,
		bulkActions,
		rowActions,
		rowIcon,
		rowHref,
		searchQuery = $bindable(''),
		arrangeInBar = false
	}: Props = $props();

	const pageToolbar = usePageActions(() => toolbarActions);

	const phoneArrange = $derived(arrangeInBar && mobileLayout.isMobile);
	usePageActions(() => (phoneArrange ? arrangeButton : null), { phone: true });

	/** Group and Sort in one menu, for the phone's top bar. */
	function showArrange(e: MouseEvent) {
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const items: ContextMenuItem[] = [];
		if (groupableCols.length > 0) {
			items.push({ id: 'group-none', label: 'No grouping', role: 'menuitemradio', checked: !activeGroupCol, action: () => setGroupKey('') });
			for (const col of groupableCols) {
				const key = String(col.key);
				items.push({ id: `group-${key}`, label: `Group by ${col.label.toLowerCase()}`, role: 'menuitemradio', checked: groupKey === key, action: () => setGroupKey(key) });
			}
		}
		if (sortChoices && sortChoices.length > 1 && activeSortChoice) {
			sortChoices.forEach((choice, i) =>
				items.push({
					id: `sort-${choice.id}`,
					label: `Sort by ${choice.label.toLowerCase()}`,
					role: 'menuitemradio',
					checked: activeSortChoice?.id === choice.id,
					dividerBefore: i === 0 && items.length > 0,
					action: () => setSortChoice(choice.id),
				}),
			);
		}
		contextMenu.show({ x: rect.left, y: rect.bottom }, items, {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement: 'bottom-end',
		});
	}

	/**
	 * The row menu: the consumer's if it has one, otherwise open and file
	 * items built from `rowHref`, otherwise nothing.
	 */
	const rowContextMenu = $derived(
		onItemContextMenu ??
			(rowHref
				? (item: T, e: MouseEvent) => {
						const url = rowHref(item);
						if (!url) return;
						e.preventDefault();
						const label = getRowLabel(item);
						contextMenu.show({ x: e.clientX, y: e.clientY }, [
							...openMenuItems(url, label),
							...getProjectMenuItems(url),
						]);
					}
				: undefined),
	);

	/** Best-effort display name for a row, for menu labels. */
	function getRowLabel(item: T): string {
		const rec = item as Record<string, unknown>;
		for (const key of ['name', 'title', 'label']) {
			const v = rec[key];
			if (typeof v === 'string' && v.trim()) return v;
		}
		return 'Item';
	}

	/** The leading column exists if either thing needs it; they share it. */
	const hasLeadCol = $derived(selectable || !!rowIcon);

	// ────────────────────────────────────────────────────────────────────────
	// Filters (declarative: filters[] declares; filterValues holds active state)
	// ────────────────────────────────────────────────────────────────────────
	let filterValues = $state<Record<string, FilterValue>>({});
	let asyncOptionsCache = $state<Record<string, FilterOption[]>>({});
	let filtersInitialized = $state(false);

	$effect(() => {
		if (filtersInitialized) return;
		if (!filters) {
			filtersInitialized = true;
			return;
		}
		const next: Record<string, FilterValue> = {};
		for (const f of filters) {
			if (f.defaultValue !== undefined) next[f.id] = f.defaultValue;
		}
		filterValues = next;
		filtersInitialized = true;
	});

	// Add-filter popover state (lives in toolbar, not in the chip rail).
	// Positioning + click-outside handled by the Popover primitive.
	let addOpen = $state(false);
	let justAddedId = $state<string | null>(null);

	const availableFilters = $derived.by(() => {
		if (!filters) return [];
		return filters.filter((f) => !(f.id in filterValues) && !f.hidden);
	});

	const activeFilterCount = $derived.by(() => {
		if (!filters) return 0;
		let n = 0;
		for (const f of filters) {
			if (f.id in filterValues && isFilterActive(filterValues[f.id])) n++;
		}
		return n;
	});

	function addFilter(id: string) {
		const def = filters?.find((f) => f.id === id);
		if (!def) return;
		const seed: FilterValue =
			def.defaultValue !== undefined ? def.defaultValue : def.kind === 'multi' ? [] : null;
		filterValues = { ...filterValues, [id]: seed };
	}

	function pickAddFilter(def: FilterDef<T>) {
		justAddedId = def.id;
		addFilter(def.id);
		addOpen = false;
	}

	function changeFilter(id: string, next: FilterValue) {
		filterValues = { ...filterValues, [id]: next };
	}

	function clearFilter(id: string) {
		const next = { ...filterValues };
		delete next[id];
		filterValues = next;
	}

	async function loadAsyncOptions(id: string): Promise<FilterOption[]> {
		if (asyncOptionsCache[id]) return asyncOptionsCache[id];
		const def = filters?.find((f) => f.id === id);
		if (!def || def.kind !== 'async') return [];
		const opts = await def.loadOptions();
		asyncOptionsCache = { ...asyncOptionsCache, [id]: opts };
		return opts;
	}

	const filteredItems = $derived.by(() => {
		if (!filters || filters.length === 0) return items;
		let out = items;
		for (const f of filters) {
			const v = filterValues[f.id];
			if (v === undefined || !isFilterActive(v)) continue;
			out = out.filter((item) => applyFilter(item, f, v));
		}
		return out;
	});

	// ────────────────────────────────────────────────────────────────────────
	// Search
	// ────────────────────────────────────────────────────────────────────────
	let searchInputEl = $state<HTMLInputElement | null>(null);

	/** Put the caret in the search field — for a door that means "search". */
	export function focusSearch() {
		searchInputEl?.focus();
	}

	function getValue(item: T, col: Column<T>): string {
		if (col.getValue) {
			const val = col.getValue(item);
			return val != null ? String(val) : '';
		}
		const val = item[col.key];
		return val != null ? String(val) : '';
	}

	function getRawValue(item: T, col: Column<T>): string | number | null | undefined {
		if (col.getValue) return col.getValue(item);
		const val = item[col.key];
		return val as string | number | null | undefined;
	}

	const searchedItems = $derived.by(() => {
		if (!searchQuery.trim()) return filteredItems;
		const q = searchQuery.toLowerCase();
		return filteredItems.filter((item) => {
			for (const col of columns) {
				const val = getValue(item, col);
				if (val && val.toLowerCase().includes(q)) return true;
			}
			return false;
		});
	});

	// ────────────────────────────────────────────────────────────────────────
	// Sort
	// ────────────────────────────────────────────────────────────────────────
	let sortKey = $state<keyof T | null>(null);
	let sortDir = $state<SortDir>(null);

	function compareValues(a: unknown, b: unknown): number {
		if (a == null && b == null) return 0;
		if (a == null) return 1;
		if (b == null) return -1;
		if (typeof a === 'number' && typeof b === 'number') return a - b;
		const an = Number(a);
		const bn = Number(b);
		if (!Number.isNaN(an) && !Number.isNaN(bn) && a !== '' && b !== '') return an - bn;
		return String(a).localeCompare(String(b), undefined, { numeric: true, sensitivity: 'base' });
	}

	// The Sort menu's choice: stored per grid, the first choice until one is.
	let sortChoiceId = $state<string | null>(null);
	let sortOpen = $state(false);
	const activeSortChoice = $derived.by(() => {
		const id = sortChoiceId ?? dataGridPrefs.getSortBy(entityType);
		return sortChoices?.find((c) => c.id === id) ?? sortChoices?.[0];
	});

	function setSortChoice(id: string) {
		sortChoiceId = id;
		dataGridPrefs.setSortBy(entityType, id);
	}

	const sortedItems = $derived.by(() => {
		if (!sortable || !sortKey || !sortDir) {
			if (!activeSortChoice) return searchedItems;
			return [...searchedItems].sort(activeSortChoice.compare);
		}
		const col = columns.find((c) => c.key === sortKey);
		if (!col) return searchedItems;
		const dir = sortDir === 'asc' ? 1 : -1;
		const out = [...searchedItems];
		out.sort((a, b) => compareValues(getRawValue(a, col), getRawValue(b, col)) * dir);
		return out;
	});

	function onHeaderSort(col: Column<T>) {
		if (!sortable || col.sortable === false) return;
		if (sortKey !== col.key) {
			sortKey = col.key;
			sortDir = 'asc';
			return;
		}
		if (sortDir === 'asc') {
			sortDir = 'desc';
			return;
		}
		sortKey = null;
		sortDir = null;
	}

	// ────────────────────────────────────────────────────────────────────────
	// Server mode. With a `server` source the client pipeline above becomes
	// inert and search/sort/filter/page are forwarded as a GridQuery. The grid
	// keeps the previous page's rows on screen while the next one loads
	// (stale-while-loading); the skeleton only shows before the first page.
	// ────────────────────────────────────────────────────────────────────────
	const serverMode = $derived(!!server);

	let serverItems = $state<T[]>([]);
	let serverTotal = $state(0);
	let serverLoading = $state(false);
	let serverLoaded = $state(false);
	let serverError = $state<string | null>(null);
	let serverSeq = 0;
	let refreshTick = $state(0);

	// Debounce only the query the server sees — the input stays live.
	let debouncedSearch = $state('');
	$effect(() => {
		const q = searchQuery;
		if (!serverMode) return;
		const t = setTimeout(() => (debouncedSearch = q), 250);
		return () => clearTimeout(t);
	});

	// A handful of recent pages, keyed on the full query, so Previous is
	// instant. Cleared by auto-refresh and manual retry.
	const pageCache = new Map<string, GridPage<T>>();
	const PAGE_CACHE_MAX = 8;

	// ────────────────────────────────────────────────────────────────────────
	// Pagination
	// ────────────────────────────────────────────────────────────────────────
	let currentPage = $state(1);
	const totalCount = $derived(serverMode ? serverTotal : items.length);
	const filteredCount = $derived(serverMode ? serverTotal : sortedItems.length);
	const totalPages = $derived(Math.max(1, Math.ceil(filteredCount / pageSize)));
	const displayedItems = $derived(
		serverMode
			? serverItems
			: sortedItems.slice((currentPage - 1) * pageSize, currentPage * pageSize)
	);

	$effect(() => {
		void searchQuery;
		void items;
		void sortKey;
		void sortDir;
		void filterValues;
		void serverExtra;
		currentPage = 1;
	});

	$effect(() => {
		if (!server) return;
		void refreshTick;
		const query: GridQuery = {
			offset: (currentPage - 1) * pageSize,
			limit: pageSize,
			search: debouncedSearch.trim(),
			sort: sortKey && sortDir ? { key: String(sortKey), dir: sortDir } : null,
			filters: { ...filterValues },
			extra: serverExtra,
		};
		const key = JSON.stringify(query);
		const cached = pageCache.get(key);
		if (cached) {
			serverItems = cached.items;
			serverTotal = cached.total;
			serverLoaded = true;
			return;
		}
		const seq = ++serverSeq;
		serverLoading = true;
		serverError = null;
		server(query)
			.then((pg) => {
				if (seq !== serverSeq) return;
				pageCache.set(key, pg);
				if (pageCache.size > PAGE_CACHE_MAX) {
					const oldest = pageCache.keys().next().value;
					if (oldest !== undefined) pageCache.delete(oldest);
				}
				serverItems = pg.items;
				serverTotal = pg.total;
			})
			.catch((e) => {
				if (seq !== serverSeq) return;
				serverError = e instanceof Error ? e.message : 'Failed to load';
			})
			.finally(() => {
				if (seq !== serverSeq) return;
				serverLoading = false;
				serverLoaded = true;
			});
	});

	function retryServer() {
		pageCache.clear();
		serverLoaded = false;
		refreshTick++;
	}

	/** Search or filters currently narrowing the result set. */
	const isNarrowed = $derived(
		!!searchQuery.trim() ||
			(filters ?? []).some((f) => f.id in filterValues && isFilterActive(filterValues[f.id]))
	);

	const effectiveLoading = $derived(loading || (serverMode && serverLoading && !serverLoaded));
	const effectiveError = $derived(error ?? (serverMode ? serverError : null));

	// ────────────────────────────────────────────────────────────────────────
	// View mode + density (persisted per entityType)
	//
	// Initialize directly from prefs / defaultViewMode so there's no first-paint
	// flash from 'table' to the actual mode. Reading reactive props at $state
	// init time captures the initial value, which is fine — the $effect below
	// re-syncs on subsequent prop changes.
	// ────────────────────────────────────────────────────────────────────────
	// On the phone, escape the *table* — that is the mode that needs width. It
	// used to force 'grid' for any narrow viewport, which also overrode a
	// consumer that had deliberately asked for the Wall; the Wall drops to one
	// column on its own and is fine there. An explicit user preference still
	// wins over both.
	const fallbackViewMode = $derived<ViewMode>(
		mobileLayout.isMobile && defaultViewMode === 'table' ? mobileViewMode : defaultViewMode
	);

	// svelte-ignore state_referenced_locally
	let viewMode = $state<ViewMode>(
		dataGridPrefs.hasViewMode(entityType)
			? dataGridPrefs.getViewMode(entityType)
			: mobileLayout.isMobile
				? mobileViewMode
				: defaultViewMode
	);
	// svelte-ignore state_referenced_locally
	let density = $state<Density>(
		dataGridPrefs.hasDensity(entityType) ? dataGridPrefs.getDensity(entityType) : 'comfortable'
	);

	$effect(() => {
		viewMode = dataGridPrefs.hasViewMode(entityType)
			? dataGridPrefs.getViewMode(entityType)
			: fallbackViewMode;
		density = dataGridPrefs.hasDensity(entityType)
			? dataGridPrefs.getDensity(entityType)
			: 'comfortable';
	});

	// Grouping needs the whole set; a server page can't honestly group.
	const groupableCols = $derived(serverMode ? [] : columns.filter((c) => c.groupable));
	/** Columns that actually get a header and a cell. */
	const visibleColumns = $derived(columns.filter((c) => !c.hidden));

	/**
	 * Two modes. There used to be a third — Board — but a board is precisely
	 * the card view with a grouping applied, so it duplicated a state the Group
	 * control could already express, and choosing it *without* a group left you
	 * looking at cards in a single nameless column. Group is an orthogonal axis
	 * now: set one in card view and the groups become the columns.
	 */
	const VIEW_META: Record<ViewMode, { icon: string; label: string }> = {
		table: { icon: 'mynaui:list-check', label: 'Table' },
		grid: { icon: 'mynaui:grid', label: 'Cards' },
		wall: { icon: 'mynaui:image-rectangle', label: 'Wall' },
		list: { icon: 'mynaui:list', label: 'List' },
	};

	/** Wall is offered only where a tile renderer was supplied. */
	const availableModes = $derived<ViewMode[]>(
		viewModes ?? [
			...(listRow ? (['list'] as ViewMode[]) : []),
			'table',
			'grid',
			...(wallTile ? (['wall'] as ViewMode[]) : []),
		]
	);

	/**
	 * A stored preference can outlive the thing it names — someone views the
	 * Wall, the consumer later stops passing `wallTile`, and the grid would
	 * render a mode with no renderer. Fall back rather than blank.
	 */
	/**
	 * A consumer that keeps its table on the phone pins it there: the phone
	 * has no room for a second reading of the same list, and anyone who
	 * opened the page before the pin has 'grid' stored for it, which would
	 * otherwise win forever.
	 */
	const pinnedMobileTable = $derived(mobileLayout.isMobile && mobileViewMode === 'table');
	const effectiveViewMode = $derived<ViewMode>(
		pinnedMobileTable ? 'table' : availableModes.includes(viewMode) ? viewMode : (availableModes[0] ?? 'table')
	);

	function toggleViewMode() {
		const modes = availableModes;
		const next = modes[(modes.indexOf(effectiveViewMode) + 1) % modes.length];
		viewMode = next;
		dataGridPrefs.setViewMode(entityType, next);
	}

// ────────────────────────────────────────────────────────────────────────
	// Expand detail
	// ────────────────────────────────────────────────────────────────────────
	let expandedId = $state<string | null>(null);

	function handleRowClick(item: T) {
		if (expandDetail) {
			expandedId = expandedId === item.id ? null : item.id;
		} else {
			onItemClick?.(item);
		}
	}

	// ────────────────────────────────────────────────────────────────────────
	// Selection. A table that can't operate on a set is a viewer, not a tool:
	// click to toggle, shift-click for a range, header box for all-visible.
	// ────────────────────────────────────────────────────────────────────────
	let selectedIds = $state<Set<string>>(new Set());
	/** Anchor for shift-range, as an index into the flat visible order. */
	let selectionAnchor = $state<number | null>(null);

	const selectedItems = $derived(displayedItems.filter((i) => selectedIds.has(i.id)));
	const allVisibleSelected = $derived(
		displayedItems.length > 0 && displayedItems.every((i) => selectedIds.has(i.id)),
	);
	const someVisibleSelected = $derived(
		!allVisibleSelected && displayedItems.some((i) => selectedIds.has(i.id)),
	);

	function setSelection(next: Set<string>) {
		selectedIds = next;
	}

	function toggleSelected(item: T, index: number, extend = false) {
		const next = new Set(selectedIds);
		if (extend && selectionAnchor !== null) {
			const [from, to] = index < selectionAnchor ? [index, selectionAnchor] : [selectionAnchor, index];
			for (let i = from; i <= to; i++) {
				const it = visualOrder[i];
				if (it) next.add(it.id);
			}
		} else {
			if (next.has(item.id)) next.delete(item.id);
			else next.add(item.id);
			selectionAnchor = index;
		}
		setSelection(next);
	}

	function toggleAllVisible() {
		if (allVisibleSelected) setSelection(new Set());
		else setSelection(new Set(displayedItems.map((i) => i.id)));
		selectionAnchor = null;
	}

	function clearSelection() {
		selectionAnchor = null;
		setSelection(new Set());
	}

	// Selecting is per-result-set: a row you can no longer see must not stay
	// silently selected and get swept up by a bulk action.
	//
	// Keyed on the visible ids, NOT on `items` identity — consumers commonly pass
	// a `$derived` array, which is a fresh object on every render including the
	// render that selecting itself triggers. Watching identity made a selection
	// clear itself the instant it was made.
	let lastVisibleSig = $state('');
	$effect(() => {
		const sig = displayedItems.map((i) => i.id).join(',');
		if (sig === lastVisibleSig) return;
		lastVisibleSig = sig;
		if (selectedIds.size) clearSelection();
	});

	// ────────────────────────────────────────────────────────────────────────
	// Keyboard. Roving focus over the flat visible order, so the grid is
	// operable without reaching for the mouse.
	// ────────────────────────────────────────────────────────────────────────
	let focusedIndex = $state(-1);

	function focusRow(index: number) {
		const clamped = Math.max(0, Math.min(index, visualOrder.length - 1));
		focusedIndex = clamped;
		const item = visualOrder[clamped];
		if (!item) return;
		// By position, not id: a row listed in two groups has two copies.
		gridEl?.querySelector<HTMLElement>(`[data-row-index="${clamped}"]`)?.focus({ preventScroll: false });
	}

	let gridEl = $state<HTMLElement | null>(null);

	function handleKeyDown(e: KeyboardEvent, item: T, index: number) {
		switch (e.key) {
			case 'Enter':
				e.preventDefault();
				handleRowClick(item);
				break;
			case ' ':
				// Space selects; Enter opens. Conflating them is why so many
				// tables can't be driven from the keyboard at all.
				if (selectable) {
					e.preventDefault();
					toggleSelected(item, index, e.shiftKey);
				} else {
					e.preventDefault();
					handleRowClick(item);
				}
				break;
			case 'ArrowDown':
				e.preventDefault();
				focusRow(index + 1);
				if (e.shiftKey && selectable) toggleSelected(visualOrder[index + 1] ?? item, index + 1, true);
				break;
			case 'ArrowUp':
				e.preventDefault();
				focusRow(index - 1);
				if (e.shiftKey && selectable) toggleSelected(visualOrder[index - 1] ?? item, index - 1, true);
				break;
			case 'Home':
				e.preventDefault();
				focusRow(0);
				break;
			case 'End':
				e.preventDefault();
				focusRow(visualOrder.length - 1);
				break;
			case 'a':
				if (selectable && (e.metaKey || e.ctrlKey)) {
					e.preventDefault();
					setSelection(new Set(displayedItems.map((i) => i.id)));
				}
				break;
			case 'Escape':
				if (selectedIds.size) {
					e.preventDefault();
					clearSelection();
				}
				break;
		}
	}

	$effect(() => {
		void items;
		expandedId = null;
	});

	// ────────────────────────────────────────────────────────────────────────
	// Mount-stagger key: bumps when dataset identity changes so the
	// {#key mountToken} block remounts and replays the fade. Hover/expand
	// re-renders within the same dataset don't bump it.
	// ────────────────────────────────────────────────────────────────────────
	let mountToken = $state(0);
	let lastIdentity = $state<string>('');

	$effect(() => {
		// Without the animation there's nothing to replay, and bumping the token
		// would tear down and rebuild every row on each sort/filter for nothing.
		if (!animateMount) return;
		const fsig = JSON.stringify(filterValues);
		// NOTE: searchQuery intentionally excluded — search shouldn't replay the cascade.
		const sig = `${items.length}|${String(sortKey)}|${String(sortDir)}|${effectiveViewMode}|${fsig}`;
		if (sig !== lastIdentity) {
			lastIdentity = sig;
			mountToken++;
		}
	});

	// ────────────────────────────────────────────────────────────────────────
	// Helpers
	// ────────────────────────────────────────────────────────────────────────
	function getItemLabel(item: T): string {
		if (columns.length > 0) {
			return getValue(item, columns[0]) || 'Item';
		}
		return 'Item';
	}

	function getBadgeClass(value: string, col: Column<T>): string {
		if (!col.badgeColors) return 'badge-muted';
		return col.badgeColors[value.toLowerCase()] || 'badge-muted';
	}

	function staggerMs(rowIndex: number, colIndex: number): number {
		// Total visible cascade caps at ~1s (cap 600ms stagger + 400ms duration).
		return Math.min((rowIndex * 0.6 + colIndex * 0.4) * 200, 600);
	}

	// ────────────────────────────────────────────────────────────────────────
	// Grouping. `board` is the card renderer with groups as columns, so it
	// forces a grouping on; table and cards render groups as sections.
	// ────────────────────────────────────────────────────────────────────────
	let groupKey = $state('');
	let groupOpen = $state(false);
	let groupInitialized = $state(false);
	$effect(() => {
		if (groupInitialized) return;
		groupInitialized = true;
		const stored = dataGridPrefs.hasGroupBy(entityType)
			? dataGridPrefs.getGroupBy(entityType)
			: defaultGroupBy;
		// A stored key whose column has since gone away must not strand the grid
		// in a grouping the user can no longer see or clear.
		groupKey = groupableCols.some((c) => String(c.key) === stored) ? stored : '';
	});

	function setGroupKey(next: string) {
		groupKey = next;
		dataGridPrefs.setGroupBy(entityType, next);
	}

	const activeGroupCol = $derived(groupableCols.find((c) => String(c.key) === groupKey));

	let collapsedGroups = $state<Set<string>>(new Set());
	function toggleGroup(key: string) {
		const next = new Set(collapsedGroups);
		if (next.has(key)) next.delete(key);
		else next.add(key);
		collapsedGroups = next;
	}

	const groupedItems = $derived.by<{ key: string; items: T[] }[]>(() => {
		const col = activeGroupCol;
		if (!col) return [{ key: '', items: displayedItems }];
		const fallback = col.groupFallback ?? '—';
		const buckets = new Map<string, T[]>();
		for (const item of displayedItems) {
			const keys = col.groupValues ? col.groupValues(item) : [getValue(item, col)];
			const present = keys.filter((k) => !!k);
			for (const key of present.length ? present : [fallback]) {
				const bucket = buckets.get(key);
				if (bucket) bucket.push(item);
				else buckets.set(key, [item]);
			}
		}
		const order = col.groupOrder ?? [];
		const groups = [...buckets.entries()].map(([key, items]) => ({ key, items }));
		if (col.groupSort === 'appearance') {
			// Map keeps insertion order, which is first appearance. The
			// fallback group goes last whatever its rows' order.
			return [...groups.filter((g) => g.key !== fallback), ...groups.filter((g) => g.key === fallback)];
		}
		return groups
			.sort((a, b) => {
				const ai = order.indexOf(a.key);
				const bi = order.indexOf(b.key);
				if (ai !== -1 || bi !== -1) return (ai === -1 ? 999 : ai) - (bi === -1 ? 999 : bi);
				return a.key.localeCompare(b.key);
			});
	});

	const isGrouped = $derived(!!activeGroupCol);

	/**
	 * The rows as they actually appear: group order, collapsed groups omitted.
	 * Keyboard travel and shift-ranges must follow what's on screen — indexing
	 * into the ungrouped data order makes a range from row 1 to row 3 select
	 * whatever happens to sit between them in the underlying array instead.
	 */
	const visualOrder = $derived(
		groupedItems.filter((g) => !collapsedGroups.has(g.key)).flatMap((g) => g.items),
	);
	/**
	 * Where each open group starts in visual order. A row's index is its
	 * group's start plus its place in the group, so a row listed in two
	 * groups (a page in two projects) is two rows to the keyboard, each with
	 * its own index. Used for RowMeta, the stagger and range selection.
	 */
	const groupStart = $derived.by(() => {
		const starts = new Map<string, number>();
		let at = 0;
		for (const g of groupedItems) {
			if (collapsedGroups.has(g.key)) continue;
			starts.set(g.key, at);
			at += g.items.length;
		}
		return starts;
	});

	const isTable = $derived(effectiveViewMode === 'table');
	const isList = $derived(effectiveViewMode === 'list' && !!listRow);
	const isWall = $derived(effectiveViewMode === 'wall');
	/** Cards + a grouping = a board. That is the whole of what Board ever was. */
	const asBoard = $derived(effectiveViewMode === 'grid' && isGrouped);

	// Motion duration, zeroed when the OS asks for reduced motion. Svelte's JS
	// transitions don't honour the media query on their own — the CSS-only
	// `@media (prefers-reduced-motion)` block can't reach them.
	const prefersReducedMotion =
		reducedMotion();
	const motionMs = prefersReducedMotion ? 0 : 180;
</script>

{#snippet arrangeButton()}
	<IconButton icon="mynaui:sort" label="Arrange" haspopup="menu" onclick={showArrange} />
{/snippet}

<div class="datagrid-wrapper" data-density={density}>
	<div class="datagrid-header">
		{#if !phoneArrange || (selectable && selectedItems.length > 0)}
		<div class="datagrid-toolbar">
			{#if selectable && selectedItems.length > 0}
				<!-- Selection takes over the toolbar rather than inserting a bar above
				     the table: an extra row would push every result down the moment you
				     tick a box, and back up again when you untick it. -->
				<span class="bulk-count mono" role="status" aria-live="polite">
					{selectedItems.length} selected
				</span>
				<span class="bulk-sp"></span>
				{#if bulkActions}
					{@render bulkActions(selectedItems, clearSelection)}
				{/if}
				<Button variant="ghost" onclick={clearSelection}>Clear</Button>
			{:else}
			<div class="search-container">
				<SearchField bind:value={searchQuery} bind:input={searchInputEl} placeholder={searchPlaceholder} />
			</div>

			<div class="toolbar-meta">
				{#if showCounts}
				<span class="item-count">
					<!-- Any narrowing counts, not just search. With a filter chip set, the
					     count went on reporting the unfiltered total, so the number
					     contradicted the rows directly beneath it. (In server mode the
					     total IS the narrowed total, so narrowing decides the word.) -->
					{#if filteredCount !== totalCount || (serverMode && isNarrowed)}
						{filteredCount} {filteredCount === 1 ? 'result' : 'results'}
					{:else}
						{totalCount} {totalCount === 1 ? 'item' : 'items'}
					{/if}
				</span>
				{/if}
				{#if filters && filters.length > 0 && availableFilters.length > 0}
					<div class="filter-add">
						<Popover bind:open={addOpen} placement="bottom-end" offset={4}>
							{#snippet trigger({ toggle: triggerToggle })}
								<button
									class="ctrl-btn"
									class:has-active={activeFilterCount > 0}
									onclick={triggerToggle}
									aria-haspopup="menu"
									aria-expanded={addOpen}
									aria-label="Add filter"
									title="Add filter"
								>
									<Icon icon="mynaui:filter" width="16" />
									{#if activeFilterCount > 0}
										<span class="filter-badge" aria-hidden="true">{activeFilterCount}</span>
									{/if}
								</button>
							{/snippet}
							{#snippet children()}
								<div class="add-popover" role="menu">
									{#each availableFilters as def (def.id)}
										<MenuItem label={def.label} onclick={() => pickAddFilter(def)} />
									{/each}
								</div>
							{/snippet}
						</Popover>
					</div>
				{/if}
				{#if groupableCols.length > 0}
					<!-- A menu, not a <select>. The native control paints OS chrome that
					     ignores the app's type and colour entirely, and it can't show a
					     checkmark against the active choice — so the one place the toolbar
					     stated a *value* was the one place that didn't look like the app. -->
					<Popover bind:open={groupOpen} placement="bottom-end" offset={4}>
						{#snippet trigger({ toggle: triggerToggle })}
							<button
								class="menu-btn"
								onclick={triggerToggle}
								aria-haspopup="menu"
								aria-expanded={groupOpen}
							>
								<span class="menu-btn-name">Group:</span>
								<span class="menu-btn-value">{activeGroupCol?.label ?? 'None'}</span>
								<Icon icon="mynaui:chevron-down" width="14" />
							</button>
						{/snippet}
						{#snippet children({ close }: { close: () => void })}
							<div class="menu-popover" role="menu">
								<MenuItem
									role="menuitemradio"
									label="No grouping"
									checked={!activeGroupCol}
									onclick={() => {
										setGroupKey('');
										close();
									}}
								/>
								{#each groupableCols as col (String(col.key))}
									<MenuItem
										role="menuitemradio"
										label={col.label}
										checked={groupKey === String(col.key)}
										onclick={() => {
											setGroupKey(String(col.key));
											close();
										}}
									/>
								{/each}
							</div>
						{/snippet}
					</Popover>
				{/if}
				{#if sortChoices && sortChoices.length > 1 && activeSortChoice}
					<Popover bind:open={sortOpen} placement="bottom-end" offset={4}>
						{#snippet trigger({ toggle: triggerToggle })}
							<button class="menu-btn" onclick={triggerToggle} aria-haspopup="menu" aria-expanded={sortOpen}>
								<span class="menu-btn-name">Sort:</span>
								<span class="menu-btn-value">{activeSortChoice.label}</span>
								<Icon icon="mynaui:chevron-down" width="14" />
							</button>
						{/snippet}
						{#snippet children({ close }: { close: () => void })}
							<div class="menu-popover" role="menu">
								{#each sortChoices as choice (choice.id)}
									<MenuItem
										role="menuitemradio"
										label={choice.label}
										checked={activeSortChoice.id === choice.id}
										onclick={() => {
											setSortChoice(choice.id);
											close();
										}}
									/>
								{/each}
							</div>
						{/snippet}
					</Popover>
				{/if}
				{#if !pinnedMobileTable && availableModes.length > 1}
					<button
						class="ctrl-btn"
						onclick={toggleViewMode}
						aria-label={`Switch view — showing ${VIEW_META[effectiveViewMode].label}`}
						title={VIEW_META[effectiveViewMode].label}
					>
						<Icon icon={VIEW_META[effectiveViewMode].icon} width="16" />
					</button>
				{/if}
				{#if toolbarActions && !pageToolbar.inToolbar}
					{@render toolbarActions()}
				{/if}
			</div>
			{/if}
		</div>
		{/if}


		{#if filters && filters.length > 0}
			<DataGridFilterRail
				{filters}
				{filterValues}
				{asyncOptionsCache}
				{justAddedId}
				onChange={changeFilter}
				onClear={clearFilter}
				onLoadAsync={loadAsyncOptions}
			/>
		{/if}
	</div>

	{#if effectiveLoading}
		<!-- Skeleton rows in the table's own shape: nothing reflows when the data
		     lands, which is the difference between "loading" and "jumping". -->
		<div class="skeleton" role="status" aria-live="polite" aria-label={loadingMessage}>
			{#each Array(6) as _, i}
				<div class="sk-row" style:--sk-delay="{i * 60}ms">
					{#if hasLeadCol}<span class="sk-box"></span>{/if}
					<span class="sk-bar" style:width="{58 - ((i * 7) % 22)}%"></span>
					<span class="sk-bar sk-narrow"></span>
					<span class="sk-bar sk-narrow"></span>
				</div>
			{/each}
		</div>
	{:else if effectiveError}
		<div class="error-state" role="alert">
			<Icon icon="mynaui:danger-circle" width="24" />
			<span>{effectiveError}</span>
			{#if serverMode}
				<Button variant="secondary" onclick={retryServer}>Retry</Button>
			{:else if onRetry}
				<Button variant="secondary" onclick={onRetry}>Retry</Button>
			{/if}
		</div>
	{:else if displayedItems.length === 0 && !isNarrowed}
		<div class="empty-state">
			<Icon icon={emptyIcon} width="32" />
			<p>{emptyMessage}</p>
		</div>
	{:else if displayedItems.length === 0}
		<div class="empty-state">
			<Icon icon="mynaui:search" width="32" />
			{#if searchQuery.trim()}
				<p>No results for "{searchQuery}"</p>
				<Button variant="secondary" onclick={() => (searchQuery = '')}>
					Clear search
				</Button>
			{:else}
				<p>No results match the active filters</p>
			{/if}
		</div>
	{:else if isList && listRow}
		{@const total = displayedItems.length}
		<!-- The List: rows you read. No headers, because each row says what it
		     is in its own words; a group's header is the only heading. -->
		<div
			class="list-view"
			class:sel-on={selectedIds.size > 0}
			bind:this={gridEl}
			in:fly={{ y: 6, duration: motionMs, easing: cubicOut }}
		>
			{#each groupedItems as group (group.key)}
				{@const closed = collapsedGroups.has(group.key)}
				<!-- One group needs no heading: it would only repeat the page's title. -->
				<section class="list-group" class:ungrouped={!isGrouped || groupedItems.length < 2}>
					{#if isGrouped && groupedItems.length > 1}
						<header class="list-group-head">
							<button
								type="button"
								class="list-group-chev"
								class:closed
								onclick={() => toggleGroup(group.key)}
								aria-expanded={!closed}
								aria-label={closed ? `Show ${group.key}` : `Hide ${group.key}`}
							>
								<Icon icon="mynaui:chevron-down" width="14" />
							</button>
							{#if groupHeader}
								{@render groupHeader(group)}
							{:else}
								<span class="list-group-name">{group.key}</span>
							{/if}
							{#if showCounts}<span class="group-count">{group.items.length}</span>{/if}
						</header>
					{/if}
					{#if !closed}
						<ul class="list-rows">
							{#each group.items as item, j (item.id)}
								{@const i = (groupStart.get(group.key) ?? 0) + j}
								<li class="list-item" class:selectable class:selected={selectedIds.has(item.id)}>
									{#if selectable}
										<!-- Beside the row, over its glyph: the row is a button, and a
										     button cannot hold a checkbox. The glyph shows at rest and
										     the box on hover, as in the table. -->
										<input
											type="checkbox"
											class="sel-box list-sel"
											checked={selectedIds.has(item.id)}
											onclick={(e) => toggleSelected(item, i, e.shiftKey)}
											aria-label={`Select ${getItemLabel(item)}`}
										/>
									{/if}
									<button
										type="button"
										class="list-row"
										data-row-id={item.id}
										data-row-index={i}
										onclick={(e) => {
											if (selectable && (e.shiftKey || e.metaKey || e.ctrlKey)) {
												e.preventDefault();
												toggleSelected(item, i, e.shiftKey);
											} else handleRowClick(item);
										}}
										oncontextmenu={rowContextMenu ? (e) => rowContextMenu(item, e) : undefined}
										onkeydown={(e) => handleKeyDown(e, item, i)}
										onfocus={() => (focusedIndex = i)}
										tabindex={focusedIndex === i || (focusedIndex === -1 && i === 0) ? 0 : -1}
										aria-label={`Open ${getItemLabel(item)}`}
									>
										{@render listRow(item, { rowIndex: i, colIndex: 0, total })}
									</button>
									{#if rowActions}
										<!-- Beside the row, not in it: the row is a button, and a
										     button cannot hold another. -->
										<div class="list-row-actions">{@render rowActions(item)}</div>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
				</section>
			{/each}
		</div>
	{:else if isTable}
		{@const total = displayedItems.length}
		<!-- Once anything is selected the boxes stay put: hunting for a checkbox
		     that only exists under the cursor is fine for starting a selection and
		     miserable for extending one. -->
		<div
			class="table-view"
			class:sel-on={selectedIds.size > 0}
			bind:this={gridEl}
			in:fly={{ y: 6, duration: motionMs, easing: cubicOut }}
		>
			<table class="data-table">
				<thead>
					<tr>
						{#if hasLeadCol}
							<th class="sel-col">
								{#if selectable}
									<input
										type="checkbox"
										class="sel-box sel-head"
										checked={allVisibleSelected}
										indeterminate={someVisibleSelected}
										onchange={toggleAllVisible}
										aria-label={allVisibleSelected ? 'Deselect all' : 'Select all'}
									/>
								{/if}
							</th>
						{/if}
						{#each visibleColumns as col}
							{@const isColSortable = sortable && col.sortable !== false}
							{@const isActive = sortKey === col.key}
							<th
								class:hide-mobile={col.hideOnMobile}
								class:sortable={isColSortable}
								class:sorted={isActive}
								style:width={col.width}
								style:min-width={col.minWidth}
								aria-sort={isActive
									? sortDir === 'asc'
										? 'ascending'
										: 'descending'
									: 'none'}
							>
								{#if isColSortable}
									<button type="button" class="th-sort" onclick={() => onHeaderSort(col)}>
										{#if col.icon}
											<Icon icon={col.icon} width="14" />
										{/if}
										<span>{col.label}</span>
										{#if isActive}
											<Icon
												icon={sortDir === 'asc'
													? 'mynaui:chevron-up'
													: 'mynaui:chevron-down'}
												width="12"
											/>
										{/if}
									</button>
								{:else}
									<span class="th-content">
										{#if col.icon}
											<Icon icon={col.icon} width="14" />
										{/if}
										<span>{col.label}</span>
									</span>
								{/if}
							</th>
						{/each}
						{#if rowActions}
							<th class="row-actions-col" aria-label="Actions"></th>
						{/if}
					</tr>
				</thead>
				{#key mountToken}
					<tbody>
						{#each groupedItems as group (group.key)}
							{#if isGrouped}
								<tr class="group-row">
									<td colspan={visibleColumns.length + (hasLeadCol ? 1 : 0) + (rowActions ? 1 : 0)}>
										<button
											class="group-toggle"
											class:closed={collapsedGroups.has(group.key)}
											onclick={() => toggleGroup(group.key)}
											aria-expanded={!collapsedGroups.has(group.key)}
										>
											<Icon icon="mynaui:chevron-down" width="14" class="group-chev" />
											<span class="group-name">{group.key}</span>
											{#if showCounts}<span class="group-count">{group.items.length}</span>{/if}
										</button>
									</td>
								</tr>
							{/if}
							{#if !collapsedGroups.has(group.key)}
						{#each group.items as item, j (item.id)}
							{@const i = (groupStart.get(group.key) ?? 0) + j}
							{@const meta = { rowIndex: i, colIndex: 0, total } as RowMeta}
							<tr
								class="data-row"
								class:expanded={expandedId === item.id}
								class:selected={selectedIds.has(item.id)}
								class:animate-in={animateMount && !!tableRow}
								style:--stagger="{staggerMs(i, 0)}ms"
								data-row-id={item.id}
										data-row-index={i}
								onclick={(e) => {
									// Shift-click extends a selection rather than opening; without
									// this the only way to select a range is one row at a time.
									if (selectable && (e.shiftKey || e.metaKey || e.ctrlKey)) {
										e.preventDefault();
										toggleSelected(item, i, e.shiftKey);
									} else handleRowClick(item);
								}}
								oncontextmenu={rowContextMenu ? (e) => rowContextMenu(item, e) : undefined}
								onkeydown={(e) => handleKeyDown(e, item, i)}
								onfocus={() => (focusedIndex = i)}
								tabindex={focusedIndex === i || (focusedIndex === -1 && i === 0) ? 0 : -1}
								role={selectable ? 'row' : 'button'}
								aria-label={`Open ${getItemLabel(item)}`}
								aria-selected={selectable ? selectedIds.has(item.id) : undefined}
								aria-expanded={expandDetail ? expandedId === item.id : undefined}
							>
								{#if hasLeadCol}
									{@const glyph = rowIcon?.(item)}
									<td class="sel-col">
										<span class="lead" class:has-glyph={!!glyph}>
											{#if glyph}
												<Icon icon={glyph} width="15" class="lead-glyph" />
											{/if}
											{#if selectable}
												<!-- svelte-ignore a11y_click_events_have_key_events a11y_no_noninteractive_element_interactions -->
												<input
													type="checkbox"
													class="sel-box"
													checked={selectedIds.has(item.id)}
													onclick={(e) => {
														e.stopPropagation();
														toggleSelected(item, i, e.shiftKey);
													}}
													aria-label={`Select ${getItemLabel(item)}`}
												/>
											{/if}
										</span>
									</td>
								{/if}
								{#if tableRow}
									{@render tableRow(item, meta)}
								{:else}
									{#each visibleColumns as col, ci}
										<td
											class:hide-mobile={col.hideOnMobile}
											class:numeric={col.format === 'number'}
											class:animate-in={animateMount}
											style:--stagger="{staggerMs(i, ci)}ms"
										>
											{#if col.format === 'badge'}
												{@const value = getValue(item, col)}
												{#if value}
													<span class="badge {getBadgeClass(value, col)}">{value}</span>
												{:else}
													<span class="empty-cell">—</span>
												{/if}
											{:else}
												{@const value = getValue(item, col)}
												{#if value}
													<span class="cell-text">{value}</span>
												{:else}
													<span class="empty-cell">—</span>
												{/if}
											{/if}
										</td>
									{/each}
								{/if}
								{#if rowActions}
									<td class="row-actions-cell">
										<div
											class="row-actions"
											role="presentation"
											onclick={(e) => e.stopPropagation()}
										>
											{@render rowActions(item)}
										</div>
									</td>
								{/if}
							</tr>
							{#if expandDetail && expandedId === item.id}
								<tr class="expand-row">
									<td colspan={visibleColumns.length + (hasLeadCol ? 1 : 0) + (rowActions ? 1 : 0)}>
										{@render expandDetail(item, meta)}
									</td>
								</tr>
							{/if}
						{/each}
							{/if}
						{/each}
					</tbody>
				{/key}
			</table>
		</div>
	{:else if isWall && wallTile}
		<!--
			The Wall. Tiles pack at their natural heights in flowing columns,
			so a tall picture and a one-line spine can sit side by side without
			either being padded to a common row height — which is the whole
			difference from Cards.

			CSS multi-column rather than a measured grid: it is real packing
			with no layout JS, and `break-inside: avoid` is enough to keep a
			tile whole. The cost is that reading order runs down a column
			before across, which is the right trade for a wall you scan rather
			than read.

			Grouping is not expressed here. Nothing is lost today — the Group
			control is already unavailable in server mode, which is how every
			consumer of the Wall currently loads.
		-->
		{@const total = displayedItems.length}
		{#key mountToken}
			<div class="wall" in:fly={{ y: 6, duration: motionMs, easing: cubicOut }}>
				{#each displayedItems as item, i (item.id)}
					{@const meta = { rowIndex: i, colIndex: 0, total } as RowMeta}
					<button
						class="wall-tile"
						data-row-index={i}
						class:animate-in={animateMount}
						style:--stagger="{staggerMs(Math.floor(i / 3), i % 3)}ms"
						onclick={() => handleRowClick(item)}
						oncontextmenu={rowContextMenu ? (e) => rowContextMenu(item, e) : undefined}
						onkeydown={(e) => handleKeyDown(e, item, i)}
						aria-label={`Open ${getItemLabel(item)}`}
					>
						{@render wallTile(item, meta)}
					</button>
				{/each}
			</div>
		{/key}
	{:else}
		{@const total = displayedItems.length}
		{@const cardCols = 4}
		{#key mountToken}
			<div
				class:card-groups={!asBoard}
				class:board={asBoard}
				in:fly={{ y: 6, duration: motionMs, easing: cubicOut }}
			>
			{#each groupedItems as group (group.key)}
				<div class:card-group={!asBoard} class:board-col={asBoard}>
					{#if isGrouped}
						<button
							class="group-toggle"
							class:closed={collapsedGroups.has(group.key)}
							onclick={() => toggleGroup(group.key)}
							aria-expanded={!collapsedGroups.has(group.key)}
						>
							{#if !asBoard}
								<Icon icon="mynaui:chevron-down" width="14" class="group-chev" />
							{/if}
							<span class="group-name">{group.key}</span>
							{#if showCounts}<span class="group-count">{group.items.length}</span>{/if}
						</button>
					{/if}
					{#if !collapsedGroups.has(group.key)}
					<div
						class:card-grid={!asBoard}
						class:board-stack={asBoard}
						style:--grid-min={gridMinWidth}
					>
				{#each group.items as item, j (item.id)}
					{@const i = (groupStart.get(group.key) ?? 0) + j}
					{@const meta = {
						rowIndex: Math.floor(i / cardCols),
						colIndex: i % cardCols,
						total
					} as RowMeta}
					{@const open = !!expandDetail && expandedId === item.id}
					<!-- The cell holds the card and, when it is open, the same
					     expandDetail the table draws. The detail cannot go inside
					     the card: it carries buttons, and the card is a button. -->
					<div
						class="card-cell"
						class:card-open={open}
						animate:flip={{ duration: motionMs, easing: cubicOut }}
					>
						<button
							class="card"
							data-row-index={i}
							class:animate-in={animateMount}
							style:--stagger="{staggerMs(meta.rowIndex, meta.colIndex)}ms"
							onclick={() => handleRowClick(item)}
							oncontextmenu={rowContextMenu ? (e) => rowContextMenu(item, e) : undefined}
							onkeydown={(e) => handleKeyDown(e, item, i)}
							aria-label={`Open ${getItemLabel(item)}`}
							aria-expanded={expandDetail ? open : undefined}
						>
							{#if card}
								{@render card(item, meta)}
							{:else}
								<div class="card-content">
									{#each visibleColumns.slice(0, 2) as col, ci}
										{@const value = getValue(item, col)}
										{#if ci === 0}
											<span class="card-title">{value || '—'}</span>
										{:else if col.format === 'badge' && value}
											<span class="badge {getBadgeClass(value, col)}">{value}</span>
										{:else if value}
											<span class="card-meta">{value}</span>
										{/if}
									{/each}
								</div>
							{/if}
						</button>
						{#if open && expandDetail}
							<div class="card-detail">
								{@render expandDetail(item, meta)}
							</div>
						{/if}
					</div>
				{/each}
					</div>
					{/if}
				</div>
			{/each}
			</div>
		{/key}
	{/if}

	{#if totalPages > 1 && !effectiveLoading && !effectiveError && displayedItems.length > 0}
		<div class="pagination">
			<Button
				variant="secondary"
				disabled={currentPage <= 1 || (serverMode && serverLoading)}
				onclick={() => currentPage--}
			>
				Previous
			</Button>
			{#if serverMode}
				<!-- An honest range: the server knows the true total, so say it. -->
				<span class="page-info">
					{(currentPage - 1) * pageSize + 1}–{Math.min(
						currentPage * pageSize,
						serverTotal
					)} of {serverTotal}
				</span>
			{:else}
				<span class="page-info">{currentPage} / {totalPages}</span>
			{/if}
			<Button
				variant="secondary"
				disabled={currentPage >= totalPages || (serverMode && serverLoading)}
				onclick={() => currentPage++}
			>
				Next
			</Button>
		</div>
	{/if}
</div>

<style>
	.datagrid-wrapper {
		width: 100%;
	}

	/* Header: toolbar (rect family) on top, optional filter chips (pill family) below.
	   The chip rail only renders when ≥1 filter is active. */
	.datagrid-header {
		position: relative;
	}

	.datagrid-toolbar {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		padding: 0.5rem 0;
		/* 34px control + 2 x 8px padding. Pinned because the row swaps between
		   search and selection controls, and everything below it would jump. */
		min-height: 50px;
	}

	.toolbar-meta {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	/* Search: the shared SearchField, given the toolbar's width. */
	.search-container {
		position: relative;
		display: flex;
		align-items: center;
		flex: 1;
		max-width: 360px;
	}

	.item-count {
		font-size: 0.8125rem;
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}

	/* Recovery actions, not calls to action — an outline in the primary colour
	   gave "Clear search" the same weight as a submit button. */
	/* Toolbar control buttons (density, view, filter) — share visual weight */
	.ctrl-btn {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 32px;
		height: 32px;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: all var(--motion-state) ease;
	}

	.ctrl-btn:hover {
		color: var(--color-foreground);
		background: var(--color-background-hover);
	}

	.ctrl-btn.has-active {
		color: var(--color-primary);
	}

	/* Group and Sort: a menu button that names what it sets and states its
	   value, "Group: Project". An icon alone read as a link to the thing it
	   pictured. */
	.menu-btn {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 32px;
		padding: 0 12px;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		font: inherit;
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
		white-space: nowrap;
		cursor: pointer;
		transition: background-color var(--motion-state) ease;
	}
	.menu-btn:hover,
	.menu-btn[aria-expanded='true'] {
		background: var(--color-background-hover);
	}
	.menu-btn-value {
		color: var(--color-foreground);
	}

	/* Menu shared by the group and sort controls. Same surface and shadow as the
	   context menu, so every menu in the app is one look. */
	.menu-popover {
		min-width: 170px;
		display: flex;
		flex-direction: column;
		padding: 0.25rem;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-float);
	}
	/* Filter add: button + popover wrapper */
	.filter-add {
		position: relative;
	}

	.filter-badge {
		position: absolute;
		top: -6px;
		right: -6px;
		min-width: 16px;
		height: 16px;
		padding: 0 4px;
		display: flex;
		align-items: center;
		justify-content: center;
		font-size: 10px;
		font-weight: 600;
		line-height: 1;
		color: var(--color-surface);
		background: var(--color-primary);
		border-radius: var(--radius-full);
		box-sizing: border-box;
		aspect-ratio: 1;
		box-shadow: 0 0 0 1.5px var(--color-background, #fff);
		pointer-events: none;
	}

	.add-popover {
		min-width: 180px;
		display: flex;
		flex-direction: column;
		padding: 0.25rem;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-float);
	}

	/* States */
	.loading-state,
	.error-state,
	.empty-state {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 0.75rem;
		padding: 3rem 2rem;
		color: var(--color-foreground-muted);
	}

	.loading-state :global(svg) {
		animation: virtues-spin 1s linear infinite;
	}

	.empty-state :global(svg) {
		opacity: 0.5;
	}

	.empty-state p {
		margin: 0;
		font-size: 0.875rem;
	}

	/* Diagonal stagger fade */
	@keyframes diag-fade {
		from { opacity: 0; }
		to { opacity: 1; }
	}

	.data-row.animate-in,
	td.animate-in,
	.card.animate-in {
		animation: diag-fade 400ms ease-out both;
		animation-delay: var(--stagger, 0ms);
	}

	@media (prefers-reduced-motion: reduce) {
		.data-row.animate-in,
		td.animate-in,
		.card.animate-in {
			animation: none;
		}
	}

	/* ============================================
	   TABLE VIEW
	   ============================================ */
	.table-view {
		padding-top: 0.625rem;
		/* The shell clips overflow (fixed, overflow:hidden); when the visible
		   columns' min-widths exceed a phone viewport the table must scroll
		   sideways within its own container, not get cut off. */
		overflow-x: auto;
		-webkit-overflow-scrolling: touch;
	}

	.data-table {
		width: 100%;
		border-collapse: collapse;
		/* 13.5px. Was 12px — caption size doing primary-content work, which
		   consumers were already overriding to 13px in their own cells. */
		font-size: 0.84375rem;
		font-variant-numeric: tabular-nums;
	}

	/* Header carries a single hairline, not a fill AND a rule. The label takes
	   the app's mono eyebrow treatment so it reads as a column name rather than
	   as a first row of data. */
	th {
		text-align: left;
		font-family: var(--font-mono);
		font-weight: 400;
		font-size: 0.65625rem;
		color: var(--color-foreground-subtle);
		padding: 0.5rem 0.75rem;
		white-space: nowrap;
		border-bottom: 1px solid var(--color-border);
		/* Pinned: past a screenful of rows, a header that scrolls away turns
		   every column into a guess. It needs an opaque fill to cover the rows
		   sliding under it — but the fill should be the PAGE's colour, so the
		   header reads as clear and only its rule shows. That is `--color-page`,
		   what the main card paints; on a theme whose page differs from
		   `--surface`, a surface fill draws a band across every table. */
		position: sticky;
		top: 0;
		z-index: 2;
		background: var(--color-page);
	}

	td.numeric { text-align: right; font-variant-numeric: tabular-nums; }

	/* Column icons are sized for the old 12px sans label; bring them down to
	   the eyebrow's optical size. */
	.th-content :global(svg),
	.th-sort :global(svg) {
		width: 12px;
		height: 12px;
	}

	/* First/last cells keep their natural cell padding so table content
	   has a small horizontal inset from the wrapper edges, while the
	   toolbar above stays flush. */

	.th-content,
	.th-sort {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
	}

	.th-sort {
		font: inherit;
		color: inherit;
		background: transparent;
		border: none;
		padding: 0;
		cursor: pointer;
		border-radius: var(--radius-sm);
	}

	th.sortable:hover .th-sort,
	th.sorted .th-sort {
		color: var(--color-foreground);
	}

	.th-content :global(svg),
	.th-sort :global(svg) {
		opacity: 0.7;
		flex-shrink: 0;
	}

	td {
		padding: 0.625rem 0.75rem;
		color: var(--color-foreground);
		vertical-align: middle;
	}


	/* Separators are real borders now. As ::after overlays they sat inside the
	   row box, so the hover wash painted over them and the grid lines dropped
	   out as the pointer moved down the table.
	   The border must sit on the row, not on td: cells come from consumer
	   `tableRow` snippets and carry the *consumer's* Svelte scope hash, so a
	   `td` rule here would never match them. `border-collapse: collapse` paints
	   the row border full width, and a border draws above its own background,
	   so the hover wash can no longer erase it. */
	.data-row {
		cursor: pointer;
		position: relative;
		border-bottom: 1px solid var(--color-border);
		transition: background-color 0.1s ease;
	}

	.data-row:hover {
		background: color-mix(in srgb, var(--wash-ink) 3.5%, transparent);
	}

	.data-row:focus-visible {
		background: color-mix(in srgb, var(--wash-ink) 3.5%, transparent);
	}

	.cell-text {
		color: var(--color-foreground);
	}

	/* Density: compact */
	.datagrid-wrapper[data-density='compact'] th,
	.datagrid-wrapper[data-density='compact'] td {
		padding-top: 0.3125rem;
		padding-bottom: 0.3125rem;
	}

	.datagrid-wrapper[data-density='compact'] .data-table {
		font-size: 0.78125rem;
	}

	.datagrid-wrapper[data-density='compact'] .card-grid {
		gap: 0.5rem;
	}

	/* ============================================
	   SELECTION + ROW ACTIONS
	   ============================================ */
	/* One column, two jobs. The row's type glyph is what's there at rest; the
	   checkbox replaces it under the cursor. A dedicated checkbox column spends
	   permanent width on a control that is empty most of the time, and pushes
	   every row's real content in by the same amount.
	   Flush left — the table's first column should start where the table does. */
	.sel-col { width: 30px; padding: 0 0.5rem 0 0; text-align: left; }
	.lead {
		display: inline-grid;
		place-items: center;
		width: 16px;
		height: 16px;
		vertical-align: middle;
	}
	/* Stacked, not swapped: both occupy the same cell so nothing moves when the
	   visible one changes. */
	.lead > :global(*) { grid-area: 1 / 1; }
	.lead :global(.lead-glyph) {
		color: var(--color-foreground-subtle);
		transition: opacity 0.1s ease;
		/* Decoration only. Stacked over the checkbox it would otherwise take the
		   click — `opacity: 0` hides an element, it does not excuse it from
		   hit-testing — so ticking a box opened the row instead. */
		pointer-events: none;
	}
	/* With a glyph behind it the box is hidden until wanted; with no glyph there
	   is nothing to reveal, so it stays put. */
	.lead.has-glyph .sel-box { opacity: 0; transition: opacity 0.1s ease; }
	.data-row:hover .lead.has-glyph .sel-box,
	.data-row:focus-within .lead.has-glyph .sel-box,
	.sel-on .lead.has-glyph .sel-box { opacity: 1; }
	.data-row:hover .lead.has-glyph :global(.lead-glyph),
	.data-row:focus-within .lead.has-glyph :global(.lead-glyph),
	.sel-on .lead.has-glyph :global(.lead-glyph) { opacity: 0; }
	/* Select-all is the one control with no glyph to hide behind, so it appears
	   when the pointer is anywhere in the table rather than never. */
	.sel-head { opacity: 0; transition: opacity 0.1s ease; }
	.table-view:hover .sel-head,
	.sel-head:focus-visible,
	.sel-on .sel-head { opacity: 1; }
	/* No hover to reveal anything with. Keep the glyph — it's the fastest way to
	   read a list — and make select-all the way in: tapping it turns every box
	   on via .sel-on, and clearing turns them back off. */
	@media (hover: none) {
		.sel-head { opacity: 1; }
	}
	/* Custom control rather than accent-color on the native widget: the platform
	   checkbox is a different shape, weight and blue in every theme, and it was
	   the one element on the page that didn't belong to the app. The real input
	   is still underneath — only its painting is replaced — so focus, keyboard
	   and screen readers are untouched. */
	.sel-box {
		appearance: none;
		-webkit-appearance: none;
		width: 14px;
		height: 14px;
		margin: 0;
		flex: none;
		display: inline-grid;
		place-content: center;
		vertical-align: middle;
		border: 1.5px solid var(--color-border-strong, var(--color-border));
		border-radius: var(--radius-sm);
		background: var(--color-surface);
		cursor: pointer;
		transition: background-color var(--motion-exit) ease, border-color var(--motion-exit) ease;
	}
	.sel-box::before {
		content: '';
		width: 9px;
		height: 9px;
		transform: scale(0);
		transition: transform var(--motion-exit) cubic-bezier(0.2, 0.7, 0.3, 1);
		background: var(--color-background);
		clip-path: polygon(14% 44%, 0 65%, 50% 100%, 100% 16%, 80% 0%, 43% 62%);
	}
	.sel-box:hover { border-color: var(--color-foreground-subtle); }
	.sel-box:checked,
	.sel-box:indeterminate {
		background: var(--color-foreground);
		border-color: var(--color-foreground);
	}
	.sel-box:checked::before { transform: scale(1); }
	/* Indeterminate reuses the mark box as a dash — one shape, two states. */
	.sel-box:indeterminate::before {
		transform: scale(1);
		clip-path: inset(42% 8% 42% 8%);
	}
	@media (prefers-reduced-motion: reduce) {
		.sel-box, .sel-box::before { transition: none; }
	}
	.data-row.selected {
		background: color-mix(in srgb, var(--color-primary) 8%, transparent);
	}
	.data-row.selected:hover {
		background: color-mix(in srgb, var(--color-primary) 12%, transparent);
	}

	/* Trailing controls: present in the DOM at all times for keyboard reach,
	   revealed on hover so they don't add permanent visual noise. */
	.row-actions-col { width: 40px; }
	.row-actions-cell { padding: 0 0.5rem 0 0; text-align: right; }
	.row-actions {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		opacity: 0;
		transition: opacity var(--motion-exit) ease;
	}
	.data-row:hover .row-actions,
	.data-row:focus-within .row-actions { opacity: 1; }
	@media (hover: none) {
		.row-actions { opacity: 1; }
	}

	.bulk-count { font-size: 0.75rem; color: var(--color-foreground); white-space: nowrap; }
	.bulk-sp { flex: 1; }
	/* ============================================
	   SKELETON
	   ============================================ */
	.skeleton { display: flex; flex-direction: column; padding-top: 0.75rem; }
	.sk-row {
		display: flex;
		align-items: center;
		gap: 14px;
		padding: 0.62rem 0.75rem 0.62rem 0;
		border-bottom: 1px solid var(--color-border);
	}
	.sk-box, .sk-bar {
		display: block;
		height: 9px;
		border-radius: var(--radius-sm);
		background: linear-gradient(
			90deg,
			var(--color-surface-elevated) 0%,
			color-mix(in srgb, var(--color-foreground) 8%, var(--color-surface-elevated)) 50%,
			var(--color-surface-elevated) 100%
		);
		background-size: 200% 100%;
		animation: sk-sweep 1.4s ease-in-out infinite;
		animation-delay: var(--sk-delay, 0ms);
	}
	.sk-box { width: 14px; height: 14px; border-radius: var(--radius-sm); flex: none; }
	.sk-narrow { width: 68px; flex: none; }
	@keyframes sk-sweep {
		from { background-position: 200% 0; }
		to { background-position: -200% 0; }
	}
	@media (prefers-reduced-motion: reduce) {
		.sk-box, .sk-bar { animation: none; }
	}

	/* ============================================
	   GROUPING
	   ============================================ */
	/* One control, one look, in all three renderers: a disclosure, the group's
	   value, and its count. In a board it becomes the column head. */
	.group-toggle {
		display: flex;
		align-items: center;
		gap: 7px;
		width: 100%;
		padding: 0.35rem 0.1rem;
		border: none;
		background: transparent;
		color: var(--color-foreground-muted);
		font: inherit;
		font-size: 0.78125rem;
		font-weight: 600;
		text-align: left;
		cursor: pointer;
	}
	.group-toggle:hover { color: var(--color-foreground); }
	.group-toggle :global(.group-chev) {
		color: var(--color-foreground-subtle);
		transition: transform var(--motion-state) ease;
		flex-shrink: 0;
	}
	.group-toggle.closed :global(.group-chev) { transform: rotate(-90deg); }
	/* List view */
	.list-view {
		padding-top: 1.5rem;
	}
	.list-group {
		margin-bottom: 2.5rem;
	}
	.list-group.ungrouped {
		margin-bottom: 0;
	}
	.list-group-head {
		position: relative;
		display: flex;
		align-items: baseline;
		gap: 0.75rem;
		padding-bottom: 0.5rem;
		margin-bottom: 0.25rem;
		border-bottom: 1px solid var(--color-border);
	}
	/* The chevron hangs in the margin and shows on hover, so a group header
	   reads as a heading until you reach for it. */
	.list-group-chev {
		position: absolute;
		left: -1.75rem;
		top: 0.25rem;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 1.5rem;
		height: 1.5rem;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--color-foreground-subtle);
		opacity: 0;
		cursor: pointer;
		transition: opacity var(--motion-exit) ease, transform var(--motion-state) ease;
	}
	.list-group-head:hover .list-group-chev,
	.list-group-chev:focus-visible,
	.list-group-chev.closed {
		opacity: 1;
	}
	.list-group-chev.closed {
		transform: rotate(-90deg);
	}
	.list-group-name {
		font-family: var(--font-serif);
		font-size: var(--md-h2-size);
		color: var(--color-foreground);
	}
	.list-rows {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	/* One rule per group, under its heading; rows are set apart by space and
	   a fill under the pointer, not a line each. */
	.list-item {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		border-radius: var(--radius-md);
	}
	/* The row with keyboard focus takes the hover tint: there are no focus
	   rings, so the tint is how you see where you are. */
	.list-item:hover,
	.list-item:has(.list-row:focus-visible) {
		background: color-mix(in srgb, var(--wash-ink) 4%, transparent);
	}
	.list-row {
		display: block;
		flex: 1 1 auto;
		min-width: 0;
		padding: 0.75rem 0.5rem;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		text-align: left;
		color: inherit;
		cursor: pointer;
	}
	.list-item.selectable {
		position: relative;
	}
	.list-item.selected {
		background: color-mix(in srgb, var(--color-primary) 8%, transparent);
	}
	/* Over ListRow's 16px glyph: the row's padding plus the glyph's own top
	   margin, centered in the glyph's box. */
	.list-sel {
		position: absolute;
		z-index: 1;
		left: calc(0.5rem + 1px);
		top: calc(0.75rem + 0.25rem + 1px);
		opacity: 0;
		transition: opacity 0.1s ease;
	}
	.list-item.selectable:hover .list-sel,
	.list-item.selectable:focus-within .list-sel,
	.sel-on .list-sel {
		opacity: 1;
	}
	.list-item.selectable:hover :global(.row-icon),
	.list-item.selectable:focus-within :global(.row-icon),
	.sel-on .list-item :global(.row-icon) {
		opacity: 0;
	}
	@media (hover: none) {
		.list-sel {
			display: none;
		}
	}
	.list-row-actions {
		flex: none;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding-right: 0.5rem;
	}
	@media (max-width: 768px) {
		.list-group-chev {
			position: static;
			opacity: 1;
		}
	}

	.group-count {
		font-family: var(--font-mono);
		font-size: 0.625rem;
		font-weight: 400;
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-subtle);
		background: var(--color-surface-elevated);
		border-radius: var(--radius-sm);
		padding: 1px 6px;
	}

	.group-row td {
		padding: 0.55rem 0.75rem 0.15rem 0;
		border-bottom: none;
		background: transparent;
	}
	/* The first group head sits directly under the column head; later ones need
	   air so the groups read as separate blocks. */
	.group-row:not(:first-child) td { padding-top: 1.25rem; }

	.card-groups { display: flex; flex-direction: column; gap: 1.25rem; padding-top: 0.75rem; }
	.card-group { display: flex; flex-direction: column; gap: 0.35rem; }

	/* Board: the card renderer with the groups laid out as columns. */
	.board {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
		gap: 0.85rem;
		padding-top: 1rem;
		align-items: start;
		overflow-x: auto;
	}
	.board-col { display: flex; flex-direction: column; gap: 0.5rem; min-width: 0; }
	.board-stack { display: flex; flex-direction: column; gap: 0.5rem; }

	/* ============================================
	   CARD GRID VIEW
	   ============================================ */
	/* Dense, for an open card's full-width detail: sparse placement would push
	   the cards after it below the detail and leave holes in its row. With
	   every item one cell wide, dense and sparse place alike. */
	.card-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--grid-min, 200px), 1fr));
		grid-auto-flow: row dense;
		gap: 0.75rem;
		padding-top: 1rem;
	}

	/* ── The Wall ─────────────────────────────────────────────────────────
	   Columns, not a grid: tiles keep their own heights and pack. */
	.wall {
		columns: 3;
		column-gap: 0.75rem;
		padding-top: 1rem;
	}

	.wall-tile {
		display: block;
		width: 100%;
		/* A tile must not be split across a column break — half a bookmark at
		   the foot of one column is worse than a shorter column. */
		break-inside: avoid;
		margin-bottom: 0.75rem;
		padding: 0;
		background: transparent;
		border: none;
		text-align: left;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}

	@media (max-width: 900px) {
		.wall {
			columns: 2;
		}
	}

	@media (max-width: 560px) {
		.wall {
			columns: 1;
		}
	}

	/* A card's cell in the grid. It stretches to the row like the card did, and
	   the card fills it, so a row of cards still shares one height. */
	.card-cell {
		display: flex;
		flex-direction: column;
	}

	.card-cell > .card {
		flex: 1 1 auto;
	}

	/* Open, the cell steps aside so the card keeps its column and the detail
	   takes the whole next row, directly under it. A cell with no box gives
	   flip nothing to move, so an open card skips the reorder animation. */
	.card-cell.card-open {
		display: contents;
	}

	.card-detail {
		grid-column: 1 / -1;
	}

	.card {
		display: flex;
		flex-direction: column;
		align-items: stretch;
		padding: 0;
		background: transparent;
		border: none;
		border-radius: 0;
		cursor: pointer;
		text-align: left;
		width: 100%;
		font: inherit;
		color: inherit;
	}

	/* The default card body. `.card` itself stays an unstyled button because
	   consumers passing a `card` snippet draw their own surface inside it —
	   giving the button a border would double it. So the surface lives here,
	   which only the built-in branch renders. Left-aligned: these are records,
	   and centred text makes ragged columns of them. */
	.card-content {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 0.3rem;
		text-align: left;
		width: 100%;
		height: 100%;
		padding: 0.85rem 0.9rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		transition: background-color var(--motion-exit) ease, border-color var(--motion-exit) ease;
	}

	.card:hover .card-content {
		background: var(--color-background-hover);
		border-color: var(--color-border-strong, var(--color-border));
	}

	.card-title {
		font-weight: 550;
		font-size: 0.875rem;
		color: var(--color-foreground);
		line-height: 1.35;
		/* Long names must not stretch the column or run to five lines. */
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.card-meta {
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}

	/* ============================================
	   SHARED STYLES
	   Badge classes are defined globally in app.css
	   ============================================ */

	.empty-cell {
		color: var(--color-foreground-subtle);
	}

	/* Expand detail row */
	.data-row.expanded td {
		background: var(--color-background-hover);
	}
	.expand-row td {
		padding: 0;
		border-bottom: 1px solid var(--color-border, #e5e7eb);
	}

	/* Pagination */
	.pagination {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 1rem;
		padding: 0.75rem 0;
	}

	.page-info {
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
	}

	/* Responsive */
	.hide-mobile {
		display: table-cell;
	}

	@media (max-width: 768px) {
		.hide-mobile {
			display: none;
		}

		.card-grid {
			grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
		}
	}
</style>
