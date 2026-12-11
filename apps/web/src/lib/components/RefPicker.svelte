<script lang="ts">
	/**
	 * RefPicker: find a record with a search box of its own.
	 *
	 * For places with no text to type a query into: a task's home and what
	 * it is also about, what a project holds, a PDF highlight's page. The
	 * results are the `@` list every mention draws (MentionList): the same
	 * groups, sliding highlight and card beside the highlighted row, here
	 * with every row of every group in a list that scrolls. A page's `@` is
	 * MentionMenu, which reads the query typed in the page, and the chat
	 * composer's is ComposerMentions.
	 *
	 * A query that spells a web address offers it as a link at the top.
	 * In multi mode a pick ticks a row, and the footer adds what is ticked.
	 *
	 * Uses: GET /api/pages/search/refs (through lib/mentions/search.ts).
	 * Uses the floating UI system for dismiss handling when positioned.
	 */

	import MentionList from '$lib/components/MentionList.svelte';
	import Button from '$lib/components/Button.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { onMount } from 'svelte';
	import { fade } from '$lib/utils/transitions';
	import { FloatingContent, useClickOutside, useEscapeKey } from '$lib/floating';
	import type { VirtualAnchor } from '$lib/floating';
	import { inComposition } from '$lib/utils/ime';
	import type { RefSearchResult } from '$lib/api/client';
	import type { MentionRow } from '$lib/mentions/menu';

	/** Entity result from the API */
	export type EntityResult = RefSearchResult;

	interface FooterAction {
		label: string;
		icon: string;
		action: () => void;
		variant?: 'default' | 'destructive';
	}

	interface Props {
		/** Selection mode */
		mode?: 'single' | 'multi';
		/** Called when an entity is selected (single mode) */
		onSelect?: (entity: EntityResult) => void;
		/** Called when selection is confirmed (multi mode) */
		onSelectMultiple?: (entities: EntityResult[]) => void;
		/**
		 * Called when the picker closes. Closed with nothing picked (Escape, a
		 * click outside), it is handed what was typed in its search box, which
		 * a page's `@` puts back after the `@`: the box takes the keyboard as
		 * the picker opens, so what the person typed went there.
		 */
		onClose: (typed?: string) => void;
		/** Filter to specific entity types */
		entityTypes?: string[];
		/** Results to leave out (already chosen), by id or by route */
		excludeIds?: string[];
		/** Keep only results this returns true for (runs after the type/id filters) */
		filter?: (entity: EntityResult) => boolean;
		/** Position for fixed positioning (optional) */
		position?: { x: number; y: number };
		/** Placeholder text */
		placeholder?: string;
		/** Keep picker open after single select (for adding multiple items) */
		keepOpen?: boolean;
		/** Pre-fill the search input (e.g. for editing an existing link) */
		initialQuery?: string;
		/** Optional action button in the footer (e.g. "Remove Link") */
		footerAction?: FooterAction;
	}

	let {
		mode = 'single',
		onSelect,
		onSelectMultiple,
		onClose,
		entityTypes,
		excludeIds = [],
		filter,
		position,
		placeholder = 'Search',
		keepOpen = false,
		initialQuery = '',
		footerAction
	}: Props = $props();

	// The input keeps the focus and says which row the arrows have reached,
	// as a combobox does, so a screen reader reads each row as it is reached.
	const uid = $props.id();
	const LIST_ID = `${uid}-results`;

	let query = $state(initialQuery);
	let selectedItems = $state<EntityResult[]>([]);
	let inputEl: HTMLInputElement | null = $state(null);
	let pickerEl: HTMLDivElement | null = $state(null);
	let list: ReturnType<typeof MentionList> | null = $state(null);
	/** The row the arrows have reached, by its element's id. */
	let activeOption = $state<string | null>(null);

	// Convert position to virtual anchor for Floating UI (when position is provided)
	const virtualAnchor = $derived<VirtualAnchor | null>(
		position ? { x: position.x, y: position.y, width: 0, height: 0 } : null
	);

	// Use hooks for dismiss behavior (wrap callbacks to capture current values)
	useClickOutside(
		() => [pickerEl],
		() => onClose(query),
		() => true
	);
	useEscapeKey(() => onClose(query), () => true);

	/** The type, id and caller filters, in that order. The server is also asked for the types alone. */
	function keepResult(r: EntityResult): boolean {
		if (entityTypes?.length && !entityTypes.includes(r.entity_type)) return false;
		if (excludeIds.includes(r.id) || excludeIds.includes(r.url)) return false;
		return filter ? filter(r) : true;
	}

	/** The search's row for a list row; a web address becomes a link result. */
	function resultOf(row: MentionRow): EntityResult {
		return row.result ?? { id: `url:${row.url}`, name: row.name, entity_type: 'url', icon: row.icon, url: row.url };
	}

	function isSelected(item: EntityResult): boolean {
		return selectedItems.some((i) => i.id === item.id);
	}

	onMount(() => {
		inputEl?.focus();
	});

	function handleKeydown(e: KeyboardEvent) {
		if (inComposition(e)) return;
		// Only handle events if focus is within the picker or on its input
		const target = e.target as HTMLElement;
		const isWithinPicker = pickerEl?.contains(target) || target === inputEl;
		if (!isWithinPicker || !list) return;

		// Escape is handled by useEscapeKey hook. Enter picks the highlighted
		// row, which is also the row Tab reached: a row takes the highlight
		// as it takes the focus.
		if (e.key === 'ArrowDown') {
			e.preventDefault();
			list.move(1);
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			list.move(-1);
		} else if (e.key === 'Enter') {
			e.preventDefault();
			list.pick();
		}
	}

	function handlePick(row: MentionRow) {
		const item = resultOf(row);
		if (mode === 'single') {
			onSelect?.(item);
			if (!keepOpen) {
				onClose();
			}
		} else if (isSelected(item)) {
			selectedItems = selectedItems.filter((i) => i.id !== item.id);
		} else {
			selectedItems = [...selectedItems, item];
		}
	}

	function handleConfirm() {
		if (selectedItems.length > 0) {
			onSelectMultiple?.(selectedItems);
		}
		onClose();
	}
