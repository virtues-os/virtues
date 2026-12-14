<script lang="ts">
	import MenuItem from '$lib/components/MenuItem.svelte';
	import SearchField from '$lib/components/SearchField.svelte';
	import { contextMenu, searchRows, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { inComposition } from '$lib/utils/ime';
	import { onMount, onDestroy } from 'svelte';
	// One gliding fill for the rows (lib/actions/glide): the row under the
	// pointer, or the one a search reached from the keyboard. The rows are
	// MenuItem's, so the context menu's own settings fit.
	import { glide, MENU_GLIDE } from '$lib/actions/glide';

	interface Props {
		item: ContextMenuItem;
		parentRect: DOMRect | null;
	}

	let { item, parentRect }: Props = $props();

	let submenuRef = $state<HTMLElement | null>(null);
	let position = $state({ x: 0, y: 0 });
	let openDirection = $state<'right' | 'left'>('right');

	// A searchable submenu (`item.search`): a field above the rows. The field
	// takes the focus as the submenu opens, so typing is a query at once, and
	// its arrows and Enter work the rows through `active`.
	let query = $state('');
	let field = $state<HTMLInputElement | null>(null);
	/** The row the arrows have reached; -1 for none. */
	let active = $state(-1);
	const rows = $derived(searchRows(item, query));
	/** The lit row: the field's own in a searchable submenu, else the one the menu's keys reached (`keys.ts`). */
	const reached = $derived(item.search ? active : contextMenu.submenuFocusedIndex);
	const rowId = (index: number) => `context-submenu-row-${index}`;
	/** Where the focus was before the field took it. */
	let focusBefore: HTMLElement | null = null;

	onMount(() => {
		if (!item.search) return;
		focusBefore = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		field?.focus({ preventScroll: true });
	});

	/** Give the focus back, if the field still has it or nothing does. */
	function returnFocus() {
		const now = document.activeElement;
		const ours = !now || now === document.body || now === field;
		if (ours && focusBefore?.isConnected) focusBefore.focus({ preventScroll: true });
		focusBefore = null;
	}
	onDestroy(returnFocus);

	// Typing starts over on the best match. An empty field reaches no row,
	// so Enter there cannot pick one unseen.
	$effect(() => {
		active = query.trim() && rows.length ? 0 : -1;
	});

	// A query typed keeps the submenu open while the pointer wanders
	// (`submenuHeld` in the store).
	$effect(() => {
		contextMenu.submenuHeld = !!query;
		return () => {
			contextMenu.submenuHeld = false;
		};
	});

	$effect(() => {
		if (reached >= 0) document.getElementById(rowId(reached))?.scrollIntoView({ block: 'nearest' });
	});

	/** The next row that can be chosen from `active`, wrapping; -1 for none. */
	function step(by: 1 | -1): number {
		const n = rows.length;
		for (let i = 1; i <= n; i++) {
			const at = (((active < 0 && by < 0 ? n : active) + by * i) % n + n) % n;
			if (!rows[at].disabled) return at;
		}
		return -1;
	}

	function onFieldKeydown(e: KeyboardEvent) {
		if (inComposition(e)) return;
		switch (e.key) {
			case 'ArrowDown':
				active = step(1);
				break;
			case 'ArrowUp':
				active = step(-1);
				break;
			case 'Tab':
				active = step(e.shiftKey ? -1 : 1);
				break;
			case 'Enter':
				if (rows[active]) handleItemClick(rows[active]);
				break;
			case 'Escape':
				returnFocus();
				contextMenu.closeSubmenu();
				break;
			case 'ArrowLeft':
				// Left closes the submenu only when there is no text to move through.
				if (query) return;
				returnFocus();
				contextMenu.closeSubmenu();
				break;
			default:
				return;
		}
		e.preventDefault();
		e.stopPropagation();
	}

	// Calculate submenu position
	$effect(() => {
		if (!parentRect || !submenuRef) return;
		// The results change the submenu's height, so it is placed again.
		void rows.length;

		const submenuRect = submenuRef.getBoundingClientRect();
		const viewportWidth = window.innerWidth;
		const viewportHeight = window.innerHeight;
		const padding = 8;

		let x: number;
		let y: number;

		// Try to position to the right first
		if (parentRect.right + submenuRect.width + padding <= viewportWidth) {
			x = parentRect.right - 4; // Slight overlap
			openDirection = 'right';
		} else {
			// Position to the left
			x = parentRect.left - submenuRect.width + 4;
			openDirection = 'left';
		}

		// Vertical position - align with the parent item
		y = parentRect.top;

		// Adjust if overflowing bottom
		if (y + submenuRect.height + padding > viewportHeight) {
			y = viewportHeight - submenuRect.height - padding;
		}

		// Ensure minimum y position
		if (y < padding) {
			y = padding;
		}

		position = { x, y };
	});

	function handleItemClick(subItem: ContextMenuItem) {
		if (subItem.disabled || subItem.submenu) return;
		returnFocus();
		contextMenu.executeAction(subItem);
	}

	// Leaving the submenu closes it, unless the pointer is headed back to
	// its own row, which cancels the close on arrival.
	function handleMouseLeave() {
		if (contextMenu.openSubmenuId === item.id) contextMenu.scheduleSubmenuClose();
	}
</script>

<div
	bind:this={submenuRef}
	use:glide={MENU_GLIDE}
	class="submenu menu-glass"
	data-context-submenu
	class:open-left={openDirection === 'left'}
	class:searchable={!!item.search}
	style="top: {position.y}px; left: {position.x}px"
	role="menu"
	aria-label={item.label}
	tabindex="-1"
	onmouseenter={() => contextMenu.cancelSubmenuClose()}
	onmouseleave={handleMouseLeave}
>
	{#if item.search}
		<div class="search" data-menu-search>
			<SearchField
				bind:value={query}
				bind:input={field}
				placeholder={item.search.placeholder}
				onkeydown={onFieldKeydown}
				role="combobox"
				aria-expanded="true"
				aria-controls="context-submenu-rows"
				aria-activedescendant={active >= 0 ? rowId(active) : undefined}
			/>
		</div>
	{/if}

	<div class="rows" id="context-submenu-rows">
	{#each rows as subItem, index (subItem.id)}
		{#if subItem.dividerBefore}
			<div class="divider"></div>
		{/if}

		<MenuItem
			id={rowId(index)}
			tabindex={item.search ? -1 : undefined}
			focused={index === reached}
			icon={subItem.icon}
			label={subItem.label}
			description={subItem.description}
			shortcut={subItem.shortcut}
			checked={subItem.checked}
			role={subItem.role}
			destructive={subItem.variant === 'destructive'}
			disabled={subItem.disabled}
			onclick={() => handleItemClick(subItem)}
			onmouseenter={() => {
				if (item.search) active = index;
				else contextMenu.focusSubmenuAt(index);
			}}
		/>

		{#if subItem.dividerAfter}
			<div class="divider"></div>
		{/if}
	{/each}
	{#if item.search && query.trim() && rows.length === 0}
		<p class="empty">{item.search.empty}</p>
	{/if}
	</div>
</div>

<style>
	@reference "../../../app.css";

	.submenu {
		position: fixed;
		border-radius: var(--radius-lg);
		padding: 4px;
		min-width: 160px;
		max-width: 280px;
		/* Keep clear of the Dynamic Island / home indicator on the phone. */
		max-height: calc(
			100dvh - max(16px, env(safe-area-inset-top)) - max(16px, env(safe-area-inset-bottom))
		);
		overflow-y: auto;
		z-index: var(--z-context-submenu);
		animation: submenu-fade-in var(--motion-enter) var(--ease-premium);
	}

	/* One width, so the submenu does not change size as the results do. The
	   field stays put and the rows scroll under it. */
	.submenu.searchable {
		display: flex;
		flex-direction: column;
		width: 280px;
		overflow-y: visible;
	}

	.search {
		display: flex;
		padding: 2px 2px 6px;
	}

	.submenu.searchable .rows {
		max-height: min(320px, 50dvh);
		overflow-y: auto;
	}

	.empty {
		margin: 0;
		padding: 6px 10px;
		font-size: var(--chrome-label-font-size);
		color: var(--color-foreground-muted);
	}

	.submenu.open-left {
		animation: submenu-fade-in-left var(--motion-enter) var(--ease-premium);
	}

	@keyframes submenu-fade-in {
		from {
			opacity: 0;
			transform: translateX(-4px);
		}
		to {
			opacity: 1;
			transform: translateX(0);
		}
	}

	@keyframes submenu-fade-in-left {
		from {
			opacity: 0;
			transform: translateX(4px);
		}
		to {
			opacity: 1;
			transform: translateX(0);
		}
	}

	.divider {
		height: 1px;
		background: var(--color-border);
		margin: 4px 8px;
	}
</style>
