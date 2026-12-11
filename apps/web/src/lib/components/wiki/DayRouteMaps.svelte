<!--
	DayRouteMaps: where the phone was on a day, as `dayRoute` reads it. One
	map of the day's city, and a second beside it on a day with a long move.
	A stretch the phone went quiet across is dashed, and the caption says so.
	The day line (DayHours) draws it.
-->
<script lang="ts">
	import MovementMap from "$lib/components/timeline/MovementMap.svelte";
	import type { DayRoute } from "$lib/wiki/dayRoute";
	import DayCard from "./DayCard.svelte";

	interface Props {
		route: DayRoute;
		height?: number;
		/** Whether the maps pan and zoom. A still map lets a click or a scroll pass through. */
		interactive?: boolean;
	}

	let { route, height = 220, interactive = false }: Props = $props();
</script>

<figure class="day-route">
	<DayCard flush>
		<div class="panels" class:two={!!route.city && !!route.long}>
			{#if route.city}
				<MovementMap track={route.city.track} stops={route.city.stops} {height} {interactive} />
			{/if}
			{#if route.long}
				<MovementMap track={route.long.track} stops={route.long.stops} {height} {interactive} />
			{/if}
		</div>
	</DayCard>
	<figcaption>Where your phone was.{#if route.quiet}{" "}Dashed where it went quiet.{/if}</figcaption>
</figure>

<style>
	.day-route {
		margin: 0;
	}

	.panels {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 1px;
		background: var(--color-border);
	}

	/* The card is the map's frame, so the map brings no edge of its own. */
	.panels :global(.movement-map) {
		border: none;
		border-radius: 0;
	}

	.panels.two {
		grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
	}

	figcaption {
		margin-top: 0.5rem;
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		line-height: 1.45;
		color: var(--color-foreground-subtle);
	}

	@media (max-width: 560px) {
		.panels.two {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
