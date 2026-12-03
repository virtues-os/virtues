<script lang="ts">
	import { onMount } from "svelte";
	import { updated } from "$app/state";
	import {
		appUpdateState,
		applyAppUpdate,
		bundleUpdateReady,
		runsOwnCopy,
		shellIdentity,
		stagedBundle,
	} from "$lib/tauri/bridge";
	import { request } from "$lib/api/client";
	import { onBoxBuildChanged } from "$lib/build";
	import { reloadApp, uploadsHold } from "$lib/reload";
	import AtlasIcon, { ROW_GLYPH_PX, ROW_GLYPH_STROKE } from "$lib/components/sidebar/AtlasIcon.svelte";
	import { feedbackDialog } from "$lib/stores/feedback.svelte";

	interface Props {
		collapsed?: boolean;
		animationDelay?: number;
		/** Where the rail's Feedback icon stands, in px from the column's top:
		 *  just under the rail's last row. 0 until the rail has measured. */
		railTop?: number;
	}

	let {
		collapsed = false,
		animationDelay = 0,
		railTop = 0,
	}: Props = $props();

	// A staged app update, waiting for a relaunch. The shell stages silently
	// (the Chrome model) and applies on the next launch — but this app is a
	// menu-bar resident designed never to relaunch, so "next launch" rounds to
	// never and the only surface that knew was the tray. This chip is the
	// in-app door: quiet, standing, one click. Null everywhere the
	// self-updater doesn't exist (browser, phone, Windows/Linux), so it simply
	// never renders there.
	let stagedVersion = $state<string | null>(null);

	// ── The OTHER update track ───────────────────────────────────────────────
	//
	// The UI moves separately from the app, and a menu-bar resident that is
	// never relaunched keeps showing the old one until something reloads it.
	// Where the page comes from decides how to tell:
	//
	// - The app's own copy (`virtues://`, the Mac and the phone): the shell
	//   downloads the box's bundle and stages it, and this page runs the one it
	//   loaded from. SvelteKit's `updated` would compare against the app's own
	//   origin, which always matches itself, so the shell answers instead:
	//   `bundleUpdateReady()` is true when a bundle newer than this page waits.
	// - The box's copy (a browser, the Windows and Linux apps): SvelteKit bakes
	//   a build id into this bundle and the box publishes the deployed one at
	//   `/_app/version.json`, so `updated.current` is the comparison. It is
	//   bundle to bundle, so a reload converges by construction. Not `/health`:
	//   that reports the box BINARY's commit, which drifts from the served UI
	//   on purpose (`virtues upgrade --only web`, a hand-built box).
	const ownCopy = runsOwnCopy();
	let bundleStaged = $state(false);
	const uiStale = $derived(ownCopy ? bundleStaged : updated.current);

	// The offered build's identity, for the chip's second line: the staged
	// bundle's hash in the app's own copy, and otherwise the sha from
	// `/api/web-bundle/version`, which describes the build the box is SERVING.
	// Fetched only when the chip is about to show, because that is the only
	// time anyone reads it.
	let distSha = $state<string | null>(null);

	async function pollUpdate() {
		const s = await appUpdateState();
		stagedVersion = s?.stagedVersion ?? null;

		if (ownCopy) {
			bundleStaged = await bundleUpdateReady();
			const shell = bundleStaged ? await shellIdentity() : null;
			const staged = shell ? stagedBundle(shell) : null;
			distSha = staged ? staged.slice(0, 8) : null;
			return;
		}

		// No try/catch: `check()` answers `false` on every failure path rather
		// than throwing — non-2xx, unparseable, offline — so a dropped poll or a
		// box mid-upgrade cannot flap the chip, and a box with no version.json
		// at all (headless, or a dev box serving from vite) cannot pin it open.
		// It is also hardwired to `false` in a dev build, which is what the old
		// hand-rolled `!== "dev"` guard was for.
		await updated.check();
		if (!updated.current) return;
		try {
			const v = await request<{ sha?: string }>("/web-bundle/version", { cache: "no-store" });
			distSha = v?.sha ?? null;
		} catch {
			// 404 is an ordinary answer here (a dev box serving from vite, a
			// headless install), and any other failure is a box mid-upgrade:
			// the chip simply shows no identity line.
			distSha = null;
		}
	}

	/** Relaunch into the staged release, or take the chip down if there is none. */
	async function relaunch() {
		// A file still on its way to the server would end with this page.
		if (uploadsHold("relaunch", () => void applyAppUpdate())) return;
		if (await applyAppUpdate()) return; // unreachable: the app restarts
		// The shell had nothing staged after all. Rather than leave a button
		// that does nothing when pressed, drop the chip and re-read the state
		// that produced it.
		stagedVersion = null;
		void pollUpdate();
	}

	onMount(() => {
		void pollUpdate();
		// The shell checks every 6h; ten minutes keeps the chip honest without
		// chatter on an IPC call that answers from memory.
		const updateId = setInterval(pollUpdate, 600_000);
		// A box that restarts under us is worth knowing about before the next
		// tick of that timer — ten minutes of a page quietly holding chunks the
		// box no longer has is ten minutes too many. See $lib/build.
		const offBoxMoved = onBoxBuildChanged(() => void pollUpdate());
		return () => {
			clearInterval(updateId);
			offBoxMoved();
		};
	});

	// Sources and Developer are reached from Settings, which stands just
	// below this footer (UnifiedSidebar). A second door to either here would
	// be the same destination twice on one screen.
	//
	// There is no "Sign Out" — auth is the device's proven iroh key, not a
	// server session; to drop this device use Settings → Devices → Unpair.
</script>

<div
	class="footer"
	class:collapsed
	class:unplaced={collapsed && railTop === 0}
	style="animation-delay: {animationDelay}ms; --stagger-delay: {animationDelay}ms; --rail-feedback-top: {railTop}px"
