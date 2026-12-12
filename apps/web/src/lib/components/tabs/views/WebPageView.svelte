<script lang="ts">
	/**
	 * WebPageView: one web page as a main item, in the Mac app.
	 *
	 * Each open web page is a row in the sidebar's Recents and a main item at
	 * `/web/<id>` (agents/plan/mac-browser-plan.md). The page is a native
	 * WKWebView the Swift core places over `slot` (src-tauri/browser-core);
	 * this view draws the address row (the header above it has Back and
	 * Forward, which step through the site first), the find bar, camera and microphone
	 * prompts and downloads, reserves the space, and keeps telling the core
	 * where that space is. A native view draws above the app's page, so it is
	 * hidden whenever this item is not on screen: another item in front, a
	 * modal open, or the phone layout.
	 *
	 * This is the person's own browser. The Browser tab in the side pane, the
	 * one the assistant uses, is BrowserView.
	 */
	import { onDestroy, onMount, tick } from 'svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import Button from '$lib/components/Button.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import type { Tab } from '$lib/tabs/types';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { addressFor, siteOf } from '$lib/utils/webAddress';
	import { canWebPages, hideWebPage, showWebPage, webPage } from '$lib/tauri/webPages';

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	const id = $derived(tab.route.match(/^\/web\/(w-[a-z0-9-]+)/)?.[1] ?? '');
	const page = $derived(webPages.get(id));
	const prompts = $derived(webPages.prompts.filter((p) => p.id === id));
	/** The question shown now; a second one waits for this one's answer. */
	const ask = $derived(prompts[0]);

	let available = $state<boolean | null>(null);
	let slot = $state<HTMLDivElement | null>(null);
	let addressField = $state<HTMLInputElement | null>(null);
	let findField = $state<HTMLInputElement | null>(null);
	let address = $state('');
	let editing = $state(false);
	let finding = $state(false);
	let findText = $state('');
	let modalOpen = $state(false);

	// The address shows the page's site until you click into it.
	$effect(() => {
		if (!editing) address = page?.url ?? '';
	});

	// Name the main item after the page, so the header and Back say it.
	$effect(() => {
		if (!page) return;
		const label = page.title || (page.url ? siteOf(page.url) : 'New web page');
		if (tab.label !== label) windowShellStore.updateTab(tab.id, { label });
	});

	$effect(() => {
		if (active && page) webPages.seen(id);
	});

	function go(text: string) {
		const url = addressFor(text);
		if (!url || !page) return;
		const first = !page.url;
		webPages.go(id, url);
		editing = false;
		addressField?.blur();
		// A page with no address yet is made by the next `show`.
		if (first) report(true);
	}

	function nav(cmd: 'back' | 'forward' | 'reload' | 'stop') {
		if (page?.url) void webPage({ cmd, id });
	}

	function find(backwards = false) {
		if (findText) void webPage({ cmd: 'find', id, text: findText, backwards });
	}

	async function openFind() {
		finding = true;
		await tick();
		findField?.select();
	}

	function closeFind() {
		finding = false;
		findText = '';
		void webPage({ cmd: 'find_clear', id });
		void webPage({ cmd: 'focus', id });
	}

	// Keys meant for this page: typed in the app, or passed on by the core
	// while the page had focus.
	function onKeydown(e: KeyboardEvent) {
		if (!active || !e.metaKey || e.ctrlKey) return;
		const key = e.key.toLowerCase();
		const handled =
			key === 'l' && !e.shiftKey
				? (addressField?.focus(), true)
				: key === 'f' && !e.shiftKey
					? (void openFind(), true)
					: key === 'g'
						? (find(e.shiftKey), true)
						: key === 'r' && !e.shiftKey
							? (nav('reload'), true)
							: key === '[' && !e.shiftKey && page?.back
								? (nav('back'), true)
								: key === ']' && !e.shiftKey && page?.forward
									? (nav('forward'), true)
									: false;
		if (handled) {
			e.preventDefault();
			e.stopImmediatePropagation();
		}
	}

	// Tell the core where the page is, or that it is not on screen.
	let raf = 0;
	let destroyed = false;
	function report(focus = false) {
		if (destroyed) return;
		cancelAnimationFrame(raf);
		raf = requestAnimationFrame(() => {
			if (destroyed || !available) return;
			const shown =
				active && !!page?.url && !mobileLayout.isMobile && !modalOpen && !!slot && !!slot.offsetParent;
			const r = shown ? slot!.getBoundingClientRect() : null;
			if (r && r.width > 0 && r.height > 0) {
				const radius = parseFloat(getComputedStyle(slot!).borderTopLeftRadius) || 0;
				showWebPage({ cmd: 'show', id, url: page!.url, x: r.left, y: r.top, w: r.width, h: r.height, r: radius, focus });
			} else {
				hideWebPage(id);
			}
		});
	}

	// Panes animate their width; follow the animation, then settle.
	function reportFor(ms: number) {
		const until = performance.now() + ms;
		const step = () => {
			report();
			if (!destroyed && performance.now() < until) requestAnimationFrame(step);
		};
		step();
	}

	$effect(() => {
		void active;
		void page?.url;
		void modalOpen;
		void mobileLayout.isMobile;
		void available;
		void finding;
		void prompts.length;
		void webPages.download;
		reportFor(250);
	});

	let resizeObserver: ResizeObserver | null = null;
	let modalObserver: MutationObserver | null = null;

	onMount(() => {
		webPages.start();
		void canWebPages().then((ok) => (available = ok));
		resizeObserver = new ResizeObserver(() => report());
		if (slot) resizeObserver.observe(slot);
		window.addEventListener('resize', onResize);
		window.addEventListener('keydown', onKeydown, { capture: true });
		// A modal is HTML; the page is native and would sit on top of it.
		const checkModal = () => {
			modalOpen = !!document.querySelector('[aria-modal="true"]');
		};
		modalObserver = new MutationObserver(checkModal);
		modalObserver.observe(document.body, { childList: true, subtree: true });
		checkModal();
		// A new page starts in its address field.
		if (active && page && !page.url) requestAnimationFrame(() => addressField?.focus());
	});

	function onResize() {
		report();
	}

	onDestroy(() => {
		destroyed = true;
		cancelAnimationFrame(raf);
		resizeObserver?.disconnect();
		modalObserver?.disconnect();
		window.removeEventListener('resize', onResize);
		window.removeEventListener('keydown', onKeydown, { capture: true });
		if (available) hideWebPage(id);
	});

	const PROMPT_WORDS: Record<string, string> = {
		camera: 'use your camera',
		microphone: 'use your microphone',
		'camera and microphone': 'use your camera and microphone',
	};
