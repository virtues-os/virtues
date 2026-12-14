<script lang="ts">
	/**
	 * WebDownloads: the Downloads button in a web page's header, once this
	 * session has a download (ActionToolbar). A ring around its arrow fills
	 * as the bytes come in, and the arrow dips once when a download lands.
	 * Its menu lists the downloads, newest first; a finished one shows in
	 * Finder.
	 */
	import Icon from "$lib/components/Icon.svelte";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { webPages, type WebDownload } from "$lib/stores/webPages.svelte";
	import { webPage } from "$lib/tauri/webPages";
	import { formatBytes } from "$lib/settings/serverStatus";

	/** The ring's length: a circle of radius 10. */
	const RING = 2 * Math.PI * 10;
	/** How long the arrow's dip lasts, in ms (the CSS below uses the same). */
	const DIP_MS = 400;

	const going = $derived(webPages.downloads.filter((d) => d.state === "started"));
	/** How far the downloads under way have come together, or null when no site said a size. */
	const fraction = $derived.by(() => {
		const sized = going.filter((d) => d.total > 0);
		if (!sized.length) return null;
		const total = sized.reduce((n, d) => n + d.total, 0);
		return Math.min(1, sized.reduce((n, d) => n + d.received, 0) / total);
	});

	const landedCount = $derived(webPages.downloads.filter((d) => d.state === "done").length);
	let landed = $state(false);
	let seen = -1;
	$effect(() => {
		const n = landedCount;
		const before = seen;
		seen = n;
		if (before < 0 || n <= before) return;
		landed = true;
		const t = setTimeout(() => (landed = false), DIP_MS);
		return () => clearTimeout(t);
	});

	function words(d: WebDownload): string {
		if (d.state === "failed") return d.error ? `Did not finish. ${d.error}` : "Did not finish.";
		if (d.state === "done") {
			const size = d.received || d.total;
			return size ? `${formatBytes(size)}, in Downloads` : "In Downloads";
		}
		if (d.total) return `${formatBytes(d.received)} of ${formatBytes(d.total)}`;
		return d.received ? formatBytes(d.received) : "Starting";
	}

	function show(e: MouseEvent & { currentTarget: HTMLButtonElement }) {
		const r = e.currentTarget.getBoundingClientRect();
		const items: ContextMenuItem[] = webPages.downloads.map((d, i) => ({
			id: `download-${i}`,
			label: d.name || "Download",
			description: words(d),
			icon: "mynaui:file",
			action: d.state === "done" && d.path ? () => void webPage({ cmd: "reveal", path: d.path! }) : undefined,
		}));
		items.push({
			id: "downloads-clear",
			label: "Clear downloads",
			dividerBefore: true,
			disabled: going.length === webPages.downloads.length,
			action: () => webPages.clearDownloads(),
		});
		contextMenu.show({ x: r.right, y: r.bottom + 4 }, items, {
			anchor: { x: r.left, y: r.top, width: r.width, height: r.height },
			placement: "bottom-end",
		});
	}
</script>

<button
	type="button"
	class="downloads"
	class:landed
	onclick={show}
	aria-haspopup="menu"
	aria-label={going.length ? `Downloads, ${going.length} under way` : "Downloads"}
	data-tip="Downloads"
>
	<span class="arrow"><Icon icon="mynaui:download" width="15" /></span>
	{#if going.length}
		<svg class="ring" class:spin={fraction === null} viewBox="0 0 24 24" aria-hidden="true">
			<circle class="track" cx="12" cy="12" r="10" />
			<circle
				class="done"
				cx="12"
				cy="12"
				r="10"
				stroke-dasharray="{RING * (fraction ?? 0.25)} {RING}"
				transform="rotate(-90 12 12)"
			/>
		</svg>
	{/if}
</button>

<style>
	/* The header's own buttons (ActionToolbar's .action), with a ring. */
	.downloads {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 28px;
		height: 28px;
		padding: 0;
		border: none;
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	.downloads:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.downloads:active {
		background: var(--press-bg);
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	.arrow {
		display: flex;
	}

	.landed .arrow {
		animation: dip 400ms var(--ease-premium);
	}

	@keyframes dip {
		40% {
			transform: translateY(2px);
		}
	}

	.ring {
		position: absolute;
		left: 2px;
		top: 2px;
		width: 24px;
		height: 24px;
		pointer-events: none;
	}

	.ring circle {
		fill: none;
		stroke-width: 1.5;
	}

	.track {
		stroke: var(--color-border);
	}

	.done {
		stroke: var(--color-primary);
		stroke-linecap: round;
		transition: stroke-dasharray var(--motion-state) var(--ease-premium);
	}

	/* No size from the site: a quarter of the ring turns until it ends. */
	.ring.spin {
		animation: turn 1s linear infinite;
	}

	@keyframes turn {
		to {
			transform: rotate(360deg);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.landed .arrow,
		.ring.spin {
			animation: none;
		}
	}
</style>
