<script lang="ts">
	/**
	 * One skill on the Skills page: a picture, its name, and a line or two.
	 *
	 * The picture is the skill's own page when it has one, drawn at desktop
	 * size and scaled to the card, so the card shows the real page with
	 * today's data. It loads when the card comes into view, because each one
	 * opens a frame and runs the page's queries.
	 *
	 * A skill with no page shows words in the reading face: what its latest
	 * run left (`lastMade`), and what it is for when no run has left a line
	 * to show. A skill started in a chat records no run, so one that is
	 * only ever started there shows what it is for.
	 *
	 * The picture and the name both open the skill. `end` is a control on the
	 * name's row, such as the switch a skill that came with your server has.
	 *
	 * `compact` is the phone's card: no picture, so no frame loads. It is a
	 * card of words: the name, what its latest run left or what it is for,
	 * and the line. A tap anywhere on it opens the skill, except on `end`.
	 */
	import type { Snippet } from 'svelte';
	import type { Skill } from '$lib/api/client';
	import FaceFrame from '$lib/components/skills/FaceFrame.svelte';
	import { isPlainSite } from '$lib/skills/kind';
	import { lastMade } from '$lib/skills/standing';

	let {
		skill,
		line,
		needs = false,
		onopen,
		onmenu,
		end,
		compact = false,
	}: {
		skill: Skill;
		/** The line under the name: when it runs, how its last run went, or what it needs. */
		line: string;
		/** The line says the skill needs you. */
		needs?: boolean;
		onopen: () => void;
		onmenu?: (e: MouseEvent) => void;
		end?: Snippet;
		/** The phone's card of words, with no picture. */
		compact?: boolean;
	} = $props();

	// The size the page is drawn at before it is scaled to the card.
	const DRAWN_WIDTH = 1120;
	const DRAWN_HEIGHT = 700;

	let shot = $state<HTMLElement | null>(null);
	let width = $state(0);
	let seen = $state(false);

	$effect(() => {
		if (!shot || seen || !skill.has_face) return;
		const watch = new IntersectionObserver(
			(entries) => {
				if (entries.some((e) => e.isIntersecting)) seen = true;
			},
			{ rootMargin: '200px' }
		);
		watch.observe(shot);
		return () => watch.disconnect();
	});

	const made = $derived(skill.has_face ? '' : lastMade(skill));
	/** The compact card's middle line: what the latest run left, or what the skill is for. */
	const said = $derived(lastMade(skill) || skill.description || '');
	// One that has something to run and is turned off is drawn at half strength.
	const off = $derived(!skill.enabled && !isPlainSite(skill));
</script>

{#if compact}
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="skill-card compact" class:off oncontextmenu={onmenu}>
	<div class="head">
		<!-- The name's button covers the card, so the whole card opens the skill. -->
		<button type="button" class="name cover" onclick={onopen}>{skill.name}</button>
		{#if end}<span class="end">{@render end()}</span>{/if}
	</div>
	{#if said}
		<span class="said-line" class:for={!lastMade(skill)}>{said}</span>
	{/if}
	<span class="line" class:needs>{line}</span>
</div>
{:else}
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="skill-card" oncontextmenu={onmenu}>
	<!-- The name below is the card's button for the keyboard and a screen reader. -->
	<button
		type="button"
		class="shot"
		class:words={!skill.has_face}
		class:off
		tabindex="-1"
		aria-hidden="true"
		bind:this={shot}
		bind:clientWidth={width}
		onclick={onopen}
	>
		{#if skill.has_face}
			{#if seen && width > 0}
				<span
					class="drawn"
					style:width="{DRAWN_WIDTH}px"
					style:height="{DRAWN_HEIGHT}px"
					style:transform="scale({width / DRAWN_WIDTH})"
				>
					<FaceFrame skillId={skill.id} height="{DRAWN_HEIGHT}px" keepAlive={false} />
				</span>
			{/if}
		{:else if made}
			<span class="said">{made}</span>
		{:else if skill.description}
			<span class="said for">{skill.description}</span>
		{/if}
	</button>
	<div class="head">
		<button type="button" class="name" class:off onclick={onopen}>{skill.name}</button>
		{@render end?.()}
	</div>
	{#if (made || skill.has_face) && skill.description}
		<span class="line">{skill.description}</span>
	{/if}
	<span class="line" class:needs>{line}</span>
</div>
{/if}

<style>
	.skill-card {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
		text-align: left;
	}
	.shot {
		position: relative;
		display: block;
		width: 100%;
		aspect-ratio: 8 / 5;
		margin: 0 0 4px;
		padding: 0;
		overflow: hidden;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-surface);
		font: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
		transition:
			transform var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium),
			opacity var(--motion-state) var(--ease-premium);
	}
	.shot:hover {
		border-color: var(--color-border-strong, var(--color-foreground-disabled));
		transition-duration: var(--motion-hover-in);
	}
	.shot:active {
		transform: scale(0.985);
	}
	/* Words are set on a tinted tile with no edge, so a tile of words does
	   not read as a picture of a page. */
	.shot.words {
		/* A button centers what it holds. The words start at the tile's top. */
		display: flex;
		align-items: flex-start;
		padding: 16px;
		border-color: transparent;
		background: var(--color-surface-elevated);
	}
	.shot.words:hover {
		border-color: var(--color-border);
	}
	.shot.off {
		opacity: 0.5;
	}
	.drawn {
		position: absolute;
		top: 0;
		left: 0;
		display: block;
		transform-origin: top left;
		/* A picture of the page. Opening the card opens the page. */
		pointer-events: none;
	}
	.drawn :global(iframe.face-frame) {
		border: none;
		border-radius: 0;
	}
	.said {
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		overflow: hidden;
		font-family: var(--font-serif);
		font-size: 19px;
		line-height: 1.3;
		color: var(--color-foreground);
	}
	.said.for {
		color: var(--color-foreground-muted);
	}
	.head {
		display: flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
	}
	.name {
		flex: 1;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--text-label);
		font-weight: 400;
		color: var(--color-foreground);
		text-align: left;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
	}
	.name.off {
		color: var(--color-foreground-muted);
	}
	.line {
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.line.needs {
		color: var(--color-foreground-muted);
	}

	/* The phone's card: words on a surface with a hairline edge. */
	.compact {
		position: relative;
		padding: 12px 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		transition:
			transform var(--motion-release) var(--ease-premium),
			opacity var(--motion-state) var(--ease-premium);
	}
	.compact.off {
		opacity: 0.5;
	}
	.compact:has(.cover:active) {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}
	.compact .name {
		font-size: 1rem;
		-webkit-tap-highlight-color: transparent;
	}
	.cover::after {
		content: '';
		position: absolute;
		inset: 0;
		border-radius: var(--radius-xl);
	}
	/* The switch stands over the cover, so a tap on it is the switch's. */
	.end {
		position: relative;
		z-index: 1;
		display: flex;
	}
	.said-line {
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		overflow: hidden;
		font-size: var(--text-label);
		line-height: 1.4;
		color: var(--sidebar-ink);
	}
	.said-line.for {
		color: var(--color-foreground-muted);
	}
	@media (prefers-reduced-motion: reduce) {
		.shot:active,
		.compact:has(.cover:active) {
			transform: none;
		}
	}
</style>
