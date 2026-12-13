<!--
	You, the step after the server: the assistant's name, yours, home, and
	how the app looks.

	The step is done once you have said what to be called (the server's
	`introductions` step reads `preferred_name`). Home is a city and its time
	zone. The zone is where your server starts each new day, unless your
	server knows you woke up somewhere else (virtues-core/src/timezone.rs,
	`day_timezone`). A city from the list (cities.ts) carries its own zone. A
	name the list lacks is kept as typed, on the zone chosen beside it. The
	zone starts as the saved one, else this device's clock.

	The name fields stay raw inputs styled by setup.css: the app's Input has
	no `maxlength`, `spellcheck` or `list`, and the city needs `list` for its
	datalist. The time zone is the app's Select, which has typeahead.

	HOW VIRTUES LOOKS. The appearance is the app's Segmented, and `setTheme`
	saves it to the profile as Settings does. The background is a row of
	toggle buttons drawn here, for two reasons Segmented can't meet: it wraps
	on a phone, and a style the server doesn't have downloads when picked
	(`startDownload`), so the arrows only move focus. A radio group would
	pick on every arrow press and start a download each time, so the row is
	a `group` of `aria-pressed` buttons, and the tab stop follows focus.
	Before anyone picks a background none is pressed, and the first button
	is the tab stop. Space, Enter or a click picks. The background store
	saves the choice (`ui_preferences.background`). The last pick wins: a
	download for a style picked before another one doesn't apply when it
	finishes, and a style picked again while it downloads does.

	SIDEBAR OR TABS ON TOP. On a desktop layout, never on a phone, the last
	row asks how to move around the app: the sidebar, or tabs on top (the
	sidebar hidden, with the strip of tabs across the window's top row).
	The answer is this device's, as Settings · Appearance keeps it, and is
	written at once, so the app opens that way after Setup. Sidebar puts back
	the hidden style this device had before Setup changed it.

	THE PAGE'S LAYOUT. Wide, the fields and the look are on the left and a picture
	of the app on the right (YouPreview.svelte): your assistant greets you by
	the name typed, in the appearance and on the background picked, and the
	line under it says when your server's day starts where home is. Narrow,
	the picture goes under the fields.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import { browser } from "$app/environment";
	import { updateAssistantProfile, updateProfile } from "$lib/api/client";
	import { DEFAULT_THEMES, getThemeChoice, setTheme, themeFor, type ThemeChoice } from "$lib/utils/theme";
	import { isIOS, isIPad, isMacOS, isPhoneBrowser } from "$lib/utils/platform";
	import { background } from "$lib/stores/background.svelte";
	import { downloadNote, readStyles, startDownload, thumbnail } from "$lib/backgrounds/controls";
	import { parseSetting } from "$lib/backgrounds/resolve";
	import Button from "$lib/components/Button.svelte";
	import Segmented from "$lib/components/Segmented.svelte";
	import Select from "$lib/components/Select.svelte";
	import { CITIES, cityForZone, zoneLeaf } from "../cities";
	import { nextStepLine, setup } from "../setup.svelte";
	import StepFrame from "../StepFrame.svelte";
	import YouPreview from "./YouPreview.svelte";
	import { sidebarState } from "$lib/stores/sidebarState.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";

	let { onnext }: { onnext: () => void } = $props();

	const browserZone = browser ? Intl.DateTimeFormat().resolvedOptions().timeZone : "UTC";
	/** A zone names a place: "America/Chicago", not "UTC" or "Etc/GMT+5". */
	const isPlaceZone = (zone: string) => zone.includes("/") && !zone.startsWith("Etc/");
	const fold = (s: string) =>
		s
			.normalize("NFD")
			.replace(/[̀-ͯ]/g, "")
			.toLowerCase()
			.trim();
	/** The listed city with this name, if the list has it. */
	const listed = (name: string) => CITIES.find((c) => fold(c.name) === fold(name)) ?? null;

	let assistant = $state(setup.assistantName);
	let yourName = $state("");
	let city = $state("");
	let zone = $state(browserZone);
	/** Where the city shown was guessed from, when it wasn't saved. */
	let guessed = $state<"clock" | "zone" | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	/** Every place zone this browser knows, and the chosen one if it isn't
	 *  one, grouped by region so typeahead finds the city. */
	const zones = $derived.by(() => {
		const all =
			browser && "supportedValuesOf" in Intl
				? (Intl as unknown as { supportedValuesOf(k: string): string[] }).supportedValuesOf("timeZone").filter(isPlaceZone)
				: [];
		return (all.includes(zone) ? all : [zone, ...all]).map((z) => {
			const cut = z.indexOf("/");
			return cut < 0
				? { value: z, label: z.replace(/_/g, " ") }
				: { value: z, label: z.slice(cut + 1).replace(/_/g, " ").replace(/\//g, " / "), group: z.slice(0, cut) };
		});
	});

	function fill() {
		const p = setup.profile;
		assistant = setup.assistantName;
		yourName = p?.preferred_name ?? "";
		// A datacenter box writes UTC before anyone has said anything; that is not an answer.
		const savedZone = p?.home_timezone && p.home_timezone !== "UTC" ? p.home_timezone : null;
		zone = savedZone ?? browserZone;
		const saved = p?.home_city?.trim();
		city = saved || cityForZone(zone)?.name || (isPlaceZone(zone) ? zoneLeaf(zone) : "");
		guessed = saved || !city ? null : savedZone ? "zone" : "clock";
	}

	onMount(async () => {
		// The store may still be reading when the step mounts.
		if (!setup.loaded) await setup.refresh();
		fill();
	});

	/** A city from the list sets its own zone. */
	function onCity() {
		guessed = null;
		const c = listed(city);
		if (c) zone = c.zone;
	}

	const ready = $derived(!!assistant.trim() && !!yourName.trim());
	/** What Continue waits for, said beside it while it is off. */
	const needs = $derived(
		!assistant.trim() && !yourName.trim()
			? "Name your assistant and say what it should call you."
			: !assistant.trim()
				? "Give your assistant a name to continue."
				: "Say what your assistant should call you.",
	);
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
	/** Every background choice, in order: None, the drawn styles and the
	 *  server's, then the ones it can download. */
	const BACKGROUNDS = $derived([
		{ value: "plain", label: "None" },
		...background.listed.map((s) => ({ value: s.style, label: s.title })),
		...background.available.map((a) => ({ value: a.style, label: a.title })),
	]);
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
			const c = (set.kind === "path" && set.collection && s.collections.find((x) => x.id === set.collection)) || s.collections[0];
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
					: backgroundOn
						? "Your background shows behind Setup from here on, and in the app."
						: "Pick a background to see it behind Setup and in the app.",
	);
	/** Home, as the day line names it: the city typed, unless it is a listed
	 *  city whose zone isn't the one chosen. Then the zone names it. */
	const home = $derived.by(() => {
		const typed = city.trim();
		const c = listed(typed);
		return typed && (!c || c.zone === zone) ? typed : null;
	});
	const dayLine = $derived(
		home
			? `Your server starts each new day at midnight in ${home}.`
			: `Your server starts each new day at midnight, ${zoneLeaf(zone)} time.`,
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
		return () => {
			stopped = true;
			window.removeEventListener("themechange", follow);
		};
	});

	async function save() {
		if (!ready || busy) return;
		busy = true;
		error = null;
		const name = assistant.trim();
		try {
			if (name !== setup.assistantName) await updateAssistantProfile({ assistant_name: name });
			setup.assistantName = name;
			await updateProfile({
				preferred_name: yourName.trim(),
				home_timezone: zone,
				// An empty city clears the saved one (api/profile.rs stores NULL).
				home_city: city.trim(),
			});
		} catch (e) {
			console.error("[setup] saving the names failed", e);
			error = "Your server couldn't save your names and home. Check your connection and try again.";
			busy = false;
			return;
		}
		// The save is done. A refresh that fails only leaves the store a
		// moment behind, which the next step's own refresh repairs.
		await setup.refresh().catch(() => {});
		busy = false;
		onnext();
	}
</script>

<StepFrame
	title="Introduce yourself"
	subtitle="Name your assistant, say what it should call you, and say where home is."
	next={nextStepLine("names")}
>
	<div class="you">
		<div class="you-fields">
			<form
				id="names"
				onsubmit={(e) => {
					e.preventDefault();
					void save();
				}}
			>
				<div class="you-pair">
					<label>
						Your assistant's name
						<input bind:value={assistant} maxlength="32" autocomplete="off" spellcheck="false" disabled={busy} />
					</label>
					<label>
						What should {assistant.trim() || "your assistant"} call you?
						<input bind:value={yourName} maxlength="48" autocomplete="given-name" spellcheck="false" disabled={busy} />
					</label>
					<p class="you-help">This is the name your assistant answers to. Keep it, or give it a new one.</p>
				</div>

				<div class="you-pair">
					<label>
						Home city
						<input
							bind:value={city}
							oninput={onCity}
							list="setup-cities"
							maxlength="80"
							autocomplete="off"
							spellcheck="false"
							disabled={busy}
						/>
					</label>
					<div class="you-zone">
						<label for="you-zone">Time zone</label>
						<Select
							id="you-zone"
							block
							label="Time zone"
							value={zone}
							options={zones}
							display={zone.replace(/_/g, " ")}
							disabled={busy}
							onchange={(z) => (zone = z)}
						/>
					</div>
					<p class="you-help">
						{guessed === "clock"
							? `Guessed from ${device}'s clock.`
							: guessed === "zone"
								? "Guessed from the time zone your server has saved."
								: "A city from the list brings its own time zone."}
						On a day you wake up somewhere else, your server uses that place's midnight, if it knows where you are.
					</p>
				</div>
				<datalist id="setup-cities">
					{#each CITIES as c (c.name + c.zone)}
						<option value={c.name}>{c.country}</option>
					{/each}
				</datalist>
			</form>

			<div class="you-look">
				<span class="you-label" aria-hidden="true">Appearance</span>
				<Segmented
					id="you-appearance"
					label="Appearance"
					value={theme}
					options={THEMES}
					onchange={(v) => chooseTheme(v)}
				/>
			</div>
			<div class="you-look">
				<span id="you-background" class="you-label">Background</span>
				<!-- svelte-ignore a11y_no_noninteractive_element_interactions (the group handles the arrows for the buttons inside it) -->
				<div
					class="you-segs"
					role="group"
					aria-labelledby="you-background"
					aria-describedby="you-background-help"
					tabindex="-1"
					onkeydown={backgroundKeys}
				>
					{#each BACKGROUNDS as o (o.value)}
						{@const on = o.value === backgroundOn}
						<button
							type="button"
							class="you-seg"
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
				<p id="you-background-help" class="you-help">
					Your server downloads a style once, when you pick it.
					{#each background.available as a (a.style)}
						{" "}{a.title}: {end(downloadNote(a))}
					{/each}
				</p>
			</div>
			{#if !mobileLayout.isMobile}
				<div class="you-look">
					<span class="you-label" aria-hidden="true">Layout</span>
					<Segmented
						id="you-layout"
						label="Layout"
						value={layout}
						options={LAYOUTS}
						onchange={(v) => chooseLayout(v)}
					/>
					<p class="you-help">You can switch later. {shortcuts.format("mod+b")} shows and hides the sidebar.</p>
				</div>
			{/if}
		</div>

		<div class="you-preview">
			<YouPreview
				{assistant}
				{yourName}
				{zone}
				theme={themeFor(theme)}
				layout={mobileLayout.isMobile ? null : layout}
				picture={picture?.src ?? null}
				pictureName={picture?.name ?? ""}
			/>
			<p class="you-day">{dayLine}</p>
			<p class="you-note" aria-live="polite">{lookLine}</p>
		</div>
	</div>

	{#if error}<p role="alert">{error}</p>{/if}

	{#snippet actions()}
		{#if !ready}<span id="you-needs" class="you-needs">{needs}</span>{/if}
		<Button type="submit" form="names" disabled={!ready} loading={busy} describedby={ready ? undefined : "you-needs"}>Continue</Button>
	{/snippet}
</StepFrame>

<style>
	/* Fields and the look on the left, the picture on the right: two 496px
	   columns 48px apart across the 1040px column, as the design. */
	.you {
		container-type: inline-size;
		display: grid;
		grid-template-columns: var(--setup-split);
		gap: var(--setup-split-gap);
		align-items: start;
	}
	.you-fields > :last-child {
		margin-bottom: 0;
	}
	form {
		margin: 0;
	}
	.you-pair {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 0 16px;
		margin-bottom: 20px;
	}
	.you-pair label,
	.you-label {
		display: block;
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.you-pair input {
		max-width: none;
	}
	/* The Select stands where an input would, 4px under its label. */
	.you-zone > :global(.popover-trigger) {
		margin-top: 4px;
	}
	.you-pair .you-help {
		grid-column: 1 / -1;
	}
	.you-help {
		margin: 4px 0 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
		text-wrap: pretty;
	}
	.you-look {
		margin-top: 24px;
	}
	.you-look + .you-look {
		margin-top: 16px;
	}
	.you-look > :global(.segmented) {
		margin-top: 4px;
	}

	/* The background choice, drawn as the app's Segmented: a raised track,
	   and the picked segment the page's white on a hairline. It wraps on a
	   narrow screen. */
	.you-segs {
		display: inline-flex;
		flex-wrap: wrap;
		max-width: 100%;
		margin-top: 4px;
		padding: 2px; /* design-ok: 30px segments make a 34px control, as Segmented */
		border-radius: var(--radius-lg);
		background: var(--color-surface-elevated);
		outline: none;
	}
	.you-seg {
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
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}
	.you-seg:hover {
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.you-seg[aria-pressed="true"] {
		border-color: var(--color-border);
		background: var(--color-surface);
		color: var(--color-foreground);
		cursor: default;
	}

	.you-day {
		margin: 20px 0 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.you-note {
		margin: 4px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	.you-needs {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		text-align: right;
	}

	/* Narrow, the picture goes under the fields. */
	@container (max-width: 760px) {
		.you-fields,
		.you-preview {
			grid-column: 1 / -1;
		}
	}
	@container (max-width: 400px) {
		.you-pair {
			grid-template-columns: minmax(0, 1fr);
			gap: 12px;
		}
		.you-pair .you-help {
			margin-top: -8px;
		}
	}

	/* Touch: 40px segments in the 2px track make a 44px control, as Segmented. */
	@media (pointer: coarse) {
		.you-seg {
			height: 40px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.you-seg {
			transition: none;
		}
	}
</style>
