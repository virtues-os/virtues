<script lang="ts">
	/**
	 * Settings, Appearance as one page (agents/plan/appearance-lab-plan.md):
	 * a row of looks, a preview of home with your settings on it, and
	 * every appearance choice beside it. A change applies at once.
	 *
	 * A look sets the theme, accent, both fonts, text size, background and
	 * glass together (lib/appearance/looks.ts). When your settings match no
	 * named look they are "Yours". They are kept in this browser at the
	 * moment you pick another look, so trying one does not lose them.
	 *
	 * The theme, accent, background and saved looks are stored on the
	 * profile and follow you to every device. The fonts, text size, glass
	 * and motion are kept in this browser (stores/pageDisplay, stores/glass,
	 * stores/motion).
	 *
	 * Each choice keeps its id from `lib/settings`, so search and links
	 * still land on it (`data-setting`).
	 */
	import { onMount, tick } from 'svelte';
	import Button from '$lib/components/Button.svelte';
	import Input from '$lib/components/Input.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import ThemePicker from '$lib/components/ThemePicker.svelte';
	import AccentPicker from '$lib/components/AccentPicker.svelte';
	import BackgroundPicker from '$lib/components/backgrounds/BackgroundPicker.svelte';
	import LabPreview from './LabPreview.svelte';
	import Switch from './Switch.svelte';
	import { getAssistantProfile, updateUiPreferences } from '$lib/api/client';
	import {
		getAccent,
		getThemeChoice,
		isCustomAccent,
		isThemeDark,
		setAccent,
		setTheme,
		themeFor,
		themePreviewColors,
		type Accent,
		type ThemeChoice,
	} from '$lib/utils/theme';
	import { pageDisplay, type FontMode, type HeadingFont, type TextSize } from '$lib/stores/pageDisplay.svelte';
	import { glass } from '$lib/stores/glass.svelte';
	import { motion } from '$lib/stores/motion.svelte';
	import { sounds } from '$lib/stores/sounds.svelte';
	import { sidebarState, type HiddenStyle } from '$lib/stores/sidebarState.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { shortcuts } from '$lib/shortcuts/registry.svelte';
	import { background } from '$lib/stores/background.svelte';
	import { DEFAULT_STYLE } from '$lib/backgrounds/builtin';
	import { parseSetting } from '$lib/backgrounds/resolve';
	import { radioKeys } from '$lib/actions/radioKeys';
	import { thumbnail } from '$lib/backgrounds/controls';
	import { titleOf, findSetting } from '$lib/settings';
	import {
		BUILTIN_LOOKS,
		YOURS_ID,
		activeLookId,
		canonicalBackground,
		exportLook,
		importLook,
		nameLook,
		parseLooks,
		parseValues,
		sameLook,
		type Look,
		type LookValues,
	} from '$lib/appearance/looks';

	let { assistantName }: { assistantName: string } = $props();

	const title = (id: string) => titleOf(findSetting(id)?.title ?? id, assistantName);

	// Each font option is set in the face it picks, whatever is chosen now:
	// the fitted faces (app.css) read as large as the sans at one size.
	const FACE: Record<FontMode, string> = {
		sans: "font-family: 'Avenir', sans-serif",
		serif: 'font-family: var(--font-fit-serif-text)',
		mono: 'font-family: var(--font-fit-mono-text)',
	};

	const FONTS = [
		{ value: 'serif', label: 'Serif', style: FACE.serif },
		{ value: 'sans', label: 'Sans', style: FACE.sans },
		{ value: 'mono', label: 'Mono', style: FACE.mono },
	] as const satisfies readonly { value: FontMode & HeadingFont; label: string; style: string }[];

	const SIZES = [
		{ value: 's', label: 'Small' },
		{ value: 'm', label: 'Medium' },
		{ value: 'l', label: 'Large' },
	] as const satisfies readonly { value: TextSize; label: string }[];

	/** What the hidden sidebar leaves: the same choice as its right-click menu (hiddenMenu). */
	const HIDDEN_STYLES = [
		{ value: 'icons', label: 'Show icons' },
		{ value: 'tabs', label: 'Show tabs' },
		{ value: 'none', label: 'Hide completely' },
	] as const satisfies readonly { value: HiddenStyle; label: string }[];

	const YOURS_KEY = 'virtues-look-yours';

	let theme = $state<ThemeChoice>(getThemeChoice());
	let accent = $state<Accent>(getAccent());
	let saved = $state<Look[]>([]);
	let yours = $state<LookValues | null>(readYours());

	/** Your settings now, as a look's choices. The default background and the style it draws are one choice. */
	const now = $derived<LookValues>({
		theme,
		accent,
		headingFont: pageDisplay.headingFont,
		bodyFont: pageDisplay.fontMode,
		textSize: pageDisplay.textSize,
		background: canonicalBackground(background.setting) ?? '',
		glass: glass.on,
	});

	const looks = $derived<Look[]>([...BUILTIN_LOOKS, ...saved]);
	const active = $derived(activeLookId(now, looks));
	const activeSaved = $derived(saved.find((l) => l.id === active) ?? null);
	/** The Yours card: your settings now when they match no look, else the ones kept from before. */
	const yoursCard = $derived(active === YOURS_ID ? now : yours && !looks.some((l) => sameLook(l, yours!)) ? yours : null);

	/** Whether the saved looks have been read, or could not be. Until then your settings may be a saved look not yet listed. */
	let looksSettled = $state(false);

	/** Keep your settings as Yours, in this browser. */
	function keepYours(values: LookValues) {
		yours = values;
		try {
			localStorage.setItem(YOURS_KEY, JSON.stringify(values));
		} catch {
			// No storage: Yours lasts until the page reloads.
		}
	}

	function readYours(): LookValues | null {
		try {
			return parseValues(JSON.parse(localStorage.getItem(YOURS_KEY) ?? 'null'));
		} catch {
			return null;
		}
	}

	onMount(() => {
		background.start();
		// The theme and the accent can change outside this page: from the
		// home control, another window, or the profile arriving.
		const onTheme = () => (theme = getThemeChoice());
		const onAccent = () => (accent = getAccent());
		window.addEventListener('themechange', onTheme);
		window.addEventListener('accentchange', onAccent);
		void (async () => {
			try {
				const profile = await getAssistantProfile<{ ui_preferences?: { looks?: unknown } }>();
				saved = parseLooks(profile.ui_preferences?.looks);
			} catch {
				// No server yet, or unreachable: the built-in looks still work.
			}
			looksSettled = true;
		})();
		return () => {
			window.removeEventListener('themechange', onTheme);
			window.removeEventListener('accentchange', onAccent);
		};
	});

	/**
	 * Put a look on. Settings that match no look are kept as Yours first,
	 * which is the one moment they would otherwise be lost. Everything
	 * changes in one step, then the saves follow.
	 */
	async function apply(values: LookValues) {
		if (active === YOURS_ID && looksSettled) keepYours(now);
		theme = values.theme;
		accent = values.accent;
		pageDisplay.setHeadingFont(values.headingFont);
		pageDisplay.setFontMode(values.bodyFont);
		pageDisplay.setTextSize(values.textSize);
		glass.set(values.glass);
		try {
			const backgroundSaved = background.set(values.background);
			await setTheme(values.theme);
			await setAccent(values.accent);
			await backgroundSaved;
			notice = '';
		} catch {
			// The look is on in this window; the server did not take the background.
			notice = "Your server couldn't save that look. Check that it is running, then pick it again.";
		}
	}

	// ── Saving, importing and exporting ──────────────────────────────────────

	let naming = $state(false);
	let name = $state('');
	let notice = $state('');
	let fileInput: HTMLInputElement | undefined = $state();

	let lookActions: HTMLElement | undefined = $state();

	/** Save the list of looks. False when the server did not take it; the list is then as it was. */
	async function store(next: Look[]): Promise<boolean> {
		const before = saved;
		saved = next;
		try {
			await updateUiPreferences({ looks: next });
			notice = '';
			return true;
		} catch {
			saved = before;
			notice = "Your server couldn't save that. Check that it is running, then try again.";
			return false;
		}
	}

	// The name field takes the focus when it opens, and the button that
	// opened it gets it back when it closes.
	async function startNaming() {
		naming = true;
		await tick();
		lookActions?.querySelector<HTMLInputElement>('.naming input')?.focus();
	}

	async function stopNaming() {
		naming = false;
		name = '';
		await tick();
		// Save this look is off once the settings are a look, so the focus goes to the button before it.
		const buttons = lookActions?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)');
		(lookActions?.querySelector<HTMLButtonElement>('[data-save-look] button:not(:disabled)') ?? buttons?.[buttons.length - 1])?.focus();
	}

	async function saveLook() {
		const look = nameLook(name, now, saved);
		if (!look) return;
		await stopNaming();
		await store([...saved, look]);
	}

	async function removeLook(look: Look) {
		await store(saved.filter((l) => l.id !== look.id));
	}

	async function onImport(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file) return;
		const look = importLook(await file.text(), saved);
		if (!look) {
			notice = "That file isn't a look. Choose a file you exported from this page.";
			return;
		}
		// A file with the choices of a look you already have puts that look on.
		const same = looks.find((l) => sameLook(l, look));
		if (same) return apply(same);
		if (await store([...saved, look])) await apply(look);
	}

	function exportNow() {
		const current = looks.find((l) => l.id === active);
		const look: Look = current ?? { id: YOURS_ID, name: 'My look', ...now };
		// TODO(2026-12-03): migrate to one download helper with
		// `downloadMarkdown` (api/client.ts) and AssetView's `saveAs`.
		const url = URL.createObjectURL(new Blob([exportLook(look)], { type: 'application/json' }));
		const link = document.createElement('a');
		link.href = url;
		link.download = `${look.name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}.look.json`;
		link.click();
		// WebKit reads the file after the click returns, so the link is kept for a while.
		setTimeout(() => URL.revokeObjectURL(url), 60_000);
	}

	// ── A look's card ────────────────────────────────────────────────────────

	const FAMILY: Record<FontMode, string> = {
		serif: 'var(--face-serif)',
		sans: "'Avenir', sans-serif",
		mono: 'var(--font-mono)', // design-ok: a specimen of the mono face on a look's card
	};

	/**
	 * The strip of background a card shows, in the look's own theme: the
	 * picture its setting names, or the first one under the collection or
	 * the style it names. None under Plain or a site.
	 */
	function band(values: LookValues): string | null {
		const setting = parseSetting(values.background);
		if (setting.kind !== 'path' && setting.kind !== 'default') return null;
		const named = setting.kind === 'path' ? setting : { style: DEFAULT_STYLE, collection: undefined, picture: undefined };
		const style = background.allStyles.find((s) => s.style === named.style);
		const collection = style?.collections.find((c) => c.id === named.collection) ?? style?.collections[0];
		const picture = collection?.pictures.find((p) => p.id === named.picture) ?? collection?.pictures[0];
		if (!style || !picture) return null;
		return thumbnail(style.style, picture, isThemeDark(themeFor(values.theme)) ? 'dark' : 'light');
	}

	const motionHelp = $derived(motion.device ? 'Your device already asks for less motion, so the app keeps still either way.' : '');
