<script lang="ts">
	import { DEFAULT_ASSISTANT_NAME } from '$lib/settings';
	/**
	 * Every Settings page has the same top: the title and one sentence.
	 * Section pages (SettingsSection) and the pages a row opens (Keys,
	 * Devices, What AI has cost…) all use this, so the room reads as one
	 * place, at one width (`--page-settings`, this room's Reading).
	 *
	 * On the phone the way back is a chip in the top bar beside the ∴
	 * (BackChip), since the phone has no page bar, and the title sits right
	 * under the bar. Drawn outside a tab, where the bar has no slot for it,
	 * the link stands above the title instead. On a computer the page bar
	 * goes back, its page name opens the path up to Settings, and ⌘, opens
	 * Settings, so the link would only take height.
	 * `width` is `medium` for a page that holds a table and `full` for
	 * Appearance, which draws a preview beside its settings. You can change a
	 * page's width from the page bar (stores/pageWidth.svelte.ts).
	 */
	import type { Snippet } from 'svelte';
	import { openSettingsPage } from '$lib/settings/focus';
	import { usePageWidth } from '$lib/stores/pageWidth.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { usePhoneTitle } from '$lib/stores/paneActions.svelte';
	import BackChip from './BackChip.svelte';

	let {
		title,
		lede,
		back = { route: '/virtues', label: 'Settings' },
		assistantName = DEFAULT_ASSISTANT_NAME,
		width = 'reading',
		actions,
		children,
	}: {
		title: string;
		lede?: string;
		/** Where the phone's link at the top goes: Settings, or the page this one opens from. */
		back?: { route: string; label: string };
		/** For the tab label of the page the back link opens. */
		assistantName?: string;
		width?: 'reading' | 'medium' | 'full';
		/** A control beside the title, such as Add a key. */
		actions?: Snippet;
		children?: Snippet;
	} = $props();

	const pageWidth = usePageWidth(() => width, { reading: 'var(--page-settings)' });
	const phoneBack = usePhoneTitle(() => backChip);
	const goBack = () => openSettingsPage(back.route, assistantName);
</script>

{#snippet backChip()}
	<BackChip label={back.label} onclick={goBack} />
{/snippet}

<div class="page" class:under-bar={phoneBack.inBar} style:max-width={pageWidth.css}>
	{#if mobileLayout.isMobile && !phoneBack.inBar}
		<button type="button" class="back" onclick={goBack}>
			<svg viewBox="0 0 24 24" aria-hidden="true" width="16" height="16">
				<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.7" d="M15 6l-6 6l6 6" />
			</svg>
			{back.label}
		</button>
	{/if}
	<div class="head">
		<h1 data-page-heading>{title}</h1>
		{#if actions}<div class="actions">{@render actions()}</div>{/if}
	</div>
	{#if lede}<p class="lede">{lede}</p>{/if}
	{@render children?.()}
</div>

<style>
	/* Border-box, as the landing is, so the text column is the same width on both. */
	.page {
		box-sizing: border-box;
		margin: 0 auto;
		padding: 32px 32px 96px;
	}

	/* With the way back up in the bar, the title stands where the landing's
	   does, so moving between Settings pages keeps it in one place. */
	.page.under-bar {
		padding-top: 44px;
	}

	.back {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		margin: 0 0 20px -4px;
		padding: 4px;
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		font: inherit;
		font-size: 14px;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: color var(--motion-hover-out) var(--ease-premium);
	}

	.back:hover {
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}

	.head {
		display: flex;
		align-items: flex-end;
		justify-content: space-between;
		gap: 16px;
	}

	h1 {
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 1.1;
		margin: 0;
	}

	.actions {
		flex: none;
		padding-bottom: 4px;
	}

	/* A section heading on any Settings page: the app's serif h2 at the
	   heading step. Set here, once, for every page this frame holds. */
	.page :global(.settings-label) {
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		font-weight: 400;
		line-height: 1.3;
		letter-spacing: normal;
		margin: 0 0 8px;
	}

	/* A page that opens with where things stand: one serif sentence, the
	   facts behind it in `.settings-sub`, and a closing `.settings-aside`
	   that points to the manual. `.settings-link` is a button worded as a
	   link inside that prose. A failed load is LoadError, and the server's
	   own error text under it is ServerSaid. */
	.page :global(.settings-lead) {
		margin: 32px 0 0;
		font-family: var(--font-serif);
		font-size: 28px;
		font-weight: 400;
		line-height: 1.25;
		color: var(--color-foreground);
	}

	.page :global(.settings-sub) {
		margin: 8px 0 0;
		max-width: 60ch;
		font-size: 14px;
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}

	.page :global(.settings-aside) {
		margin: 32px 0 0;
		font-size: 13px;
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}

	.page :global(:is(.settings-sub, .settings-aside) a),
	.page :global(.settings-link) {
		color: var(--color-primary);
		text-decoration: none;
	}

	.page :global(.settings-link) {
		padding: 0;
		border: none;
		background: none;
		font: inherit;
		cursor: pointer;
	}

	.lede {
		margin: 8px 0 24px;
		font-size: 15px;
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}

	@media (max-width: 767px) {
		.page {
			padding: 24px 16px 64px;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.back {
			transition: none;
		}
	}
</style>
