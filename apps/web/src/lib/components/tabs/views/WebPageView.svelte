<script lang="ts">
	/**
	 * WebPageView: one web page as a main item, in the Mac app.
	 *
	 * Each open web page is a row in the sidebar's Recents and a main item at
	 * `/web/<id>` (agents/plan/mac-browser-plan.md). The page is a native
	 * WKWebView the Swift core places over `slot` (src-tauri/browser-core);
	 * this view reserves the space, keeps telling the core where that space
	 * is, and shows load errors and downloads. The address, find and a site's
	 * questions are WebBar, in the pane's row: this view's own row in the main
	 * view, the side toolbar beside it. Back and Forward, in the header, step
	 * through the site first. A native view draws above the app's page, so it is
	 * hidden whenever this item is not on screen: another item in front, a
	 * modal open, or the phone layout.
	 *
	 * This is the person's own browser. The Browser tab in the side pane, the
	 * one the assistant uses, is BrowserView.
	 */
	import { onDestroy, onMount } from 'svelte';
	import WebBar from '$lib/components/tabs/WebBar.svelte';
	import WebHistory from '$lib/components/tabs/WebHistory.svelte';
	import { webKeep } from '$lib/stores/webKeep.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import type { Tab } from '$lib/tabs/types';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { siteOf } from '$lib/utils/webAddress';
	import { canWebPages, freezeWebPage, hideWebPage, showWebPage, webPage } from '$lib/tauri/webPages';

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	const id = $derived(tab.route.match(/^\/web\/(w-[a-z0-9-]+)/)?.[1] ?? '');
	const page = $derived(webPages.get(id));
	/** Beside the main item, the side toolbar is the row; in the main view, this view draws one. */
	const inSide = $derived(windowShellStore.surfaceOf(tab.id) === 'side');

	let available = $state<boolean | null>(null);
	let slot = $state<HTMLDivElement | null>(null);
	let modalOpen = $state(false);
	/** An app menu or popover is open over the page. */
	let menuOver = $state(false);

	// Name the main item after the page, so the header and Back say it.
	$effect(() => {
		if (!page) return;
		const label = page.title || (page.url ? siteOf(page.url) : 'New web page');
		if (tab.label !== label) windowShellStore.updateTab(tab.id, { label });
	});

	$effect(() => {
		if (active && page) webPages.seen(id);
	});

	function nav(cmd: 'back' | 'forward' | 'reload') {
		if (page?.url) void webPage({ cmd, id });
	}

	// Keys meant for this page: typed in the app, or passed on by the core
	// while the page had focus.
	/** A field in the app's own page, where ⌘D dictates instead. */
	function typingIn(target: EventTarget | null): boolean {
		const el = target as HTMLElement | null;
		return !!el && (el.isContentEditable || el.tagName === 'INPUT' || el.tagName === 'TEXTAREA');
	}

	function onKeydown(e: KeyboardEvent) {
		if (!active || !e.metaKey || e.ctrlKey) return;
		const key = e.key.toLowerCase();
		const plain = !e.shiftKey;
		const handled =
			key === 'l' && plain
				? (webPages.focusAddress(id), true)
				: key === 'f' && plain
					? (webPages.openFind(id), true)
					: key === 'd' && plain && page?.url && !typingIn(e.target)
						? (webKeep.keep(id), true)
						: key === 'g'
							? (webPages.find(id, e.shiftKey), true)
							: key === 'r' && plain
								? (nav('reload'), true)
								: key === '[' && plain && page?.back
									? (nav('back'), true)
									: key === ']' && plain && page?.forward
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
			if (r && r.width > 0 && r.height > 0 && menuOver) {
				freezeWebPage(id);
			} else if (r && r.width > 0 && r.height > 0) {
				const radius = parseFloat(getComputedStyle(slot!).borderTopLeftRadius) || 0;
				const takeKeys = focus || webPages.focusOnShow === id;
				if (takeKeys) webPages.focusOnShow = null;
				showWebPage({ cmd: 'show', id, url: page!.url, x: r.left, y: r.top, w: r.width, h: r.height, r: radius, focus: takeKeys });
				// Keep the picture a frame longer, so the page is back before it goes.
				if (webPages.frozen[id]) requestAnimationFrame(() => delete webPages.frozen[id]);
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
		void menuOver;
		void mobileLayout.isMobile;
		void available;
		void inSide;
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
		// A modal is HTML; the page is native and would sit on top of it. A
		// modal hides the page; a menu over it freezes the page to a picture.
		const checkModal = () => {
			modalOpen = !!document.querySelector('[aria-modal="true"]');
			requestAnimationFrame(() => (menuOver = menuOverSlot()));
		};
		modalObserver = new MutationObserver(checkModal);
		modalObserver.observe(document.body, { childList: true, subtree: true });
		checkModal();
		// A new page starts in its address field.
		if (active && page && !page.url) webPages.focusAddress(id);
	});

	/** Whether an open menu or popover (`.menu-glass`) overlaps the page. */
	function menuOverSlot(): boolean {
		if (!slot) return false;
		const s = slot.getBoundingClientRect();
		for (const el of document.querySelectorAll('.menu-glass')) {
			const m = el.getBoundingClientRect();
			if (m.width && m.height && m.left < s.right && m.right > s.left && m.top < s.bottom && m.bottom > s.top) return true;
		}
		return false;
	}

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
</script>

<div class="web">
	{#if !inSide}
		<div class="row">
			<WebBar {id} />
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
			{#if webPages.frozen[id]}
				<img class="frozen" src={webPages.frozen[id]} alt="" />
			{:else if available === false}
				<p class="note">Web pages open in the Virtues app for Mac.</p>
			{:else if !page}
				<p class="note">This page was closed.</p>
			{:else if !page.url}
				<WebHistory {id} />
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
	/* The pane row every item has: the side toolbar's height, padding and
	   rule (ActionToolbar's .side), so a page here lines up with one beside it. */
	.row {
		flex: none;
		display: flex;
		align-items: center;
		height: 36px;
		padding: 0 8px;
		border-bottom: 1px solid var(--color-border);
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 12px 12px 0;
		padding: 4px 4px 4px 16px;
		min-height: 36px;
		border-radius: var(--radius-full);
		background: var(--surface-elevated, var(--surface));
		font-size: 13px;
		color: var(--color-foreground);
	}
	.bar.download {
		margin: 0 12px 12px;
	}
	.say {
		flex: 1;
		min-width: 0;
	}
	/* The page is native and draws over .slot, rounded to match. */
	.stage {
		flex: 1;
		min-height: 0;
		display: flex;
		margin: 12px;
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
	.frozen {
		width: 100%;
		height: 100%;
		border-radius: var(--radius-xl);
		object-fit: fill;
	}
	.note {
		color: var(--color-foreground-muted);
		font-size: 13px;
	}
</style>
