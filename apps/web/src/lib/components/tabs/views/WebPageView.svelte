<script lang="ts">
	/**
	 * WebPageView: one web page as a main item, in the Mac app.
	 *
	 * Each open web page is a row in the sidebar's Recents and a main item at
	 * `/web/<id>` (agents/plan/mac-browser-plan.md). The page is a native
	 * WKWebView the Swift core places over `slot` (src-tauri/browser-core);
	 * this view reserves the space, keeps telling the core where that space
	 * is, and says so on the page when a load fails. The page fills the card
	 * from edge to edge under the header, its bottom corners the card's own.
	 * The address, find and a site's questions are WebBar, in the header
	 * (ActionToolbar), with Back and Forward, which step through the site
	 * first, and the Downloads button. A native view draws above the app's
	 * page, so it is hidden whenever this item is not on screen or a failed
	 * load's message is: another item in front, a modal open, or the phone
	 * layout.
	 *
	 * This is the person's own browser. The Browser tab in the side pane, the
	 * one the assistant uses, is BrowserView.
	 */
	import { onDestroy, onMount } from 'svelte';
	import WebHistory from '$lib/components/tabs/WebHistory.svelte';
	import { webKeep } from '$lib/stores/webKeep.svelte';
	import Button from '$lib/components/Button.svelte';
	import type { Tab } from '$lib/tabs/types';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { siteOf } from '$lib/utils/webAddress';
	import { canWebPages, freezeWebPage, hideWebPage, showWebPage, webPage, type WebCorner } from '$lib/tauri/webPages';

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	const id = $derived(tab.route.match(/^\/web\/(w-[a-z0-9-]+)/)?.[1] ?? '');
	const page = $derived(webPages.get(id));
	/** A load failed: its message stands in the page's place until the next load. */
	const failed = $derived(!!page?.error && !page.loading);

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

	function nav(cmd: 'back' | 'forward' | 'reload' | 'stop') {
		if (!page?.url) return;
		if (cmd === 'reload' && page.error) webPages.retry(id);
		else void webPage({ cmd, id });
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
		let handled = true;
		if (key === 'l' && plain) webPages.focusAddress(id);
		else if (key === 'f' && plain) webPages.openFind(id);
		else if (key === 'd' && plain && page?.url && !typingIn(e.target)) webKeep.keep(id);
		else if (key === 'g') webPages.find(id, e.shiftKey);
		else if (key === 'r' && plain) nav('reload');
		else if (key === '.' && plain && page?.loading) nav('stop');
		else if (key === 'c' && e.shiftKey && page?.url) void webPages.copyLink(id);
		else if (key === '[' && plain && failed && page?.loaded) webPages.clearError(id);
		else if (key === '[' && plain && page?.back) nav('back');
		else if (key === ']' && plain && page?.forward) nav('forward');
		else handled = false;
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
				active && !!page?.url && !failed && !mobileLayout.isMobile && !modalOpen && !!slot && !!slot.offsetParent;
			const r = shown ? slot!.getBoundingClientRect() : null;
			if (r && r.width > 0 && r.height > 0 && menuOver) {
				freezeWebPage(id);
			} else if (r && r.width > 0 && r.height > 0) {
				const { radius, corners } = roundingOf(slot!);
				const takeKeys = focus || webPages.focusOnShow === id;
				if (takeKeys) webPages.focusOnShow = null;
				showWebPage({
					cmd: 'show',
					id,
					url: page!.url,
					x: r.left,
					y: r.top,
					w: r.width,
					h: r.height,
					r: radius,
					corners,
					focus: takeKeys,
				});
				// Keep the picture a frame longer, so the page is back before it goes.
				if (webPages.frozen[id]) requestAnimationFrame(() => delete webPages.frozen[id]);
			} else {
				hideWebPage(id);
			}
		});
	}

	/** The corners the slot rounds, and by how much: the card's bottom
	 *  corners, square where the side pane meets the main card. */
	function roundingOf(el: HTMLElement): { radius: number; corners: WebCorner[] } {
		const style = getComputedStyle(el);
		const sizes: [WebCorner, number][] = [
			['tl', parseFloat(style.borderTopLeftRadius) || 0],
			['tr', parseFloat(style.borderTopRightRadius) || 0],
			['br', parseFloat(style.borderBottomRightRadius) || 0],
			['bl', parseFloat(style.borderBottomLeftRadius) || 0],
		];
		const round = sizes.filter(([, px]) => px > 0);
		return { radius: round[0]?.[1] ?? 0, corners: round.map(([c]) => c) };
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
		void failed;
		void windowShellStore.surfaceOf(tab.id);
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
	<div class="slot" bind:this={slot}>
		{#if available === false}
			<p class="note">Web pages open in the Virtues app for Mac.</p>
		{:else if !page}
			<p class="note">This page was closed.</p>
		{:else if failed}
			<div class="failed" role="status">
				<p class="failed-title">This page did not open</p>
				<p class="failed-why">{page.error}</p>
				<Button variant="secondary" onclick={() => webPages.retry(id)}>Try again</Button>
			</div>
		{:else if webPages.frozen[id]}
			<img class="frozen" src={webPages.frozen[id]} alt="" />
		{:else if !page.url}
			<WebHistory {id} />
		{/if}
	</div>
</div>

<style>
	.web {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}

	/* The page is native and draws over .slot, which fills the card under
	   the header. Its bottom corners are the card's inner corners, square at
	   the seam with the side pane (SplitContainer), and the core rounds the
	   page to match. */
	.slot {
		--page-corner: calc(var(--radius-lg) - 1px);
		flex: 1;
		min-height: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		/* design-ok: the card's own inner corner */
		border-radius: 0 0 var(--page-corner) var(--page-corner);
		background: var(--color-page);
	}

	:global(.split-enabled .tab-slot[data-side='left']) .slot {
		border-bottom-right-radius: 0;
	}

	:global(.split-enabled .tab-slot[data-side='right']) .slot {
		border-bottom-left-radius: 0;
	}

	.frozen {
		width: 100%;
		height: 100%;
		/* design-ok: the picture takes the page's own corners */
		border-radius: inherit;
		object-fit: fill;
	}

	.note {
		color: var(--color-foreground-muted);
		font-size: 13px;
	}

	/* A load that failed says so where the page would be: what happened,
	   why, and Try again. */
	.failed {
		align-self: flex-start;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		max-width: 420px;
		margin-top: 120px;
		padding: 0 24px;
		text-align: center;
	}

	.failed-title {
		font-size: 15px;
		color: var(--color-foreground);
	}

	.failed-why {
		margin-bottom: 12px;
		font-size: 13px;
		color: var(--color-foreground-muted);
	}
</style>
