<script lang="ts">
	/**
	 * Appearance after the theme and accent, under "On this device": Glass
	 * (stores/glass), the background behind pages (stores/pageBackground),
	 * heading font, body font and text size, which are the page display settings a
	 * page's Aa menu also sets (stores/pageDisplay), Reduce motion
	 * (stores/motion), and the chat essay layout (stores/chatEssay). A sample
	 * under the three type settings shows them as a page will. All six
	 * are kept in this browser, so a phone and a Mac can differ; the theme
	 * and accent above are saved to your profile and follow you.
	 */
	import SettingRow from './SettingRow.svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import Switch from './Switch.svelte';
	import { pageDisplay, type FontMode, type HeadingFont, type TextSize } from '$lib/stores/pageDisplay.svelte';
	import { motion } from '$lib/stores/motion.svelte';
	import { glass, type GlassLevel } from '$lib/stores/glass.svelte';
	import { pageBackground } from '$lib/stores/pageBackground.svelte';
	import Slider from './Slider.svelte';
	import { chatEssay } from '$lib/stores/chatEssay.svelte';
	import { titleOf, findSetting } from '$lib/settings';

	let { assistantName }: { assistantName: string } = $props();

	// Each font option is set in the face it picks, whatever is chosen now:
	// the fitted faces (app.css) read as large as the sans at one size.
	const FACE = {
		sans: "font-family: 'Avenir', sans-serif",
		serif: 'font-family: var(--font-fit-serif-text)',
		mono: 'font-family: var(--font-fit-mono-text)',
	};

	const FONTS = [
		{ value: 'sans', label: 'Sans serif', style: FACE.sans },
		{ value: 'serif', label: 'Serif', style: FACE.serif },
		{ value: 'mono', label: 'Mono', style: FACE.mono },
	] as const satisfies readonly { value: FontMode; label: string; style: string }[];

	const HEADING_FONTS = [
		{ value: 'serif', label: 'Serif', style: FACE.serif },
		{ value: 'sans', label: 'Sans serif', style: FACE.sans },
		{ value: 'mono', label: 'Mono', style: FACE.mono },
	] as const satisfies readonly { value: HeadingFont; label: string; style: string }[];

	const SIZES = [
		{ value: 's', label: 'Small' },
		{ value: 'm', label: 'Medium' },
		{ value: 'l', label: 'Large' },
	] as const satisfies readonly { value: TextSize; label: string }[];

	const GLASS = [
		{ value: 'none', label: 'None' },
		{ value: 'low', label: 'Low' },
		{ value: 'medium', label: 'Medium' },
		{ value: 'high', label: 'High' },
	] as const satisfies readonly { value: GlassLevel; label: string }[];

	const title = (id: string) => titleOf(findSetting(id)?.title ?? id, assistantName);

	const motionHelp = $derived(
		motion.device
			? 'Your device already asks for less motion, so the app keeps still either way.'
			: 'Things appear and close without sliding or fading.',
	);
</script>

<section class="group">
	<h2 class="settings-label">On this device</h2>
	<p class="lede">These stay on this device, so your phone and your Mac can differ.</p>

	<SettingRow id="glass" label={title('glass')} help="How much of the background picture shows through the sidebar and tabs. None makes them solid.">
		<Segmented id="glass-choice" label={title('glass')} value={glass.level} options={GLASS} onchange={(v) => glass.set(v)} />
	</SettingRow>

	<SettingRow id="page-background" label={title('page-background')} help="How strongly the background picture shows behind a page or a chat. Home always shows it in full.">
		<Slider value={pageBackground.percent} label={title('page-background')} onchange={(v) => pageBackground.set(v)} />
	</SettingRow>

	<SettingRow id="heading-font" label={title('heading-font')} help="The typeface for titles and headings everywhere in the app.">
		<Segmented id="heading-font-choice" label={title('heading-font')} value={pageDisplay.headingFont} options={HEADING_FONTS} onchange={(v) => pageDisplay.setHeadingFont(v)} />
	</SettingRow>

	<SettingRow id="reading-font" label={title('reading-font')} help="The typeface for text everywhere in the app, including the sidebar and menus. Code stays in the mono.">
		<Segmented id="reading-font-choice" label={title('reading-font')} value={pageDisplay.fontMode} options={FONTS} onchange={(v) => pageDisplay.setFontMode(v)} />
	</SettingRow>

	<SettingRow id="text-size" label={title('text-size')} help="How large the text you read is in pages, chat replies and the wiki. Labels and menus keep their size.">
		<Segmented id="text-size-choice" label={title('text-size')} value={pageDisplay.textSize} options={SIZES} onchange={(v) => pageDisplay.setTextSize(v)} />
	</SettingRow>

	<!-- The three choices above, shown where you make them. It is set as a
	     page is (lib/styles/prose.css), so it is what a page will look like. -->
	<div class="sample prose" aria-label="Sample of the fonts and text size">
		<h3>A heading on a page</h3>
		<p>This is the text of a page, a chat reply or a wiki article, in the fonts and the size you chose above.</p>
	</div>

	<SettingRow id="chat-essay" label="Essay layout for chats" help="Replies are set in the serif under the chat's name, with charts and tables framed. You can also switch it from a chat's menu.">
		<Switch checked={chatEssay.on} label="Essay layout for chats" onchange={(on) => chatEssay.set(on)} />
	</SettingRow>

	<SettingRow id="reduce-motion" label={title('reduce-motion')} help={motionHelp}>
		<Switch
			checked={motion.reduced}
			label={title('reduce-motion')}
			disabled={motion.device}
			onchange={(on) => motion.set(on ? 'reduce' : 'device')}
		/>
	</SettingRow>
</section>

<style>
	.group {
		padding: 32px 0 8px;
	}

	.sample {
		margin: 8px 0 24px;
		padding: 16px 24px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
	}

	.sample :global(:is(h3, p)) {
		margin: 0;
	}

	.sample :global(p) {
		margin-top: 8px;
	}

	.lede {
		margin: 0 0 8px;
		font-size: 13px;
		line-height: 1.45;
		color: var(--color-foreground-muted);
	}
</style>
