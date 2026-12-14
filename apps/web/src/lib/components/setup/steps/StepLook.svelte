<!--
	Look, the step after You: how the app looks on this device. Nothing here
	is required, so Continue is always on, and the step is done once this
	device moves past it (`setup.pass("look", "continued")`).

	THE APPEARANCE is the app's Segmented, and `setTheme` saves it to the
	profile as Settings does.

	THE BACKGROUND is a row of toggle buttons drawn here, for two reasons
	Segmented can't meet: it wraps on a phone, and a style the server doesn't
	have downloads when picked (`startDownload`), so the arrows only move
	focus. A radio group would pick on every arrow press and start a download
	each time, so the row is a `group` of `aria-pressed` buttons, and the tab
	stop follows focus. Before anyone picks a background none is pressed, and
	the first button is the tab stop. Space, Enter or a click picks. The
	background store saves the choice (`ui_preferences.background`). The last
	pick wins: a download for a style picked before another one doesn't apply
	when it finishes, and a style picked again while it downloads does.

	GRADIENTS come first, and under the row the eight gradients are a row of
	swatches, a radio group: a swatch makes that gradient the background,
	and the arrows pick too, since a gradient is drawn here and downloads
	nothing. Until Gradients is the background the swatches are dimmed, and
	a swatch still picks. While Look is open, the window behind the page
	shows the gradient (the Setup page draws it).

	SIDEBAR OR TABS ON TOP. On a desktop layout, never on a phone, the last
	row asks how to move around the app: the sidebar, or tabs on top (the
	sidebar hidden, with the strip of tabs across the window's top row).
	The answer is this device's, as Settings · Appearance keeps it, and is
	written at once, so the app opens that way after Setup. Sidebar puts back
	the hidden style this device had before Setup changed it.

	THE PAGE'S LAYOUT. Wide, the choices are on the left and a picture of the
	app on the right (YouPreview.svelte): your assistant greets you, by name
	once one is saved, in the appearance, the background and the layout
	picked, so each pick shows the moment it is made. Narrow, the picture
	goes under the choices.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import { browser } from "$app/environment";
	import { DEFAULT_THEMES, getThemeChoice, setTheme, themeFor, type ThemeChoice } from "$lib/utils/theme";
	import { isIOS, isIPad, isMacOS, isPhoneBrowser } from "$lib/utils/platform";
	import { background } from "$lib/stores/background.svelte";
	import { downloadNote, readStyles, startDownload, thumbnail } from "$lib/backgrounds/controls";
	import { parseSetting, type GradientParams } from "$lib/backgrounds/resolve";
	import Button from "$lib/components/Button.svelte";
	import Segmented from "$lib/components/Segmented.svelte";
	import { setup } from "../setup.svelte";
	import StepFrame from "../StepFrame.svelte";
	import YouPreview from "./YouPreview.svelte";
	import { sidebarState } from "$lib/stores/sidebarState.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";

	let { onnext }: { onnext: () => void } = $props();

	const browserZone = browser ? Intl.DateTimeFormat().resolvedOptions().timeZone : "UTC";
	const device = isIOS ? (isIPad ? "this iPad" : "this iPhone") : isMacOS ? "this Mac" : "this device";

	/** The appearances Setup offers. Follow the day is in Settings. */
	const THEMES: { value: ThemeChoice; label: string }[] = [
		{ value: DEFAULT_THEMES.light, label: "Light" },
		{ value: DEFAULT_THEMES.dark, label: "Dark" },
		{ value: "system", label: `Match ${device}` },
	];
	let theme = $state<ThemeChoice>(getThemeChoice());
	function chooseTheme(next: ThemeChoice) {
		theme = next;
		void setTheme(next);
	}

	type Layout = "sidebar" | "tabs";
	const LAYOUTS: { value: Layout; label: string }[] = [
		{ value: "sidebar", label: "Sidebar" },
		{ value: "tabs", label: "Tabs on top" },
	];
	let layout = $state<Layout>(sidebarState.tabsShown ? "tabs" : "sidebar");
	/** The hidden style before Setup set it to tabs, which Sidebar puts back. */
	const styleBefore = sidebarState.hiddenStyle === "tabs" ? "icons" : sidebarState.hiddenStyle;
	function chooseLayout(next: Layout) {
		layout = next;
		if (next === "tabs") {
			sidebarState.hiddenStyle = "tabs";
			sidebarState.collapsed = true;
		} else {
			if (sidebarState.hiddenStyle === "tabs") sidebarState.hiddenStyle = styleBefore;
			sidebarState.collapsed = false;
		}
	}

	/** A style picked here that is still downloading. */
	let downloading = $state<string | null>(null);
	/** The background picked last. A download for any other style must not
	 *  become the background when it finishes. */
	let wanted: string | null = null;
	/** The background button that is pressed: a download under way, else the
	 *  setting. Before anyone picks, home shows the default and none is pressed. */
	const backgroundOn = $derived.by(() => {
		if (downloading) return downloading;
		const s = parseSetting(background.setting);
		return s.kind === "plain" ? "plain" : s.kind === "path" ? s.style : null;
	});
	function chooseBackground(setting: string) {
		wanted = setting;
		downloading = null;
		background.set(setting).catch((e) => console.error("[setup] saving the background failed", e));
	}
	/** The styles Setup puts first, in this order. */
	const FIRST = ["gradients", "watercolors"];
	const rank = (style: string) => (FIRST.includes(style) ? FIRST.indexOf(style) : FIRST.length);
	/** Every background choice, in order: Gradients, Watercolors, the other
	 *  drawn styles and the server's, the ones it can download, then None. */
	const BACKGROUNDS = $derived([
		...[...background.listed].sort((a, b) => rank(a.style) - rank(b.style)).map((s) => ({ value: s.style, label: s.title })),
		...background.available.map((a) => ({ value: a.style, label: a.title })),
		{ value: "plain", label: "None" },
	]);

	/** The gradients, one swatch each. */
	const gradients = $derived(
		(background.allStyles.find((s) => s.style === "gradients")?.collections ?? []).flatMap((c) =>
			c.pictures[0] ? [{ id: c.id, title: c.title, picture: c.pictures[0] }] : [],
		),
	);
	/** The gradient the background is: the one picked, or today's when the
	 *  setting is the whole style. None while another style is on. */
	const gradientOn = $derived.by((): string | null => {
		if (backgroundOn !== "gradients") return null;
		const set = parseSetting(background.setting);
		if (set.kind === "path" && set.collection) return set.collection;
		const shown = background.shown;
		return shown?.kind === "drawn" && shown.renderer === "gradient" ? (shown.params as GradientParams).gradient : null;
	});
	const swatchStop = $derived(gradientOn ?? gradients[0]?.id);
	function pickGradient(id: string) {
		if (id !== gradientOn) chooseBackground(`gradients/${id}`);
	}
	/** The swatches: the arrows, Home and End pick, as in any radio group. */
	function swatchKeys(e: KeyboardEvent) {
		const at = gradients.findIndex((g) => g.id === swatchStop);
		const n = gradients.length;
		const to =
			e.key === "ArrowRight" || e.key === "ArrowDown"
				? (at + 1) % n
				: e.key === "ArrowLeft" || e.key === "ArrowUp"
					? (at - 1 + n) % n
					: e.key === "Home"
						? 0
						: e.key === "End"
							? n - 1
							: -1;
		if (to < 0 || !n) return;
		e.preventDefault();
		pickGradient(gradients[to].id);
		(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>("button")[to]?.focus();
	}
	/** The button focused last, which keeps the group's tab stop. */
	let focused = $state<string | null>(null);
	/** The group's one tab stop: the button focused last, else the pressed
	 *  one, else the first, as before anyone picks. */
	const tabStop = $derived(
		[focused, backgroundOn].find((v) => v && BACKGROUNDS.some((o) => o.value === v)) ?? BACKGROUNDS[0]?.value,
	);
	function pickBackground(value: string) {
		if (background.available.some((a) => a.style === value)) void chooseDownload(value);
		else chooseBackground(value);
	}
	/** Download a style and let it become the background, unless something
	 *  else was picked while it downloaded. `download` (backgrounds/controls)
	 *  makes it the setting when the setting hasn't changed since it started,
	 *  and picking a second download doesn't change the setting. So when an
	 *  earlier download finishes first, this puts back the setting it
	 *  replaced, and the later pick's download still applies when it ends.
	 *  A style picked, then another, then it again while its first download
	 *  runs, joins that download, which won't apply it because the setting
	 *  changed. So when the download ends and the style is still wanted and
	 *  installed, this makes it the setting. */
	async function chooseDownload(style: string) {
		wanted = style;
		downloading = style;
		const before = background.setting;
		await startDownload(style);
		if (wanted !== style) {
			if (background.setting === style && background.setting !== before) {
				await background.set(before).catch((e) => console.error("[setup] restoring the background failed", e));
			}
			return;
		}
		// A second press while it downloads returns at once; the first one ends it.
		if (background.installing[style]) return;
		if (background.styles?.some((s) => s.style === style) && background.setting !== style) {
			await background.set(style).catch((e) => console.error("[setup] saving the background failed", e));
		}
		if (downloading === style && wanted === style) downloading = null;
	}
	/** The picture the preview stands on: the server's own, for the style picked. */
	const picture = $derived.by((): { src: string; name: string } | null => {
		const on = backgroundOn;
		if (!on || on === "plain") return null;
		const s = background.allStyles.find((x) => x.style === on);
		if (s) {
			const set = parseSetting(background.setting);
			const id = gradientOn ?? (set.kind === "path" ? set.collection : undefined);
			const c = (id && s.collections.find((x) => x.id === id)) || s.collections[0];
			const p = c?.pictures[0];
			const src = p ? thumbnail(s.style, p) : "";
			return src ? { src, name: s.title } : null;
		}
		const a = background.available.find((x) => x.style === on);
		const src = a ? (a.preview[background.appearance] ?? a.preview.light) : undefined;
		return a && src ? { src, name: a.title } : null;
	});
	const downloadingTitle = $derived(
		downloading ? (background.available.find((a) => a.style === downloading)?.title ?? null) : null,
	);
	/** What the line under the preview says about the look. */
	const lookLine = $derived(
		downloadingTitle
			? `Your server is downloading ${downloadingTitle}. It becomes your background once the download finishes.`
			: theme === "system"
				? `Virtues follows ${device} between light and dark.`
				: (isIOS && !isIPad) || isPhoneBrowser
					? "Your background shows in the app."
					: backgroundOn && backgroundOn !== "plain"
						? "Your background shows behind a new chat."
						: "",
	);
	/** What a style the server doesn't have says, after the group's help. */
	const end = (s: string) => (/[.!?]$/.test(s) ? s : `${s}.`);

	/** The background group: the arrows, Home and End move focus between
	 *  the segments and pick nothing. Space, Enter or a click picks. */
	function backgroundKeys(e: KeyboardEvent) {
		const segs = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>("button")];
		if (!segs.length) return;
		const at = segs.indexOf(document.activeElement as HTMLElement);
		const from = at >= 0 ? at : Math.max(0, segs.findIndex((s) => s.getAttribute("aria-pressed") === "true"));
		const to =
			e.key === "ArrowRight" || e.key === "ArrowDown"
				? (from + 1) % segs.length
				: e.key === "ArrowLeft" || e.key === "ArrowUp"
					? (from - 1 + segs.length) % segs.length
					: e.key === "Home"
						? 0
						: e.key === "End"
							? segs.length - 1
							: -1;
		if (to < 0) return;
		e.preventDefault();
		segs[to].focus();
	}

	onMount(() => {
		// The profile's appearance can land after the step opens.
		const follow = (e: Event) => (theme = (e as CustomEvent<{ choice: ThemeChoice }>).detail.choice);
		window.addEventListener("themechange", follow);
		background.start();
		let stopped = false;
		void readStyles(() => stopped);
		if (!setup.loaded) void setup.refresh();
		return () => {
			stopped = true;
			window.removeEventListener("themechange", follow);
		};
	});

	const zone = $derived(
		setup.profile?.home_timezone && setup.profile.home_timezone !== "UTC" ? setup.profile.home_timezone : browserZone,
	);

	function next() {
		setup.pass("look", "continued");
		onnext();
	}
</script>

<StepFrame title="How should Virtues look?" subtitle="Pick what suits you. You can change all of it in Settings.">
	<div class="look">
		<div class="look-choices">
			<div class="look-row">
				<span class="look-label" aria-hidden="true">Appearance</span>
				<Segmented id="look-appearance" label="Appearance" value={theme} options={THEMES} onchange={(v) => chooseTheme(v)} />
			</div>
			<div class="look-row">
				<span id="look-background" class="look-label">Background</span>
				<!-- svelte-ignore a11y_no_noninteractive_element_interactions (the group handles the arrows for the buttons inside it) -->
				<div
					class="look-segs"
					role="group"
					aria-labelledby="look-background"
					aria-describedby="look-background-help"
					tabindex="-1"
					onkeydown={backgroundKeys}
				>
					{#each BACKGROUNDS as o (o.value)}
						{@const on = o.value === backgroundOn}
						<button
							type="button"
							class="look-seg"
							value={o.value}
							aria-pressed={on}
							tabindex={o.value === tabStop ? 0 : -1}
							onfocus={() => (focused = o.value)}
							onclick={() => {
								focused = o.value;
								if (!on) pickBackground(o.value);
							}}>{o.label}</button
						>
					{/each}
				</div>
				{#if gradients.length}
					<div class="look-swatches" class:look-swatches-off={!gradientOn} role="radiogroup" aria-label="Gradient" tabindex="-1" onkeydown={swatchKeys}>
						{#each gradients as g (g.id)}
							<button
								type="button"
								class="look-swatch"
								role="radio"
								aria-checked={g.id === gradientOn}
								aria-label={g.title}
								title={g.title}
								tabindex={g.id === swatchStop ? 0 : -1}
								style:background-image={`url("${thumbnail("gradients", g.picture)}")`}
								onclick={() => pickGradient(g.id)}
							></button>
						{/each}
					</div>
				{/if}
				<p id="look-background-help" class="look-help">
					Your server downloads a style once, when you pick it.
					{#each background.available as a (a.style)}
						{" "}{a.title}: {end(downloadNote(a))}
					{/each}
				</p>
			</div>
			{#if !mobileLayout.isMobile}
				<div class="look-row">
					<span class="look-label" aria-hidden="true">Layout</span>
					<Segmented id="look-layout" label="Layout" value={layout} options={LAYOUTS} onchange={(v) => chooseLayout(v)} />
					<p class="look-help">You can switch later. {shortcuts.format("mod+b")} shows and hides the sidebar.</p>
				</div>
			{/if}
		</div>

		<div class="look-preview">
			<YouPreview
				assistant={setup.assistantName}
				yourName={setup.profile?.preferred_name ?? ""}
				{zone}
				theme={themeFor(theme)}
				layout={mobileLayout.isMobile ? null : layout}
				picture={picture?.src ?? null}
				pictureName={picture?.name ?? ""}
			/>
			{#if lookLine}<p class="look-note" aria-live="polite">{lookLine}</p>{/if}
		</div>
	</div>

	{#snippet actions()}
		<Button onclick={next}>Continue</Button>
	{/snippet}
</StepFrame>

<style>
	/* The choices in 380px, and the picture beside them in the rest of the
	   step's 760px column, as the design. */
	.look {
		container-type: inline-size;
		display: grid;
		grid-template-columns: minmax(0, 380px) minmax(0, 1fr);
		gap: 48px;
		align-items: start;
	}
	.look-row + .look-row {
		margin-top: 24px;
	}
	.look-label {
		display: block;
		margin: 0 0 8px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.look-help {
		margin: 8px 0 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
		text-wrap: pretty;
	}
	.look-note {
		margin: 12px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}

	/* The background choice, drawn as the app's Segmented: a raised track,
	   and the picked segment the page's white on a hairline. It wraps on a
	   narrow screen. */
	.look-segs {
		display: inline-flex;
		flex-wrap: wrap;
		max-width: 100%;
		padding: 2px; /* design-ok: 30px segments make a 34px control, as Segmented */
		border-radius: calc(var(--radius-md) + 2px);
		background: var(--color-surface-elevated);
		outline: none;
	}
	.look-seg {
		height: 30px;
		margin: 0;
		padding: 0 12px;
		border: 1px solid transparent;
		border-radius: var(--radius-md);
		background: none;
		color: var(--color-foreground-muted);
		font: inherit;
		font-size: var(--text-small);
		white-space: nowrap;
		cursor: pointer;
		transition:
			background-color var(--motion-state) var(--ease-premium),
			border-color var(--motion-state) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-glass);
	}
	.look-seg:hover {
		color: var(--color-foreground);
		transition-duration: var(--motion-state), var(--motion-state), var(--motion-hover-in), var(--motion-release);
	}
	.look-seg:active {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-state), var(--motion-state), var(--motion-hover-in), var(--motion-press);
	}
	.look-seg[aria-pressed="true"] {
		border-color: var(--color-border);
		background: var(--color-surface);
		color: var(--color-foreground);
		cursor: default;
	}

	/* The gradients: round swatches, the picked one ringed in the ink. */
	.look-swatches {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin-top: 12px;
		outline: none;
		transition: opacity var(--motion-state) var(--ease-premium);
	}
	.look-swatches-off {
		opacity: 0.4;
	}
	.look-swatches-off:hover,
	.look-swatches-off:focus-within {
		opacity: 1;
	}
	.look-swatch {
		width: 24px;
		height: 24px;
		margin: 0;
		padding: 0;
		border: 0;
		border-radius: var(--radius-full);
		background-position: center;
		background-size: cover;
		outline: 1px solid var(--color-border-subtle);
		outline-offset: -1px;
		cursor: pointer;
		transition:
			transform var(--motion-release) var(--ease-glass),
			outline-offset var(--motion-state) var(--ease-premium);
	}
	.look-swatch:hover {
		transform: scale(1.08);
	}
	.look-swatch:active {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press), var(--motion-state);
	}
	/* The picked one: a ring in the ink, clear of the swatch. */
	.look-swatch[aria-checked="true"] {
		outline: 1.5px solid var(--color-foreground);
		outline-offset: 2px;
		cursor: default;
	}
	/* Touch: the swatch stays 24px and its target grows to 44px. */
	@media (pointer: coarse) {
		.look-swatches {
			gap: 20px;
		}
		.look-swatch {
			position: relative;
		}
		.look-swatch::after {
			content: "";
			position: absolute;
			inset: -10px;
		}
	}

	/* Narrow, the picture goes under the choices. */
	@container (max-width: 640px) {
		.look-choices,
		.look-preview {
			grid-column: 1 / -1;
		}
	}
	/* Touch: 40px segments in the 2px track make a 44px control, as Segmented. */
	@media (pointer: coarse) {
		.look-seg {
			height: 40px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.look-seg,
		.look-swatch,
		.look-swatches {
			transition: none;
		}
	}
</style>
