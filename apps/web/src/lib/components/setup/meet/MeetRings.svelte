<!--
	How far your server has read each source, as rings with no numbers: the
	server's progress, not a count of anything you did. A source whose
	progress the server can't tell (`progress: null`) turns slowly while it
	reads, and a source read through is a closed ring. Meet yourself's wait
	screen draws them large with their names, and the wall small under its
	title.
-->
<script lang="ts">
	import type { SetupMeetWall } from "$lib/api/client";

	let { sources, size = 34, labels = true }: { sources: SetupMeetWall["sources"]; size?: number; labels?: boolean } =
		$props();

	const R = 14;
	const C = 2 * Math.PI * R;

	function dash(s: SetupMeetWall["sources"][number]): string {
		if (s.state === "read") return `${C} 0`;
		const p = s.progress ?? 0.25;
		const len = Math.max(0.06, Math.min(1, p)) * C;
		return `${len} ${C}`;
	}
</script>

{#if sources.length}
	<ul class="meet-rings" class:labels aria-label="What your server has read">
		{#each sources as s (s.id)}
			<li class="meet-ring" title={s.label}>
				<svg
					class:turning={s.state === "reading" && s.progress === null}
					width={size}
					height={size}
					viewBox="0 0 34 34"
					role="img"
					aria-label={`${s.label}: ${s.state === "read" ? "read" : "reading"}`}
				>
					<circle class="rg-track" cx="17" cy="17" r={R} />
					<circle class="rg-fill" cx="17" cy="17" r={R} stroke-dasharray={dash(s)} transform="rotate(-90 17 17)" />
				</svg>
				{#if labels}<span class="rg-label">{s.label}</span>{/if}
			</li>
		{/each}
	</ul>
{/if}

<style>
	.meet-rings {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 16px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.meet-rings.labels {
		gap: 28px;
	}
	.meet-ring {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
	}
	.rg-track,
	.rg-fill {
		fill: none;
		stroke-width: 3;
	}
	.rg-track {
		stroke: color-mix(in srgb, var(--color-foreground) 12%, transparent);
	}
	.rg-fill {
		stroke: var(--color-foreground);
		stroke-linecap: round;
		transition: stroke-dasharray 0.8s var(--ease-premium);
	}
	.turning {
		animation: rg-turn 2.4s linear infinite;
	}
	@keyframes rg-turn {
		to {
			transform: rotate(360deg);
		}
	}
	.rg-label {
		font-size: var(--text-caption);
		line-height: 15px;
		color: var(--color-foreground-subtle);
	}
	@media (prefers-reduced-motion: reduce) {
		.turning {
			animation: none;
		}
		.rg-fill {
			transition: none;
		}
	}
</style>
