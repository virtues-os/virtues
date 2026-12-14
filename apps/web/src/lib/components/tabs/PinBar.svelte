<script lang="ts">
	/**
	 * Your pins as a bar under the main header in tabs on top, where a
	 * browser keeps its bookmarks. A pin opens as a tab, or goes to the tab
	 * already showing it (`openTab`); ⌥⌘-click opens it beside. A pin to a
	 * site opens as a web page in the Mac app, with the site's icon, and in
	 * the browser elsewhere. Under a web page with its own color the bar takes
	 * that color too, so the tab, the header and the bar read as one
	 * (`tabs/pageTint`). The sidebar's Pinned group is the same list, in the
	 * same order.
	 *
	 * Pins that don't fit go under » at the bar's end, as a browser's
	 * bookmarks do. A pin you just made grows in, and a pin something just
	 * happened to shows the drop tint once (`pinsStore.flashed`), as its
	 * sidebar row does.
	 */
	import { onMount } from "svelte";
	import type { Pin } from "$lib/api/client";
	import Favicon from "$lib/components/Favicon.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import ProjectGlyph from "$lib/components/ProjectGlyph.svelte";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { pinIsAt, pinsStore } from "$lib/stores/pins.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import { webPageId, webPages } from "$lib/stores/webPages.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { projectColor } from "$lib/sidebar/pin-colors";
	import { isExternalPin, openPin, pinIcon, pinTitle } from "$lib/pins/pinView";
	import { pinMenuItem } from "$lib/pins/pinAction";
	import { tintOf } from "$lib/tabs/pageTint";
	import { openFromClick } from "$lib/tabs/opening";
	import { openMenuItems } from "$lib/utils/openMenuItems";
	import type { Tab } from "$lib/tabs/types";
	import { easePremium, motionMs } from "$lib/utils/motion";
	import { parseRef } from "$lib/utils/refRoutes";
	import { flip } from "$lib/utils/transitions";
	import { siteOf } from "$lib/utils/webAddress";
	import { openSite } from "$lib/utils/webLinks";

	let { tab }: { tab: Tab } = $props();

	/** The room » takes at the bar's end, as wide as a header button. */
	const MORE_PX = 28;

	const tint = $derived(tab.type === "web" ? tintOf(webPages.get(webPageId(tab.route))?.color ?? null) : null);

	/** The main view's web page, for the pin of a site it shows. */
	const mainWeb = $derived.by(() => {
		const route = windowShellStore.main?.route;
		return route?.startsWith("/web/") ? webPages.get(webPageId(route)) : undefined;
	});

	/** Whether the main view shows what the pin keeps. Its ink comes up, as a lit sidebar row's does. */
	function here(pin: Pin): boolean {
		if (isExternalPin(pin)) return mainWeb?.url === pin.url;
		return pinIsAt(pin, windowShellStore.main?.route);
	}

	/** A web page's own icon: the page's for a pinned page, or any page's of the same site for a pinned address. */
	function siteIcon(pin: Pin): string | null {
		if (pin.url.startsWith("/web/")) return webPages.iconOf(pin.url);
		if (!isExternalPin(pin)) return null;
		const site = siteOf(pin.url);
		return webPages.list.find((p) => p.icon && siteOf(p.url) === site)?.icon ?? null;
	}

	function open(pin: Pin, e?: MouseEvent) {
		const title = pinTitle(pin);
		if (!isExternalPin(pin)) {
			if (!e || !openFromClick(e, pin.url, title)) windowShellStore.openTab(pin.url, { label: title });
			return;
		}
		// A page already at the address comes forward before a new one opens.
		const page = webPages.available ? webPages.list.find((p) => p.url === pin.url) : undefined;
		if (page) {
			windowShellStore.openTab(webPages.route(page.id), { label: title });
			return;
		}
		void openSite(pin.url, "main").then((opened) => {
			if (!opened) openPin(pin);
		});
	}

	function menu(e: MouseEvent, pin: Pin) {
		e.preventDefault();
		const items: ContextMenuItem[] = isExternalPin(pin)
			? [
					{
						id: "open-beside",
						label: "Open beside",
						icon: "mynaui:columns",
						action: () =>
							void openSite(pin.url, "side").then((opened) => {
								if (!opened) openPin(pin);
							}),
					},
				]
			: openMenuItems(pin.url, pinTitle(pin));
		const pinItem = pinMenuItem({ url: pin.url, label: pinTitle(pin), icon: pin.icon }, { dividerBefore: true });
		if (pinItem) items.push(pinItem);
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	let bar = $state<HTMLElement | null>(null);
	/** The ids of the pins past the bar's end, which » lists. */
	let away = $state<string[]>([]);

	/**
	 * Which pins don't fit. A pin past the end is hidden whole, so no pin is
	 * cut in half, and the room for » is kept once any is.
	 */
	function measure() {
		if (!bar) return;
		const end = bar.clientWidth - parseFloat(getComputedStyle(bar).paddingRight);
		const pins = [...bar.querySelectorAll<HTMLElement>(".pin")];
		const over = pins.some((el) => el.offsetLeft + el.offsetWidth > end);
		const limit = over ? end - MORE_PX : end;
		const next = pins.filter((el) => el.offsetLeft + el.offsetWidth > limit).map((el) => el.dataset.pinId ?? "");
		if (next.join() !== away.join()) away = next;
	}

	$effect(() => {
		if (!bar) return;
		const observer = new ResizeObserver(measure);
		observer.observe(bar);
		return () => observer.disconnect();
	});

	// A pin added, removed, renamed or moved changes what fits.
	$effect(() => {
		void pinsStore.pins.map((p) => pinTitle(p));
		measure();
	});

	function showAway(e: MouseEvent & { currentTarget: HTMLButtonElement }) {
		const r = e.currentTarget.getBoundingClientRect();
		const items: ContextMenuItem[] = pinsStore.pins
			.filter((p) => away.includes(p.id))
			.map((pin) => ({ id: `pin-${pin.id}`, label: pinTitle(pin), icon: pinIcon(pin), action: () => open(pin) }));
		contextMenu.show({ x: r.right, y: r.bottom + 4 }, items, {
			anchor: { x: r.left, y: r.top, width: r.width, height: r.height },
			placement: "bottom-end",
		});
	}

	/** Pins drawn with the bar come in still; only a pin made after it grows in. */
	let drawn = false;
	onMount(() => {
		drawn = true;
	});

	function arrive(node: Element) {
		if (!drawn || reducedMotion()) return { duration: 0 };
		return {
			duration: motionMs("--motion-release", 180),
			easing: easePremium,
			css: (t: number) => `opacity: ${t}; transform: scale(${0.92 + 0.08 * t});`,
		};
	}

	function leave(node: Element) {
		if (reducedMotion()) return { duration: 0 };
		return {
			duration: motionMs("--motion-hover-out", 200),
			easing: easePremium,
			css: (t: number) => `opacity: ${t}; transform: scale(${0.92 + 0.08 * t});`,
		};
	}
</script>

<nav
	class="pin-bar"
	class:tinted={!!tint}
	style:--tint-paper={tint?.paper}
	style:--tint-ink={tint?.ink}
	style:--tint-muted={tint?.muted}
	style:--tint-hover={tint?.hover}
	style:--tint-press={tint?.press}
	aria-label="Pinned"
	data-tauri-drag-region
	bind:this={bar}
>
	{#each pinsStore.pins as pin (pin.id)}
		{@const ref = parseRef(pin.url)}
		{@const project = ref?.kind === "project" ? projectStore.byId(ref.id) : undefined}
		{@const icon = project ? null : siteIcon(pin)}
		{@const title = pinTitle(pin)}
		<button
			type="button"
			class="pin"
			class:here={here(pin)}
			class:away={away.includes(pin.id)}
			class:flashed={pinsStore.flashed === pin.url}
			data-pin-id={pin.id}
			tabindex={away.includes(pin.id) ? -1 : undefined}
			onclick={(e) => open(pin, e)}
			onauxclick={(e) => e.button === 1 && open(pin)}
			oncontextmenu={(e) => menu(e, pin)}
			data-tip={title}
			data-tip-clipped
			animate:flip={{ duration: motionMs("--motion-layout", 300) }}
			in:arrive
			out:leave
		>
			{#if project}
				<span class="glyph" style:color={projectColor(project)}><ProjectGlyph {project} size={14} inherit /></span>
			{:else if icon}
				<span class="glyph"><Favicon src={icon} size={14} /></span>
			{:else}
				<span class="glyph"><Icon icon={pinIcon(pin)} width="14" style="color: inherit" /></span>
			{/if}
			<span class="name" data-tip-text>{title}</span>
		</button>
	{/each}
	{#if away.length}
		<button
			type="button"
			class="more"
			onclick={showAway}
			aria-label="More pins"
			aria-haspopup="menu"
			data-tip="More pins"
		>
			<Icon icon="mynaui:chevrons-right" width="14" />
		</button>
	{/if}
</nav>

<style>
	/* Under the header and part of it: the header's rule moves below the bar
	   (ActionToolbar's `.above-pins`). The first pin's glyph stands on the
	   column of the header's Back, a 16px glyph to its 14px. */
	.pin-bar {
		position: relative;
		flex: none;
		display: flex;
		align-items: center;
		gap: 4px;
		height: 34px;
		/* design-ok: optical, the first pin's glyph on Back's column */
		padding: 0 12px 4px 11px;
		overflow: hidden;
		border-bottom: 1px solid var(--color-border);
		/* A web page's color fades with its tab and header (ActionToolbar). */
		transition: background-color var(--motion-layout) var(--ease-premium);
	}

	.pin-bar.tinted {
		--color-foreground: var(--tint-ink);
		--color-foreground-muted: var(--tint-muted);
		--hover-bg: var(--tint-hover);
		--press-bg: var(--tint-press);
		background-color: var(--tint-paper);
		border-bottom-color: transparent;
	}

	.pin,
	.more {
		flex: none;
		display: flex;
		align-items: center;
		height: 26px;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground-muted);
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-glass);
	}

	/* A 14px glyph beside 12px text (design.md). */
	.pin {
		gap: 8px;
		max-width: 180px;
		padding: 0 8px;
		font-size: 12px;
		white-space: nowrap;
	}

	/* A pin past the bar's end keeps its place, so the others don't move,
	   and is listed under » instead. */
	.pin.away {
		visibility: hidden;
	}

	.more {
		position: absolute;
		top: 0;
		right: 12px;
		bottom: 4px;
		margin: auto 0;
		width: 26px;
		justify-content: center;
		padding: 0;
	}

	.pin:hover,
	.pin.here,
	.more:hover {
		color: var(--color-foreground);
	}

	.pin:hover,
	.more:hover {
		background-color: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	.pin:active,
	.more:active {
		background-color: var(--press-bg);
		transform: scale(var(--press-scale));
	}

	/* `pinsStore.flashed`: the drop tint once, held a moment and let go, as
	   long as the store's FLASH_MS and as its sidebar row. */
	.pin.flashed {
		animation: pin-flash 900ms var(--ease-premium);
	}

	@keyframes pin-flash {
		0%,
		35% {
			background: var(--drop-tint);
		}
	}

	.glyph {
		display: flex;
		flex: none;
	}

	.name {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
	}
</style>
