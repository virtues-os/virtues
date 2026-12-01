<!--
	DaySources: the "% of your sources" line under a day's title, and what
	it opens. The popover lists the kinds of record that reached the day,
	with how many records of each, the kinds your server collects that had
	nothing from the day, and up to four sources you have not connected,
	each with a way to connect it.

	The catalog loads when the popover first opens, so a page that is only
	read never asks for it. A source counts as connected while it has an
	active connection, or while something it writes already reaches your
	server (a paired phone writes without a pasted key).
-->
<script lang="ts">
	import { Popover } from "$lib/floating";
	import { listSourceCatalog, type SourceCatalogItem } from "$lib/api/client";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";

	interface Props {
		percent: number;
		/** The share in words, missing kinds included, for a screen reader. */
		words: string;
		/** The share in one sentence, the popover's first line. */
		lede: string;
		/** The kinds with records on the day, by name, with how many. */
		here: { name: string; count: number }[];
		/** The kinds your server collects that have nothing from the day. */
		missing: string[];
	}

	let { percent, words, lede, here, missing }: Props = $props();

	let open = $state(false);
	let catalog = $state<SourceCatalogItem[] | null>(null);
	let catalogFailed = $state(false);

	$effect(() => {
		if (!open || catalog || catalogFailed) return;
		listSourceCatalog()
			.then((c) => (catalog = c))
			.catch(() => (catalogFailed = true));
	});

	const key = (name: string) => name.toLowerCase();

	/**
	 * The sources worth connecting: ones that would bring a kind of record
	 * your server does not get at all, the most new kinds first. A source
	 * with no connection still counts as connected when it writes a kind your
	 * server collects that no connected source explains: a paired phone or
	 * Mac writes without one.
	 */
	const unconnected = $derived.by(() => {
		if (!catalog) return [];
		const collected = new Set([...here.map((k) => k.name), ...missing].map(key));
		const explained = new Set(catalog.filter((s) => s.credential_count > 0).flatMap((s) => (s.provides ?? []).map(key)));
		const active = (s: SourceCatalogItem) =>
			s.credential_count > 0 || (s.provides ?? []).some((p) => collected.has(key(p)) && !explained.has(key(p)));
		const gotten = new Set([...collected, ...catalog.filter(active).flatMap((s) => (s.provides ?? []).map(key))]);
		const fresh = (s: SourceCatalogItem) => [...new Set((s.provides ?? []).filter((p) => !gotten.has(key(p))))];
		return catalog
			.filter((s) => !active(s))
			.map((s) => ({ source: s, brings: fresh(s) }))
			.filter((c) => c.brings.length > 0)
			.sort((a, b) => b.brings.length - a.brings.length || a.source.name.localeCompare(b.source.name))
			.slice(0, 4);
	});

	function go(route: string, close: () => void) {
		close();
		windowShellStore.openTabFromRoute(route, { focusExisting: true });
	}
</script>

<Popover bind:open placement="bottom-start" offset={6}>
	{#snippet trigger({ toggle })}
		<button type="button" class="complete" aria-haspopup="dialog" aria-expanded={open} onclick={toggle}
			><svg class="source-ring" viewBox="0 0 16 16" aria-hidden="true"
				><circle cx="8" cy="8" r="6" /><circle class="arc" cx="8" cy="8" r="6" pathLength="100" stroke-dasharray="{percent} 100" /></svg
			>{percent}% of your sources<span class="sr-only">. {words}</span></button
		>
	{/snippet}
	{#snippet children({ close })}
		<div class="sources" role="dialog" aria-label="This day's sources">
			<p class="lede">{lede}</p>

			{#if here.length}
				<h3>From this day</h3>
				<ul>
					{#each here as k (k.name)}
						<li><span>{k.name}</span><span class="n">{k.count.toLocaleString("en-US")}</span></li>
					{/each}
				</ul>
			{/if}

			{#if missing.length}
				<h3>Nothing from this day</h3>
				<ul>
					{#each missing as name (name)}
						<li class="quiet"><span>{name}</span></li>
					{/each}
				</ul>
			{/if}

			{#if unconnected.length}
				<h3>You could connect</h3>
				<ul>
					{#each unconnected as { source, brings } (source.id)}
						<li class="source">
							<span class="what">
								<span>{source.name}</span>
								<span class="gives">{brings.slice(0, 3).join(", ")}</span>
							</span>
							<button type="button" class="connect" aria-label="Connect {source.name}" onclick={() => go(`/sources/${encodeURIComponent(source.id)}`, close)}>Connect</button>
						</li>
					{/each}
				</ul>
			{:else if catalogFailed}
				<p class="note">Your server couldn't list the sources you can connect. Try again later.</p>
			{/if}

			<button type="button" class="all" onclick={() => go("/sources", close)}>See all sources →</button>
		</div>
	{/snippet}
</Popover>

<style>
	/* How much of what your server collects reached the day: a small ring,
	   filled by that share from the top, and the share in words. */
	.complete {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		padding: 0;
		border: none;
		background: none;
		font: inherit;
		color: inherit;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}

	.complete:hover,
	.complete[aria-expanded="true"] {
		color: var(--color-foreground);
	}

	.source-ring {
		width: 0.875rem;
		height: 0.875rem;
		transform: rotate(-90deg);
	}

	.source-ring circle {
		fill: none;
		stroke: var(--color-border-strong);
		stroke-width: 2;
	}

	.source-ring .arc {
		stroke: var(--color-foreground-muted);
		stroke-linecap: round;
	}

	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}

	.sources {
		width: min(20rem, calc(100vw - 2rem));
		max-height: min(28rem, 70vh);
		overflow-y: auto;
		padding: 0.875rem 1rem 0.75rem;
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		line-height: 1.4;
		color: var(--color-foreground);
	}

	.lede {
		margin: 0 0 0.25rem;
		color: var(--color-foreground-muted);
	}

	h3 {
		margin: 0.875rem 0 0.25rem;
		font-size: var(--text-label);
		font-weight: 500;
		color: var(--color-foreground-subtle);
	}

	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}

	li {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 0.75rem;
		padding: 0.1875rem 0;
	}

	.n {
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}

	.quiet {
		color: var(--color-foreground-muted);
	}

	.source {
		align-items: center;
		padding: 0.3125rem 0;
	}

	.what {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}

	.gives {
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.connect {
		flex: none;
		padding: 0.1875rem 0.625rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		background: var(--color-surface);
		font: inherit;
		font-size: 0.75rem;
		color: var(--color-foreground);
		cursor: pointer;
	}

	.connect:hover {
		border-color: var(--color-border-strong);
	}

	.note {
		margin: 0.75rem 0 0;
		color: var(--color-foreground-muted);
	}

	.all {
		display: block;
		margin-top: 0.875rem;
		padding: 0;
		border: none;
		background: none;
		font: inherit;
		color: var(--color-primary);
		cursor: pointer;
	}

	.all:hover {
		color: var(--color-foreground);
	}
</style>