</script>

<svelte:window on:keydown={handleKeydown} />

{#snippet pickerContent()}
	<div class="search-row">
		<Icon icon="mynaui:search" width="14" />
		<input
			bind:this={inputEl}
			bind:value={query}
			type="text"
			{placeholder}
			class="search-input"
			role="combobox"
			aria-label={placeholder}
			aria-autocomplete="list"
			aria-expanded="true"
			aria-controls={LIST_ID}
			aria-activedescendant={activeOption ?? undefined}
		/>
	</div>

	<div class="results">
		<MentionList
			bind:this={list}
			{query}
			id={LIST_ID}
			label="Results"
			kinds={entityTypes?.length ? entityTypes : undefined}
			keep={keepResult}
			dates={false}
			all
			peeks={!!virtualAnchor}
			checked={mode === 'multi' ? (row) => isSelected(resultOf(row)) : undefined}
			maxHeight="280px"
			onPick={handlePick}
			onHighlight={(_, optionId) => (activeOption = optionId)}
		/>
	</div>

	{#if (mode === 'multi' && selectedItems.length > 0) || footerAction}
		<div class="footer">
			{#if mode === 'multi' && selectedItems.length > 0}
				<span class="selection-count">{selectedItems.length} selected</span>
				<Button variant="primary" onclick={handleConfirm}>
					Add selected
				</Button>
			{:else if footerAction}
				<Button
					variant={footerAction.variant === 'destructive' ? 'danger' : 'ghost'}
					class="ml-auto"
					icon={footerAction.icon}
					onclick={footerAction.action}
				>
					{footerAction.label}
				</Button>
			{/if}
		</div>
	{/if}
{/snippet}

{#if virtualAnchor}
	<!-- Fixed positioning mode (when position prop is provided) -->
	<FloatingContent
		anchor={virtualAnchor}
		options={{ placement: 'bottom-start', offset: 4, flip: true, shift: true, padding: 8 }}
		class="entity-picker-container"
	>
		<div
			bind:this={pickerEl}
			class="entity-picker floating"
		>
			{@render pickerContent()}
		</div>
	</FloatingContent>
{:else}
	<!-- Absolute positioning mode (default, relative to parent) -->
	<div
		bind:this={pickerEl}
		class="entity-picker"
		in:fade
		out:fade
	>
		{@render pickerContent()}
	</div>
{/if}

<style>
	/* FloatingContent wrapper styles */
	:global(.entity-picker-container) {
		--z-floating: calc(var(--z-overlay) + 1);
		padding: 0;
		background: transparent;
		border: none;
		box-shadow: none;
	}

	/* The page's `@` menu's surface, with a search box over the list. Nothing
	   clips here, so the card beside the highlighted row can show. */
	.entity-picker {
		position: absolute;
		bottom: 100%;
		left: 0;
		margin-bottom: 8px;
		width: 344px;
		max-width: calc(100vw - 16px);
		box-sizing: border-box;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		box-shadow: var(--shadow-float);
		z-index: var(--z-overlay);
	}

	.entity-picker.floating {
		position: static;
		margin-bottom: 0;
	}

	.search-row {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 10px 12px;
		border-bottom: 1px solid var(--color-border);
		color: var(--color-foreground-muted);
	}

	.search-input {
		flex: 1;
		border: none;
		background: none;
		outline: none;
		font-size: var(--chrome-label-font-size);
		color: var(--color-foreground);
	}

	.search-input::placeholder {
		color: var(--color-foreground-subtle);
	}

	.results {
		padding: 4px;
	}

	.footer {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 12px;
		border-top: 1px solid var(--color-border);
	}

	.selection-count {
		flex: 1;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
</style>