>
	<!-- TWO tracks, and each gets its own chip when it has something to say.
	     This was one chip with the app update winning outright, on the argument
	     that relaunching also reloads the UI — true, and still the reason it is
	     listed first. What the argument missed is that it only holds if the
	     relaunch HAPPENS. A staged release is set the moment the background
	     updater stages it and clears only when the process restarts, and this is
	     a menu-bar resident designed never to restart — the same premise the
	     chip below is built on. So a staged update parks in that slot for days
	     and silently blanks the other track for the whole time.

	     Neither ever acts on its own: an update that interrupts what you were
	     typing is worse than an update that waits. -->
	{#if stagedVersion && !collapsed}
		<button
			type="button"
			class="relaunch"
			onclick={() => void relaunch()}
			data-tip="Restart into the downloaded update - takes a few seconds"
		>
			<span class="relaunch-label">Relaunch to update</span>
			<span class="relaunch-version">v{stagedVersion}</span>
		</button>
	{/if}
	{#if uiStale && !collapsed}
		<button
			type="button"
			class="relaunch"
			onclick={() => reloadApp()}
			data-tip={ownCopy
				? "This app downloaded a newer interface - reload to switch to it"
				: "Your server is serving a newer interface - reload to pick it up"}
		>
			<span class="relaunch-label">Reload for the latest</span>
			{#if distSha}<span class="relaunch-version">{distSha}</span>{/if}
		</button>
	{/if}

	<!-- Feedback: the sidebar's last row, and the rail's last icon. It opens
	     the dialog that sends a note to the Virtues team. It carries the
	     rows' class so the arrow keys reach it and the rail narrows it to
	     its glyph (UnifiedSidebar). -->
	<button
		type="button"
		class="panel-row feedback-row"
		onclick={() => feedbackDialog.open()}
		data-tip={collapsed ? "Send feedback" : undefined}
		data-tip-side="right"
	>
		<AtlasIcon name="feedback" size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare fillable />
		<span class="panel-row-text">Feedback</span>
		<span class="door-meta beta">Beta</span>
	</button>
</div>

<style>
	@reference "../../../app.css";
	@reference "$lib/styles/sidebar.css";

	.footer {
		@apply flex flex-col gap-1 py-3 mt-auto;
		padding-left: 8px;
		/* Staggered load animation (initial mount) */
		animation: sidebar-fade-slide-in var(--motion-enter) var(--ease-premium) backwards;
		/* Staggered expand transition - uses --stagger-delay CSS var */
		opacity: 1;
		transform: translateX(0);
		transition:
			opacity var(--motion-enter) var(--ease-premium) var(--stagger-delay, 0ms),
			transform var(--motion-enter) var(--ease-premium) var(--stagger-delay, 0ms);
	}

	/* TODO(2026-12-03): migrate the row's base style out of HomePanel's
	   scoped `.panel-row` into sidebar.css, so this copy of it can go. */
	.feedback-row {
		display: flex;
		align-items: center;
		gap: var(--sidebar-interactive-gap);
		height: var(--sidebar-interactive-height);
		flex-shrink: 0;
		padding: 0 8px;
		border: none;
		border-radius: var(--sidebar-interactive-radius);
		background: none;
		text-align: left;
		font-size: var(--chrome-label-font-size);
		color: var(--sidebar-ink);
		user-select: none;
		-webkit-user-select: none;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}

	/* Open, the row stands 4px in from the glass on both sides, as the rows
	   above it do. The footer's own inset is 8px, for the chips. */
	.footer:not(.collapsed) .feedback-row {
		width: 100%;
		margin-left: -4px;
	}

	.feedback-row:hover {
		background: var(--hover-bg);
		color: var(--sidebar-ink-strong);
		transition-duration: var(--motion-hover-in);
	}

	.feedback-row:active {
		background: var(--lq-row-selected);
		transition-duration: var(--motion-press);
	}

	.feedback-row:hover :global(.glyph-solid) {
		opacity: 1;
	}

	.feedback-row:hover :global(.glyph-outline) {
		opacity: 0;
	}

	.feedback-row .panel-row-text {
		flex: 1;
		min-width: 0;
	}

	.beta {
		color: var(--color-foreground-subtle);
		font-size: var(--text-caption);
	}

	/* The update chip: a standing offer, not an alarm. Info tokens (note-this),
	   never the accent (act-on-this is the doors' register) — the split the
	   theme pass argued for. Reads like a Library row that happens to carry a
	   second, dim line. */
	.relaunch {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 1px;
		width: 100%;
		padding: 6px var(--sidebar-interactive-padding);
		margin-bottom: 4px;
		border: 1px solid var(--color-info-subtle);
		border-radius: var(--sidebar-interactive-radius);
		background: var(--color-info-subtle);
		text-align: left;
	}

	.relaunch-label {
		font-size: var(--chrome-label-font-size);
		color: var(--color-info);
	}

	.relaunch-version {
		font-family: var(--font-mono);
		font-size: 11px;
		letter-spacing: 0.07em;
		color: var(--color-foreground-muted);
		font-variant-numeric: tabular-nums;
	}

	.relaunch:hover {
		border-color: var(--color-info);
	}

	/* Closed, the footer leaves the column's bottom and stands under the
	   rail's last row, inside the rail's glass (UnifiedSidebar measures
	   where). The chips are not drawn in the rail, so it holds one icon. */
	.footer.collapsed {
		position: absolute;
		top: var(--rail-feedback-top);
		left: 0;
		margin-top: 0;
		padding: 0 4px;
	}

	/* Until the rail has measured its rows there is no place to stand. */
	.footer.unplaced {
		visibility: hidden;
	}
</style>
