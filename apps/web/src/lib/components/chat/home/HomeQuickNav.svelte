<script lang="ts">
	/**
	 * The row of places under a new chat's composer. It shows what the app
	 * has beyond the sidebar's doors: yesterday's page, the calendar,
	 * Bookmarks, People and Places. It is the same for everyone and is not
	 * edited. Pinned is where your own things go.
	 */
	import Icon from '$lib/components/Icon.svelte';
	import { onScene } from '$lib/backgrounds/onScene.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { dayPageRoute } from '$lib/utils/newActions';

	const places: { label: string; icon: string; route: () => string }[] = [
		{ label: 'Yesterday', icon: 'atlas:day', route: () => dayPageRoute(1) },
		{ label: 'Calendar', icon: 'atlas:calendar', route: () => '/inbox?view=calendar' },
		{ label: 'Bookmarks', icon: 'atlas:bookmarks', route: () => '/bookmarks' },
		{ label: 'People', icon: 'atlas:people', route: () => '/wiki/people' },
		{ label: 'Places', icon: 'atlas:places', route: () => '/wiki/places' },
	];

	// The route is read at the click, so Yesterday is right in a tab left
	// open past midnight. ⌘-click opens a second tab, as on any link in the app.
	function go(e: MouseEvent, label: string, route: () => string) {
		e.preventDefault();
		if (e.metaKey || e.ctrlKey) windowShellStore.openInNewTab(route(), label);
		else windowShellStore.openTabFromRoute(route(), { label, focusExisting: true });
	}
</script>

<nav class="quick-nav" aria-label="Go to">
	{#each places as p (p.label)}
		<a class="go" href={p.route()} use:onScene onclick={(e) => go(e, p.label, p.route)}>
			<Icon icon={p.icon} width="15" />
			{p.label}
		</a>
	{/each}
</nav>

<style>
	.quick-nav {
		width: min(var(--reading-measure, 42rem), calc(100% - 2 * var(--reading-gutter, 1.5rem)));
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px;
		/* Pulled left so the first icon stands on the composer's left edge
		   and the pill's hover fill reaches past it. */
		margin-left: -20px;
		pointer-events: auto;
	}

	/* Pills, as the website's header draws its links: no edge at rest, a
	   wash under the pointer and full ink. */
	.go {
		height: 32px;
		padding: 0 14px 0 12px;
		border-radius: var(--radius-full);
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: var(--text-label);
		line-height: 16px;
		color: var(--on-scene-muted, var(--color-foreground-muted));
		text-shadow: var(--on-scene-shade, none);
		text-decoration: none;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}

	.go:hover {
		background: var(--hover-bg);
		color: var(--on-scene, var(--color-foreground));
		transition-duration: var(--motion-hover-in);
	}

	.go:active {
		background: var(--active-bg);
		scale: var(--press-scale);
		transition-duration: var(--motion-press);
	}

	@media (prefers-reduced-motion: reduce) {
		.go {
			transition: none;
		}
		.go:active {
			scale: none;
		}
	}
</style>
