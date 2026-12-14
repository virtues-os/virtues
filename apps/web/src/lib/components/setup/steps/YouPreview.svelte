<!--
	Look's picture of the app: a small Virtues window in the appearance and
	on the background picked beside it, where the assistant greets you, by
	name once one is saved. On a new server the names come later, in Meet
	the assistant, so the greeting has none. Everything in it comes from the
	step: the two names, the time of day where home is, and the server's own
	picture for the background. It shows no events, because it has none of
	yours to show.

	On a desktop layout it also draws how you move around the app: a sidebar
	column on the left, or three tabs along the top after the lights.

	The window sets its own `data-theme`, so it paints the appearance picked
	whatever the page around it paints. The bridged `--color-` tokens resolve
	on <html>, so the window resolves the few it uses again here, under its
	own theme.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import type { Theme } from "$lib/utils/theme";

	let {
		assistant,
		yourName,
		theme,
		zone,
		picture = null,
		pictureName = "",
		layout = null,
	}: {
		/** The assistant's name as typed, may be empty. */
		assistant: string;
		/** What the assistant calls you, as typed, may be empty. */
		yourName: string;
		theme: Theme;
		/** Home's time zone, for the time of day the window greets you in. */
		zone: string;
		/** A small picture of the background, or none. */
		picture?: string | null;
		/** The background's name, for the description. */
		pictureName?: string;
		/** How you move around the app: a sidebar column or tabs along the top. None on a phone. */
		layout?: "sidebar" | "tabs" | null;
	} = $props();

	let now = $state(new Date());
	onMount(() => {
		const id = setInterval(() => (now = new Date()), 60_000);
		return () => clearInterval(id);
	});

	/** The weekday and hour where home is, or on this device if the zone is unknown. */
	const local = $derived.by(() => {
		const parts = (timeZone?: string) => {
			const f = new Intl.DateTimeFormat("en-US", { weekday: "long", hour: "numeric", hourCycle: "h23", timeZone });
			const p = f.formatToParts(now);
			return { weekday: p.find((x) => x.type === "weekday")?.value ?? "", hour: Number(p.find((x) => x.type === "hour")?.value ?? 12) };
		};
		try {
			return parts(zone);
		} catch {
			return parts();
		}
	});
	const part = $derived(
		local.hour >= 5 && local.hour < 12 ? "morning" : local.hour >= 12 && local.hour < 17 ? "afternoon" : local.hour >= 17 && local.hour < 22 ? "evening" : "night",
	);
	const heading = $derived(`${local.weekday} ${part}`);
	const name = $derived(yourName.trim());
	const sign = $derived(assistant.trim() || "Your assistant");
	const greeting = $derived(
		part === "night" ? (name ? `Hello, ${name}.` : "Hello.") : name ? `Good ${part}, ${name}.` : `Good ${part}.`,
	);
	const described = $derived(
		`A Virtues window in ${theme === "asgard" ? "dark" : "light"} appearance${picture && pictureName ? `, on ${pictureName}` : ""}${layout === "tabs" ? ", with tabs along the top" : layout === "sidebar" ? ", with a sidebar" : ""}. ${sign} says: ${greeting}`,
	);
</script>

