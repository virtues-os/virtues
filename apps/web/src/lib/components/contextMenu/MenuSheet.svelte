<!--
	MenuSheet.svelte

	The context menu on the phone: the same items the store holds, shown in a
	bottom sheet instead of a floating menu. Each row is the shared
	MenuItem, sized up for a thumb (52px, 16px label, 18px icon) and
	grouped into cards where the menu draws its dividers. A destructive
	row stands in a card of its own. A row with a submenu opens it in place,
	with a way back at the top, and a search field under that when the
	submenu has one. A light haptic tap marks each pick.
-->
<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import MenuItem from "$lib/components/MenuItem.svelte";
	import BottomSheet from "$lib/components/mobile/BottomSheet.svelte";
	import SearchField from "$lib/components/SearchField.svelte";
	import { contextMenu, searchRows, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { tapHaptic } from "$lib/utils/haptics";

	// The submenus opened, deepest last.
	let trail = $state<ContextMenuItem[]>([]);
	/** What is typed in the open submenu's search field, when it has one. */
	let query = $state("");
	const open = $derived(trail.at(-1));
	/** A place with places in it (Wiki, then People): its own row comes first in its list. */
	const openItself = $derived<ContextMenuItem[]>(
		open?.action && !query.trim()
			? [{ id: `${open.id}-itself`, label: `Open ${open.label}`, icon: open.icon, action: open.action, dividerAfter: true }]
			: [],
	);
	const current = $derived(open ? [...openItself, ...searchRows(open, query)] : contextMenu.items);

	/** Cards: a divider starts a new one, and a destructive row gets its own. */
	const groups = $derived.by(() => {
		const out: ContextMenuItem[][] = [];
		let group: ContextMenuItem[] = [];
		const close = () => {
			if (group.length) out.push(group);
			group = [];
		};
		for (const item of current) {
			const destructive = item.variant === "destructive";
			if (item.dividerBefore || destructive) close();
			group.push(item);
			if (item.dividerAfter || destructive) close();
		}
		close();
		return out;
	});

	function pick(item: ContextMenuItem) {
		if (item.disabled) return;
		tapHaptic();
		if (item.submenu) {
			trail = [...trail, item];
			query = "";
			return;
		}
		void contextMenu.executeAction(item);
	}
</script>

<BottomSheet label={trail.length ? trail[trail.length - 1].label : "Menu"} onClose={() => contextMenu.hide()}>
	{#if trail.length}
		<button class="back" onclick={() => (trail = trail.slice(0, -1))}>
			<Icon icon="mynaui:chevron-left" width={18} />
			<span>{trail[trail.length - 1].label}</span>
		</button>
	{/if}
	{#if open?.search}
		<div class="search" data-menu-search>
			<SearchField bind:value={query} placeholder={open.search.placeholder} />
		</div>
		{#if query.trim() && current.length === 0}
			<p class="empty">{open.search.empty}</p>
		{/if}
	{/if}
	<div class="groups" role="menu">
		{#each groups as group, g (g)}
			<div class="card">
				{#each group as item (item.id)}
					<MenuItem
						icon={item.icon}
						label={item.label}
						description={item.description}
						checked={item.checked}
						role={item.role}
						destructive={item.variant === "destructive"}
						disabled={item.disabled}
						loading={contextMenu.loadingItemId === item.id}
						submenu={!!item.submenu}
						onclick={() => pick(item)}
					/>
				{/each}
			</div>
		{/each}
	</div>
</BottomSheet>

<style>
	.back {
		display: flex;
		align-items: center;
		gap: 4px;
		min-height: 44px;
		padding: 0 4px;
		border: 0;
		background: transparent;
		color: var(--color-foreground);
		font: inherit;
		font-size: 1rem;
		cursor: pointer;
	}

	.search {
		display: flex;
		margin-bottom: 12px;
	}

	.empty {
		margin: 0;
		padding: 0 4px;
		color: var(--color-foreground-muted);
	}

	.groups {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	.card {
		display: flex;
		flex-direction: column;
		overflow: hidden;
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		border: 1px solid var(--color-border);
	}

	/* The shared menu row, sized for a thumb: 52px, a 16px label and an
	   18px glyph, like the drawer's rows. Rows in a card are square and
	   ruled between, since the card draws the corners. */
	.card :global(.v-menuitem) {
		gap: 12px;
		min-height: 52px;
		padding: 8px 16px;
		border-radius: 0;
		font-size: 1rem;
		-webkit-tap-highlight-color: transparent;
	}
	.card :global(.v-menuitem + .v-menuitem) {
		border-top: 1px solid var(--color-border);
	}
	.card :global(.v-menuitem:has(.mi-desc)) {
		padding-top: 10px;
		padding-bottom: 11px;
	}
	.card :global(.mi-lead) {
		width: 18px;
		height: 18px;
	}
	.card :global(.mi-lead svg) {
		width: 18px;
		height: 18px;
	}
</style>
