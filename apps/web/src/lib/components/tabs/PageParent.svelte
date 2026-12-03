<!--
	The line above a page's heading: the nearest page this one sits under,
	such as the project a task is filed in or the year a day falls in. Click
	it for the whole path (`pathMenuItems`), the same menu the action
	toolbar's name opens once the heading has scrolled away. It draws
	nothing when no page above this one can be opened.
-->
<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { contextMenu } from "$lib/stores/contextMenu.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { parentsOf, pathMenuItems, type CrumbPath } from "$lib/tabs/crumbs";

	let { path }: { path: CrumbPath } = $props();

	const parent = $derived(parentsOf(path).findLast((c) => !!c.route));
	const page = $derived(path.withoutPage ? "" : (path.crumbs.at(-1)?.label ?? ""));

	let open = $state(false);

	function show(e: MouseEvent) {
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show(
			{ x: rect.left, y: rect.bottom },
			pathMenuItems(path, page, (route) => windowShellStore.navigate(route)),
			{
				anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
				placement: "bottom-start",
			},
		);
		open = true;
	}

	$effect(() => {
		if (!contextMenu.visible) open = false;
	});
</script>

{#if parent}
	<button class="page-parent" class:open aria-haspopup="menu" aria-expanded={open} onclick={show}>
		<AtlasIcon name={path.glyph} size={14} bare />
		<span class="label">{parent.label}</span>
		<Icon icon="mynaui:chevron-down" width="12" class="chev" />
	</button>
{/if}

<style>
	.page-parent {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		max-width: 100%;
		height: 26px;
		margin-left: -6px;
		padding: 0 8px 0 6px;
		border: none;
		border-radius: 8px;
		background: transparent;
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}

	.label {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.page-parent :global(.chev) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	.page-parent:hover,
	.page-parent.open {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}

	.page-parent:active {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}

	@media (prefers-reduced-motion: reduce) {
		.page-parent {
			transition: none;
		}
	}
</style>