<div class="window" data-theme={theme} role="img" aria-label={described}>
	<div class="bar" aria-hidden="true">
		<span class="light"></span><span class="light"></span><span class="light"></span>
		{#if layout === "tabs"}
			<span class="tab-shape on"></span><span class="tab-shape"></span><span class="tab-shape"></span>
		{/if}
	</div>
	<div class="view" class:with-side={layout === "sidebar"} aria-hidden="true">
		{#if picture}
			{#key picture}<img class="ground" src={picture} alt="" decoding="async" />{/key}
		{/if}
		{#if layout === "sidebar"}
			<div class="side"><i></i><i></i><i></i><i></i></div>
		{/if}
		<span class="day">{heading}</span>
		<div class="stack">
			<div class="said">
				<span class="who">
					<svg width="12" height="12" viewBox="0 0 12 12"
						><circle cx="6" cy="2.5" r="1.6" /><circle cx="2.5" cy="9" r="1.6" /><circle cx="9.5" cy="9" r="1.6" /></svg
					>
					{sign}
				</span>
				<span class="greeting">{greeting}</span>
			</div>
			<div class="ask">
				<span>Ask {sign === "Your assistant" ? "your assistant" : sign}</span>
				<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"
					><circle cx="12" cy="12" r="9" /><path d="M12 16V8 M8.5 11.5L12 8l3.5 3.5" /></svg
				>
			</div>
		</div>
	</div>
</div>

<style>
	.window {
		/* Resolved again under the window's own theme (see the note above). */
		--color-background: var(--background);
		--color-surface: var(--surface);
		--color-border: var(--border);
		--color-border-subtle: var(--border-subtle);
		--color-foreground: var(--foreground);
		--color-foreground-subtle: var(--foreground-subtle);
		--color-foreground-disabled: var(--foreground-disabled);

		position: relative;
		box-sizing: border-box;
		height: 296px;
		overflow: hidden;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-background);
		color: var(--color-foreground);
		transition:
			background-color 0.4s var(--ease-premium),
			border-color 0.4s var(--ease-premium);
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 6px;
		box-sizing: border-box;
		height: 28px;
		padding-left: 12px;
		border-bottom: 1px solid var(--color-border-subtle);
		background: var(--color-surface);
	}
	.bar .light {
		box-sizing: border-box;
		width: 8px;
		height: 8px;
		border: 1px solid var(--color-border);
		border-radius: 50%;
	}
	/* Tabs on top: three tabs after the lights, the first selected. */
	.bar .tab-shape {
		box-sizing: border-box;
		width: 44px;
		height: 16px;
		border-radius: var(--radius-sm);
		background: var(--color-border-subtle);
		animation: you-fade 0.3s var(--ease-premium) backwards;
	}
	.bar .tab-shape:first-of-type {
		margin-left: 8px;
	}
	.bar .tab-shape.on {
		background: var(--color-background);
		border: 1px solid var(--color-border);
	}
	/* The sidebar: a column of rows on the left, the page beside it. */
	.view {
		--side: 0px;
	}
	.view.with-side {
		--side: 72px;
	}
	.side {
		position: absolute;
		left: 0;
		top: 0;
		bottom: 0;
		width: var(--side);
		box-sizing: border-box;
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 16px 12px;
		border-right: 1px solid var(--color-border-subtle);
		background: color-mix(in srgb, var(--color-surface) 80%, transparent);
		animation: you-fade 0.3s var(--ease-premium) backwards;
	}
	.side i {
		display: block;
		height: 6px;
		border-radius: var(--radius-full);
		background: var(--color-border);
	}
	.side i:first-child {
		width: 70%;
	}
	.view {
		position: absolute;
		inset: 28px 0 0;
		overflow: hidden;
	}
	.ground {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: center bottom;
		animation: you-fade 0.5s var(--ease-premium) backwards;
	}
	.day {
		position: absolute;
		left: calc(24px + var(--side));
		top: 16px;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.stack {
		position: absolute;
		left: calc(24px + var(--side));
		right: 24px;
		bottom: 20px;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.said,
	.ask {
		box-sizing: border-box;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		transition:
			background-color 0.4s var(--ease-premium),
			border-color 0.4s var(--ease-premium);
	}
	.said {
		padding: 12px 16px;
	}
	.who {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.who svg {
		flex: none;
		fill: var(--color-foreground);
	}
	.greeting {
		display: block;
		margin-top: 4px;
		overflow: hidden;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.ask {
		display: flex;
		align-items: center;
		justify-content: space-between;
		height: 40px;
		padding: 0 8px 0 16px;
		font-size: var(--text-label);
		color: var(--color-foreground-disabled);
	}
	.ask span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.ask svg {
		flex: none;
	}

	@keyframes you-fade {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.window,
		.said,
		.ask {
			transition: none;
		}
		.ground,
		.side,
		.bar .tab-shape {
			animation: none;
		}
	}
</style>