</script>

<div class="web">
	<!-- A site's question takes the address row's place while it waits, so
	     the page never moves under the pointer when it arrives. -->
	<div class="toolbar">
		{#if ask}
			<div class="bar ask" role="alertdialog" aria-label="Permission">
				<span class="say">{ask.site} wants to {PROMPT_WORDS[ask.kind] ?? `use your ${ask.kind}`}.</span>
				<Button variant="secondary" onclick={() => webPages.answer(ask.rid, false)}>Don't allow</Button>
				<Button onclick={() => webPages.answer(ask.rid, true)}>Allow</Button>
			</div>
		{:else}
			<div class="nav">
				{#if page?.loading}
					<IconButton icon="mynaui:x" label="Stop" onclick={() => nav('stop')} />
				{:else}
					<IconButton icon="mynaui:refresh" label="Reload" onclick={() => nav('reload')} disabled={!page?.url} />
				{/if}
			</div>
			<input
				class="address"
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
				disabled={!available || !page}
			/>
		{/if}
	</div>

	{#if finding}
		<div class="bar" role="search">
			<input
				class="find"
				bind:this={findField}
				bind:value={findText}
				placeholder="Find on this page"
				spellcheck="false"
				oninput={() => find()}
				onkeydown={(e) => {
					if (e.key === 'Enter') find(e.shiftKey);
					else if (e.key === 'Escape') closeFind();
				}}
			/>
			{#if findText && webPages.found[id] === false}
				<span class="say muted">Not on this page</span>
			{/if}
			<IconButton icon="mynaui:chevron-up" label="Previous" onclick={() => find(true)} disabled={!findText} />
			<IconButton icon="mynaui:chevron-down" label="Next" onclick={() => find()} disabled={!findText} />
			<TextAction onclick={closeFind}>Done</TextAction>
		</div>
	{/if}

	{#if page?.error && !page.loading}
		<div class="bar" role="status">
			<span class="say">This page did not open. {page.error}</span>
			<TextAction onclick={() => nav('reload')}>Try again</TextAction>
		</div>
	{/if}

	<div class="stage">
		<div class="slot" bind:this={slot}>
			{#if available === false}
				<p class="note">Web pages open in the Virtues app for Mac.</p>
			{:else if !page}
				<p class="note">This page was closed.</p>
			{:else if !page.url}
				<p class="note">Type an address or a search above.</p>
			{/if}
		</div>
	</div>

	{#if webPages.download}
		{@const d = webPages.download}
		<div class="bar download" role="status">
			<span class="say">
				{#if d.state === 'started'}Downloading {d.name}{:else if d.state === 'done'}Downloaded {d.name} to Downloads.{:else}{d.name || 'The download'} did not finish. {d.error}{/if}
			</span>
			{#if d.state === 'done' && d.path}
				<TextAction onclick={() => void webPage({ cmd: 'reveal', path: d.path! })}>Show in Finder</TextAction>
			{/if}
			<TextAction onclick={() => (webPages.download = null)}>Dismiss</TextAction>
		</div>
	{/if}
</div>

<style>
	.web {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.toolbar {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 12px;
	}
	.nav {
		display: flex;
		align-items: center;
		gap: 4px;
		height: 36px;
		padding: 0 4px;
		border-radius: var(--radius-full);
		background: var(--surface-elevated, var(--surface));
		flex-shrink: 0;
	}
	.address,
	.find {
		flex: 1;
		min-width: 0;
		height: 36px;
		padding: 0 16px;
		border-radius: var(--radius-full);
		border: 1px solid transparent;
		background: var(--surface-elevated, var(--surface));
		color: var(--color-foreground);
		font-size: 13px;
		text-overflow: ellipsis;
		outline: none;
	}
	.address {
		text-align: center;
	}
	.address.editing,
	.find:focus {
		text-align: left;
		border-color: var(--border-focus, var(--border));
		background: var(--surface);
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0 12px 8px;
		padding: 4px 4px 4px 16px;
		min-height: 36px;
		border-radius: var(--radius-full);
		background: var(--surface-elevated, var(--surface));
		font-size: 13px;
		color: var(--color-foreground);
	}
	.bar:has(.find) {
		padding-left: 4px;
	}
	/* As tall as the address row it stands in for, the field's 36px, with
	   the 34px buttons centered in it. */
	.toolbar > .bar {
		flex: 1;
		margin: 0;
		height: 36px;
		min-height: 0;
		padding: 0 0 0 16px;
	}
	.bar.ask {
		background: color-mix(in srgb, var(--primary) 10%, var(--surface));
	}
	.bar.download {
		margin: 0 12px 12px;
	}
	.say {
		flex: 1;
		min-width: 0;
	}
	.muted {
		flex: 0 0 auto;
		color: var(--color-foreground-muted);
	}
	/* The page is native and draws over .slot, rounded to match. */
	.stage {
		flex: 1;
		min-height: 0;
		display: flex;
		margin: 0 12px 12px;
	}
	.slot {
		flex: 1;
		min-height: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		border-radius: var(--radius-xl);
		background: var(--surface);
	}
	.note {
		color: var(--color-foreground-muted);
		font-size: 13px;
	}
</style>
