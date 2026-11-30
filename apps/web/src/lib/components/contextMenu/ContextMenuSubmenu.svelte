<script lang="ts">
	import Icon from '$lib/components/Icon.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { onMount, onDestroy } from 'svelte';

	interface Props {
		item: ContextMenuItem;
		parentRect: DOMRect | null;
	}

	let { item, parentRect }: Props = $props();

	let submenuRef = $state<HTMLElement | null>(null);
	let position = $state({ x: 0, y: 0 });
	let openDirection = $state<'right' | 'left'>('right');

	// Calculate submenu position
	$effect(() => {
		if (!parentRect || !submenuRef) return;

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
	class="submenu"
	data-context-submenu
	class:open-left={openDirection === 'left'}
	style="top: {position.y}px; left: {position.x}px"
	role="menu"
	aria-label={item.label}
	onmouseenter={() => contextMenu.cancelSubmenuClose()}
	onmouseleave={handleMouseLeave}
>
	{#each item.submenu ?? [] as subItem (subItem.id)}
		{#if subItem.dividerBefore}
			<div class="divider"></div>
		{/if}

		<button
			class="menu-item"
			class:checked={subItem.checked}
			class:disabled={subItem.disabled}
			class:destructive={subItem.variant === 'destructive'}
			onclick={() => handleItemClick(subItem)}
			disabled={subItem.disabled}
			role={subItem.role ?? 'menuitem'}
			aria-checked={subItem.role ? !!subItem.checked : undefined}
			aria-disabled={subItem.disabled}
		>
			{#if subItem.icon}
				<!-- Submenus render their own rows rather than reusing
				     ContextMenuItem, so anything added to the item contract has
				     to be honoured twice. `iconColor` is the swatch. -->
				<span
					class="item-icon"
					style={subItem.iconColor ? `color: ${subItem.iconColor}` : undefined}
				>
					<Icon icon={subItem.icon} width="16" />
				</span>
			{/if}

			<span class="item-words">
				<span class="item-label">{subItem.label}</span>
				{#if subItem.description}
					<span class="item-description">{subItem.description}</span>
				{/if}
			</span>

			{#if subItem.shortcut}
				<span class="item-shortcut">{subItem.shortcut}</span>
			{:else if subItem.checked}
				<span class="item-check"><Icon icon="mynaui:check" width="14" /></span>
			{/if}
		</button>

		{#if subItem.dividerAfter}
			<div class="divider"></div>
		{/if}
	{/each}
</div>

<style>
	@reference "../../../app.css";

	.submenu {
		position: fixed;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-float);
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

	.menu-item {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 6px 10px;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground);
		font-size: var(--chrome-label-font-size);
		text-align: left;
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.menu-item:hover:not(.disabled) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	/* Rows take the press fill and never shrink (design.md, Motion). */
	.menu-item:active:not(.disabled) {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	.menu-item.disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	.item-words {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
	}

	.item-description {
		font-size: 12px;
		line-height: 1.3;
		color: var(--color-foreground-muted);
	}

	.item-check {
		display: flex;
		margin-left: auto;
		color: var(--color-foreground-muted);
	}

	.menu-item.destructive {
		color: var(--color-error, #ef4444);
	}

	.menu-item.destructive:hover:not(.disabled) {
		background: color-mix(in srgb, var(--color-error, #ef4444) 12%, transparent);
	}

	.menu-item.destructive:active:not(.disabled) {
		background: color-mix(in srgb, var(--color-error, #ef4444) 20%, transparent);
	}

	.item-icon {
		flex-shrink: 0;
		width: 16px;
		height: 16px;
		display: flex;
		align-items: center;
		justify-content: center;
		color: var(--color-foreground-muted);
	}

	.menu-item.destructive .item-icon {
		color: var(--color-error, #ef4444);
	}

	/* A single choice (a color, a swatch) shades the row it is on. A set of
	   checkboxes shows only its ticks: five checked rows shaded read as five
	   highlights. Those rows shade on hover and focus like any other. */
	.menu-item.checked:not([role='menuitemcheckbox']) {
		background: color-mix(in srgb, var(--wash-ink) 6%, transparent);
	}

	.item-label {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.item-shortcut {
		flex-shrink: 0;
		font-size: 11px;
		color: var(--color-foreground-muted);
		opacity: 0.7;
	}

	.divider {
		height: 1px;
		background: var(--color-border);
		margin: 4px 8px;
	}
</style>
