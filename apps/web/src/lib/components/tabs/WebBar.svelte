<script lang="ts">
	/**
	 * WebBar: what a web page shows in its pane's row. In the main view that is
	 * the row under the window's header (WebPageView); beside it, the side
	 * toolbar's middle (ActionToolbar). Both rows are the pane row every item
	 * has, so a web page differs from a chat or a page only in what it says.
	 *
	 * The row says one thing at a time: a site's question while it waits,
	 * else the find field while it is open, else Reload and the address. The
	 * row keeps its height for all three, so the page never moves.
	 */
	import IconButton from '$lib/components/IconButton.svelte';
	import Button from '$lib/components/Button.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { addressFor, siteOf } from '$lib/utils/webAddress';
	import { webPage } from '$lib/tauri/webPages';

	let { id }: { id: string } = $props();

	const page = $derived(webPages.get(id));
	/** The question shown now; a second one waits for this one's answer. */
	const ask = $derived(webPages.prompts.find((p) => p.id === id));
	const finding = $derived(webPages.finding[id] !== undefined);

	let addressField = $state<HTMLInputElement | null>(null);
	let findField = $state<HTMLInputElement | null>(null);
	let address = $state('');
	let editing = $state(false);

	const PROMPT_WORDS: Record<string, string> = {
		camera: 'use your camera',
		microphone: 'use your microphone',
		'camera and microphone': 'use your camera and microphone',
	};

	// The address shows the page's site until you click into it.
	$effect(() => {
		if (!editing) address = page?.url ?? '';
	});

	// ⌘L, ⌘F and a new page put the cursor here.
	$effect(() => {
		const want = webPages.cursor;
		if (!want || want.id !== id) return;
		requestAnimationFrame(() => {
			if (want.field === 'address') addressField?.focus();
			else findField?.select();
		});
	});

	function go(text: string) {
		const url = addressFor(text);
		if (!url || !page) return;
		// A page with no address yet is made by its next `show`, which then
		// takes the keyboard.
		if (!page.url) webPages.focusOnShow = id;
		webPages.go(id, url);
		editing = false;
		addressField?.blur();
	}

	function nav(cmd: 'reload' | 'stop') {
		if (page?.url) void webPage({ cmd, id });
	}
</script>

{#if ask}
	<div class="web-bar ask" role="alertdialog" aria-label="Permission">
		<span class="say">{ask.site} wants to {PROMPT_WORDS[ask.kind] ?? `use your ${ask.kind}`}.</span>
		<Button variant="secondary" onclick={() => webPages.answer(ask.rid, false)}>Don't allow</Button>
		<Button onclick={() => webPages.answer(ask.rid, true)}>Allow</Button>
	</div>
{:else if finding}
	<div class="web-bar" role="search">
		<input
			class="field"
			bind:this={findField}
			value={webPages.finding[id]}
			placeholder="Find on this page"
			spellcheck="false"
			oninput={(e) => {
				webPages.finding[id] = e.currentTarget.value;
				webPages.find(id);
			}}
			onkeydown={(e) => {
				if (e.key === 'Enter') webPages.find(id, e.shiftKey);
				else if (e.key === 'Escape') webPages.closeFind(id);
			}}
		/>
		{#if webPages.finding[id] && webPages.found[id] === false}
			<span class="muted">Not on this page</span>
		{/if}
		<IconButton size="nested" icon="mynaui:chevron-up" label="Previous" onclick={() => webPages.find(id, true)} disabled={!webPages.finding[id]} />
		<IconButton size="nested" icon="mynaui:chevron-down" label="Next" onclick={() => webPages.find(id)} disabled={!webPages.finding[id]} />
		<TextAction onclick={() => webPages.closeFind(id)}>Done</TextAction>
	</div>
{:else}
	<div class="web-bar">
		{#if page?.loading}
			<IconButton size="nested" icon="mynaui:x" label="Stop" onclick={() => nav('stop')} />
		{:else}
			<IconButton size="nested" icon="mynaui:refresh" label="Reload" onclick={() => nav('reload')} disabled={!page?.url} />
		{/if}
		<input
			class="field address"
			class:editing
			bind:this={addressField}
			value={editing ? address : page?.url ? siteOf(page.url) : ''}
			placeholder="Go to a site, or search"
			spellcheck="false"
			autocapitalize="off"
			oninput={(e) => (address = e.currentTarget.value)}
			onfocus={(e) => {
				editing = true;
				address = page?.url ?? '';
				const input = e.currentTarget;
				requestAnimationFrame(() => input.select());
			}}
			onblur={() => (editing = false)}
			onkeydown={(e) => {
				if (e.key === 'Enter' && address.trim()) go(address);
				else if (e.key === 'Escape') {
					editing = false;
					e.currentTarget.blur();
					if (page?.url) void webPage({ cmd: 'focus', id });
				}
			}}
			disabled={!page}
		/>
	</div>
{/if}

<style>
	.web-bar {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 4px;
		height: 100%;
		font-size: 13px;
		color: var(--color-foreground);
	}

	/* The address reads as the row's title, centered, until you click into
	   it; then it is a field. The find field is a field from the start. */
	.field {
		flex: 1;
		min-width: 0;
		height: 28px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--surface-elevated, var(--surface));
		color: var(--color-foreground);
		font-size: 13px;
		text-overflow: ellipsis;
		outline: none;
	}

	.address {
		text-align: center;
		background: transparent;
		transition: background-color var(--motion-hover-in) var(--ease-premium);
	}

	.address:not(:disabled):hover,
	.address.editing {
		background: var(--surface-elevated, var(--surface));
	}

	.address.editing {
		text-align: left;
	}

	.say {
		flex: 1;
		min-width: 0;
		padding-left: 8px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.muted {
		flex: none;
		padding: 0 4px;
		color: var(--color-foreground-muted);
	}
</style>