</script>

{#snippet card(id: string, label: string, values: LookValues)}
	{@const colors = themePreviewColors[themeFor(values.theme)]}
	{@const dark = isThemeDark(themeFor(values.theme))}
	{@const strip = band(values)}
	<button type="button" class="look" class:picked={active === id} role="radio" aria-checked={active === id} aria-label={label} onclick={() => apply(values)}>
		<span class="face" class:dark aria-hidden="true" style:background={colors.background} style:color={colors.foreground}>
			<span class="heading" style:font-family={FAMILY[values.headingFont]}>Aa</span>
			<span class="body" style:font-family={FAMILY[values.bodyFont]} style:color={colors.foregroundMuted}>Aa</span>
			{#if isCustomAccent(values.accent)}
				<span class="dot" style:background={values.accent}></span>
			{:else}
				<span class="dot" data-accent={values.accent}></span>
			{/if}
			{#if strip}<img class="band" src={strip} alt="" loading="lazy" decoding="async" />{/if}
		</span>
		<span class="name">{label}</span>
	</button>
{/snippet}

<div class="lab">
	<section class="looks" id="setting-looks" data-setting="looks">
		<div class="looks-head">
			<h2 class="label">Looks</h2>
			<div class="actions" bind:this={lookActions}>
				{#if naming}
					<form
						class="naming"
						onsubmit={(e) => {
							e.preventDefault();
							void saveLook();
						}}
					>
						<label class="visually-hidden" for="look-name">Name this look</label>
						<Input
							id="look-name"
							bind:value={name}
							placeholder="Name this look"
							delight={false}
							onkeydown={(e: KeyboardEvent) => {
								if (e.key === 'Escape') void stopNaming();
							}}
						/>
						<Button variant="secondary" type="submit" disabled={!name.trim()}>Save</Button>
						<Button variant="ghost" onclick={() => stopNaming()}>Cancel</Button>
					</form>
				{:else}
					{#if activeSaved}
						<Button variant="ghost" onclick={() => removeLook(activeSaved)}>Remove</Button>
					{/if}
					<Button variant="ghost" onclick={exportNow}>Export</Button>
					<Button variant="secondary" onclick={() => fileInput?.click()}>Import a look</Button>
					<!-- There is something to save only while your settings match no look. -->
					<span data-save-look data-tip={active === YOURS_ID ? undefined : 'These settings are already a look.'}>
						<Button variant="secondary" disabled={active !== YOURS_ID} onclick={startNaming}>Save this look</Button>
					</span>
				{/if}
				<input bind:this={fileInput} class="file" type="file" accept="application/json,.json" aria-label="Import a look" onchange={onImport} />
			</div>
		</div>
		{#if notice}<p class="notice" role="alert">{notice}</p>{/if}
		<div class="cards" role="radiogroup" aria-label="Looks" use:radioKeys>
			{#if yoursCard}{@render card(YOURS_ID, 'Yours', yoursCard)}{/if}
			{#each looks as look (look.id)}
				{@render card(look.id, look.name, look)}
			{/each}
		</div>
	</section>

	<div class="columns">
		<div class="left"><LabPreview {assistantName} /></div>

		<div class="choices">
			<section>
				<h2 class="label">Color</h2>
				<div class="block" id="setting-theme" data-setting="theme">
					<ThemePicker value={theme} onchange={(next) => (theme = next)} />
				</div>
				<div class="block" id="setting-accent" data-setting="accent">
					<AccentPicker value={accent} onchange={(next) => (accent = next)} />
				</div>
			</section>

			<section>
				<h2 class="label">Type</h2>
				<div class="row" id="setting-heading-font" data-setting="heading-font">
					<span>Headings</span>
					<div class="ctl">
						<Segmented label={title('heading-font')} value={pageDisplay.headingFont} options={FONTS} onchange={(v) => pageDisplay.setHeadingFont(v)} />
					</div>
				</div>
				<div class="row" id="setting-reading-font" data-setting="reading-font">
					<span>Body</span>
					<div class="ctl">
						<Segmented label={title('reading-font')} value={pageDisplay.fontMode} options={FONTS} onchange={(v) => pageDisplay.setFontMode(v)} />
					</div>
				</div>
				<div class="row" id="setting-text-size" data-setting="text-size">
					<span>Size</span>
					<div class="ctl">
						<Segmented label={title('text-size')} value={pageDisplay.textSize} options={SIZES} onchange={(v) => pageDisplay.setTextSize(v)} />
					</div>
				</div>
			</section>

			<section>
				<h2 class="label">Background</h2>
				<div class="block" id="setting-background" data-setting="background">
					<BackgroundPicker />
				</div>
				<div class="row" id="setting-glass" data-setting="glass">
					<span>Glass</span>
					<div class="ctl">
						<Switch checked={glass.on} label={title('glass')} onchange={(on) => glass.set(on)} />
					</div>
				</div>
			</section>

			<!-- On this device, as the sidebar's width is. The phone has no sidebar. -->
			{#if !mobileLayout.isMobile}
				<section>
					<h2 class="label">Layout</h2>
					<div class="row" id="setting-hidden-sidebar" data-setting="hidden-sidebar">
						<span>{title('hidden-sidebar')}</span>
						<div class="ctl">
							<Segmented
								label={title('hidden-sidebar')}
								value={sidebarState.hiddenStyle}
								options={HIDDEN_STYLES}
								onchange={(v) => (sidebarState.hiddenStyle = v)}
							/>
						</div>
					</div>
					<p class="help">{shortcuts.format('mod+b')} shows and hides the sidebar.</p>
				</section>
			{/if}

			<section>
				<h2 class="label">Sound</h2>
				<div class="row" id="setting-sounds" data-setting="sounds">
					<span>{title('sounds')}</span>
					<div class="ctl">
						<Switch checked={sounds.on} label={title('sounds')} onchange={(on) => sounds.set(on)} />
					</div>
				</div>
				<p class="help">A quiet cue when you copy, finish a task or delete, and when a reply finishes while you're in another tab or app.</p>
			</section>

			<section>
				<h2 class="label">Accessibility</h2>
				<div class="row" id="setting-reduce-motion" data-setting="reduce-motion">
					<span>{title('reduce-motion')}</span>
					<div class="ctl">
						<Switch
							checked={motion.reduced}
							label={title('reduce-motion')}
							disabled={motion.device}
							onchange={(on) => motion.set(on ? 'reduce' : 'device')}
						/>
					</div>
				</div>
				{#if motionHelp}<p class="help">{motionHelp}</p>{/if}
			</section>

			<p class="help where">Your theme, accent, background and looks follow you to every device. Type, glass, motion and sounds stay on this one.</p>
		</div>
	</div>
</div>

<style>
	.lab {
		container-type: inline-size;
		margin-top: 24px;
	}

	/* A section heading in the lab: the serif, a step under a Settings
	   page's own section heading, since the column is narrow. */
	.label {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		font-weight: 400;
		line-height: 1.3;
	}

	/* ── Looks ── */

	.looks-head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 8px 16px;
		min-height: var(--control-h);
	}

	.actions,
	.naming {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}

	.file {
		display: none;
	}

	/* A label for screen readers where the field's placeholder is its only visible name. */
	.visually-hidden {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}

	.notice {
		margin: 8px 0 0;
		font-size: var(--text-small);
		color: var(--color-error);
	}

	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(128px, 1fr));
		gap: 16px 12px;
		margin-top: 12px;
	}

	.look {
		display: flex;
		flex-direction: column;
		gap: 8px;
		min-width: 0;
		padding: 0;
		border: none;
		background: none;
		color: var(--color-foreground-muted);
		text-align: left;
		cursor: pointer;
	}

	.look.picked {
		color: var(--color-foreground);
	}

	/* A look in small: its heading and body faces, its accent, and a strip
	   of its background along the bottom, on its theme's ground. */
	.face {
		position: relative;
		display: block;
		height: 88px;
		overflow: hidden;
		border-radius: var(--radius-lg);
		outline: 1px solid var(--color-border);
		outline-offset: -1px;
		transition: outline-color var(--motion-hover-out) var(--ease-premium);
	}

	.look:hover .face {
		outline-color: var(--color-foreground-subtle);
		transition-duration: var(--motion-hover-in);
	}

	.look.picked .face {
		outline: 2px solid var(--color-primary);
		outline-offset: -2px;
	}

	.heading {
		position: absolute;
		top: 8px;
		left: 12px;
		font-size: 28px; /* design-ok: a specimen of the look's heading face, not text to read */
		line-height: 1.1;
	}

	.body {
		position: absolute;
		top: 20px;
		left: 52px;
		font-size: var(--text-label);
	}

	.dot {
		position: absolute;
		top: 12px;
		right: 12px;
		width: 12px;
		height: 12px;
		border-radius: 50%;
		background: var(--accent-light);
	}

	.face.dark .dot {
		background: var(--accent-dark);
	}

	.band {
		position: absolute;
		right: 0;
		bottom: 0;
		left: 0;
		display: block;
		width: 100%;
		height: 40px;
		object-fit: cover;
		object-position: 50% 100%;
		-webkit-mask-image: linear-gradient(180deg, transparent, #000 60%);
		mask-image: linear-gradient(180deg, transparent, #000 60%);
	}

	.name {
		overflow: hidden;
		font-size: var(--text-label);
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	/* ── The preview and the choices ── */

	.columns {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 40px;
		margin-top: 40px;
	}

	.left {
		min-width: 0;
	}

	.choices {
		display: flex;
		flex-direction: column;
		gap: 36px;
		min-width: 0;
	}

	@container (min-width: 820px) {
		.columns {
			grid-template-columns: minmax(0, 1fr) 340px;
			gap: 48px;
			align-items: start;
		}

		/* The preview stays in view while the choices scroll. */
		.left {
			position: sticky;
			top: 16px;
		}
	}

	.block {
		margin-top: 12px;
	}

	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		min-height: 44px;
		font-size: var(--text-label);
	}

	.label + .row {
		margin-top: 4px;
	}

	.block + .row {
		margin-top: 8px;
	}

	/* Every control on a row is one width, so the column's right edge is
	   one line. */
	.ctl {
		display: flex;
		flex: none;
		justify-content: flex-end;
		width: 216px;
	}

	.ctl :global(.segmented) {
		display: flex;
		width: 100%;
	}

	.ctl :global(.segmented button) {
		flex: 1;
		padding: 0;
	}

	.help {
		margin: 4px 0 0;
		font-size: var(--text-small);
		line-height: 1.45;
		color: var(--color-foreground-muted);
	}

	.help.where {
		margin: 0;
	}

	@media (prefers-reduced-motion: reduce) {
		.face {
			transition: none;
		}
	}
</style>
