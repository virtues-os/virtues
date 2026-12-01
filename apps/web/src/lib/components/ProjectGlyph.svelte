<script lang="ts">
	/**
	 * A thread's mark, the same on every surface that shows one: the emoji or
	 * icon the user picked, else one chosen from its name (threads/icon.ts),
	 * in the color the user picked, else in the text color around it.
	 *
	 * `inherit` leaves the color to a host that already paints it, such as a
	 * tinted chip whose background and glyph are mixed from the same color.
	 * `tinted` always colors it: the picked color, else the one the thread's
	 * pin and its dots in the week wear, so a thread looks the same in a list
	 * of threads as in the chart.
	 */
	import Icon from '$lib/components/Icon.svelte';
	import { accentCss, projectColor } from '$lib/sidebar/pin-colors';
	import { threadIcon } from '$lib/threads/icon.svelte';

	interface Props {
		project: { id: string; name?: string | null; icon?: string | null; accent_color?: string | null };
		size?: number;
		inherit?: boolean;
		tinted?: boolean;
	}

	let { project, size = 15, inherit = false, tinted = false }: Props = $props();

	const icon = $derived(threadIcon(project));
	const tint = $derived(inherit ? null : tinted ? projectColor(project) : accentCss(project.accent_color));
</script>

{#if icon}
	<Icon
		{icon}
		width={size}
		height={size}
		style={tint ? `color: ${tint}` : undefined}
		aria-hidden="true"
	/>
{:else}
	<!-- The word lists are still loading: an empty mark that holds its space. -->
	<span class="pending" style:width="{size}px" style:height="{size}px" aria-hidden="true"></span>
{/if}

<style>
	.pending {
		display: inline-block;
		flex: none;
	}
</style>
