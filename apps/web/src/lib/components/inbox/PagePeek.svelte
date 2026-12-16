<!--
	PagePeek: the start of a page a skill wrote, read only, so you can read it
	in the Inbox before you open it. It shows the page's title and its first
	paragraphs, fading out at the bottom. Open goes to the whole page.
-->
<script lang="ts">
	import { getPage, type Page } from '$lib/api/client';
	import Markdown from '$lib/components/Markdown.svelte';

	let { pageId, from }: { pageId: string; from: string } = $props();

	let page = $state<Page | null>(null);
	let failed = $state(false);

	$effect(() => {
		const id = pageId;
		page = null;
		failed = false;
		getPage(id)
			.then((p) => {
				if (id === pageId) page = p;
			})
			.catch(() => {
				if (id === pageId) failed = true;
			});
	});
</script>

<article class="peek">
	{#if page}
		<h2 class="title">{page.title}</h2>
		<p class="from">{from}</p>
		<div class="body"><Markdown content={page.content} variant="article" /></div>
	{:else if failed}
		<p class="from">Your server couldn't load this page. Open it to try again.</p>
	{:else}
		<p class="from">Loading…</p>
	{/if}
</article>

<style>
	.peek {
		display: flex;
		flex-direction: column;
		gap: 8px;
		align-self: stretch;
	}
	.title {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 40px;
		color: var(--color-foreground);
		overflow-wrap: anywhere;
	}
	.from {
		margin: 0;
		color: var(--color-foreground-muted);
	}
	/* The first screen of the page, fading into the Open button below it. */
	.body {
		max-height: 360px;
		overflow: hidden;
		mask-image: linear-gradient(to bottom, black 70%, transparent);
	}
</style>
