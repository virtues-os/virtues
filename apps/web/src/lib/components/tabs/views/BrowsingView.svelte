<!--
	BrowsingView.svelte

	One run of browsing: the pages you opened between two breaks, in order
	(`sessionize::browsing`). Named by its time ("Browsing, Tuesday evening")
	until you rename it from the page bar or the tab. No model reads it, and
	nothing here counts anything: the page lists what you opened, in order or
	grouped by site, since one sitting usually goes back and forth between a
	few sites. Earlier and Later step through your browsing; the arrow keys do
	the same.
-->

<script lang="ts">
	import { Page } from '$lib';
	import { copyText } from '$lib/utils/clipboard';
	import Icon from '$lib/components/Icon.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { usePageCrumbs } from '$lib/stores/paneActions.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { identityOf } from '$lib/refs/identity.svelte';
	import { projectMenuItems } from '$lib/utils/projectActions';
	import { openWebLink } from '$lib/utils/webLinks';
	import type { Tab } from '$lib/tabs/types';
	import { toast } from 'svelte-sonner';
	import { browsingRoute, clock, getBrowsing, whenInWords, type Browsing, type BrowsingPage } from '$lib/conversations/api';
	import { bySite, clockSpan, withoutRepeats } from '$lib/conversations/browsing';

	let { tab }: { tab: Tab } = $props();

	const id = $derived(decodeURIComponent(tab.route.match(/^\/browsing\/([^?#]+)/)?.[1] ?? ''));

	let run = $state<Browsing | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let order = $state<'time' | 'site'>('time');
	const pages = $derived(run ? withoutRepeats(run.pages) : []);
	const groups = $derived(order === 'site' ? bySite(pages) : []);

	$effect(() => {
		const wanted = id;
		if (!wanted) {
			error = "That link doesn't name any browsing.";
			loading = false;
			return;
		}
		loading = true;
		error = null;
		getBrowsing(wanted)
			.then((b) => {
				run = b;
				windowShellStore.updateTab(tab.id, { label: b.label });
			})
			.catch((e) => (error = e instanceof Error ? e.message : String(e)))
			.finally(() => (loading = false));
	});

	// A rename from the page bar or a tab reaches this page through the same
	// identity the tab reads.
	const label = $derived(run ? identityOf(tab.route, { title: run.label }).title || run.label : 'Browsing');

	usePageCrumbs(() => (run ? { glyph: 'wiki', crumbs: [{ label: 'Browsing' }, { label }] } : null));

	function step(by: -1 | 1) {
		const next = by < 0 ? run?.earlier : run?.later;
		if (next) windowShellStore.navigate(browsingRoute(next.id), { label: next.label });
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
		if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable]')) return;
		if (e.key === 'ArrowLeft' && run?.earlier) {
			e.preventDefault();
			step(-1);
		} else if (e.key === 'ArrowRight' && run?.later) {
			e.preventDefault();
			step(1);
		}
	}

	function open(e: MouseEvent, to: string, name?: string) {
		if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
		e.preventDefault();
		windowShellStore.openTabFromRoute(to, { label: name });
	}

	function more(e: MouseEvent) {
		const b = run;
		if (!b) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const items: ContextMenuItem[] = [
			{
				id: 'copy',
				label: 'Copy link',
				icon: 'mynaui:link',
				action: async () => {
					try {
						await copyText(`${location.origin}${browsingRoute(b.id)}`);
						toast.success('Link copied');
					} catch {
						toast.error("Your browser didn't allow copying. Copy the address from the page bar instead.");
					}
				},
			},
			{
				id: 'records',
				label: 'Show the record',
				icon: 'mynaui:database',
				action: () => {
					windowShellStore.openTabFromRoute(`/record/browsing_session/${b.id}`);
				},
			},
			...projectMenuItems({ url: browsingRoute(b.id) }),
		];
		contextMenu.show({ x: rect.left, y: rect.bottom + 4 }, items);
	}
</script>

<svelte:window {onkeydown} />

{#snippet moreButton()}
	<IconButton icon="mynaui:dots" label="More" onclick={more} />
{/snippet}

{#snippet pageRow(p: BrowsingPage, timezone: string, withSite: boolean)}
	<li>
		<span class="at">{clock(p.at, timezone)}</span>
		{#if p.url}
			<button class="page" onclick={() => p.url && void openWebLink(p.url)}>
				<span class="name">{p.title || p.site || p.url}</span>
				{#if withSite && p.site && p.title}<span class="site">{p.site}</span>{/if}
			</button>
		{:else}
			<span class="page"><span class="name">{p.title || p.site || 'A page'}</span></span>
		{/if}
	</li>
{/snippet}

<Page title={label} maxWidth="reading" actions={run ? moreButton : undefined}>
	{#if loading && !run}
		<p class="state">Opening…</p>
	{:else if error}
		<p class="state error" role="alert">
			<Icon icon="mynaui:danger-circle" width="16" />
			{error}
		</p>
	{:else if run}
		{@const b = run}
		<h1 class="title" class:untitled={!b.title} data-page-heading>{label}</h1>

		<dl class="props">
			<dt>When</dt>
			<dd>{whenInWords(b)}</dd>
			{#if b.sites.length > 0}
				<dt>Sites</dt>
				<dd>{b.sites.join(', ')}</dd>
			{/if}
			{#if b.threads.length > 0}
				<dt>In</dt>
				<dd>
					{#each b.threads as t, i (t.id)}
						<a class="link" href={`/project/${t.id}`} onclick={(e) => open(e, `/project/${t.id}`, t.name)}>{t.name}</a
						>{#if i < b.threads.length - 1}<span class="sep">,</span>{/if}
					{/each}
				</dd>
			{/if}
		</dl>

		<div class="order">
			<Segmented
				value={order}
				options={[
					{ value: 'time', label: 'In order' },
					{ value: 'site', label: 'By site' },
				]}
				label="How the pages are listed"
				onchange={(v) => (order = v)}
			/>
		</div>

		{#if order === 'site'}
			{#each groups as g (g.site ?? '')}
				<section class="group">
					<h2 class="group-site">{g.site ?? 'No site'}</h2>
					<p class="group-when">{clockSpan(g.pages[0].at, g.pages[g.pages.length - 1].at, b.timezone)}</p>
					<ol class="pages">
						{#each g.pages as p (p.id)}
							{@render pageRow(p, b.timezone, false)}
						{/each}
					</ol>
				</section>
			{/each}
		{:else}
			<ol class="pages">
				{#each pages as p (p.id)}
					{@render pageRow(p, b.timezone, true)}
				{/each}
			</ol>
		{/if}

		<nav class="steps" aria-label="Earlier and later browsing">
			{#if b.earlier}
				<button class="step" onclick={() => step(-1)}>
					<Icon icon="mynaui:chevron-left" width="16" />
					<span><span class="step-label">Earlier</span>{b.earlier.label}</span>
				</button>
			{:else}<span></span>{/if}
			{#if b.later}
				<button class="step later" onclick={() => step(1)}>
					<span><span class="step-label">Later</span>{b.later.label}</span>
					<Icon icon="mynaui:chevron-right" width="16" />
				</button>
			{/if}
		</nav>

		<p class="day">
			<a class="link" href={`/day/day_${b.day}`} onclick={(e) => open(e, `/day/day_${b.day}`)}>That day</a>
		</p>
	{/if}
</Page>

<style>
	.state {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--color-foreground-muted);
		font-size: var(--text-body);
	}

	.title {
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 1.2;
		color: var(--color-foreground);
		margin: 0 0 20px;
	}

	.title.untitled {
		color: var(--color-foreground-muted);
	}

	.props {
		display: grid;
		grid-template-columns: 96px minmax(0, 1fr);
		row-gap: 6px;
		margin: 0 0 32px;
		font-size: var(--text-label);
	}

	.props dt {
		color: var(--color-foreground-muted);
	}

	.props dd {
		margin: 0;
		color: var(--color-foreground);
	}

	.link {
		color: var(--color-foreground);
		text-decoration: none;
	}

	.link:hover {
		color: var(--color-primary, var(--color-foreground));
	}

	.sep {
		margin-right: 4px;
	}

	.order {
		margin: 0 0 24px;
	}

	.group-site {
		font-family: var(--font-serif);
		font-size: var(--text-body);
		font-weight: 400;
		color: var(--color-foreground);
		margin: 0;
	}

	.group-when {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		margin: 0 0 8px;
	}

	.group .pages {
		margin-bottom: 24px;
	}

	.pages {
		list-style: none;
		padding: 0;
		margin: 0 0 40px;
	}

	.pages li {
		display: grid;
		grid-template-columns: 72px minmax(0, 1fr);
		gap: 12px;
		padding: 4px 0;
		align-items: baseline;
	}

	.at {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	.page {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 8px;
		padding: 0;
		border: 0;
		background: none;
		text-align: left;
		cursor: pointer;
		min-width: 0;
	}

	.name {
		font-family: var(--font-serif);
		font-size: var(--text-body);
		color: var(--color-foreground);
		overflow-wrap: anywhere;
	}

	button.page:hover .name {
		color: var(--color-primary, var(--color-foreground));
	}

	.site {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	.steps {
		display: flex;
		justify-content: space-between;
		gap: 16px;
		margin-bottom: 16px;
		font-size: var(--text-label);
	}

	.step {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 0;
		border: 0;
		background: none;
		color: var(--color-foreground);
		text-align: left;
		cursor: pointer;
		font-size: var(--text-label);
	}

	.step.later {
		text-align: right;
	}

	.step:hover {
		color: var(--color-primary, var(--color-foreground));
	}

	.step-label {
		display: block;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	.day {
		margin: 0;
		font-size: var(--text-label);
	}
</style>
