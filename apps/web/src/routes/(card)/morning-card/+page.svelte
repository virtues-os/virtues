<script lang="ts">
	/**
	 * The morning card's window (src-tauri/src/morning_card.rs). The app asked
	 * the server for the card before it opened this window; a card that has
	 * nothing to show by the time the page loads puts itself away.
	 */
	import { onMount } from "svelte";
	import MorningCard from "$lib/components/morning/MorningCard.svelte";
	import { getMorning } from "$lib/api/client";
	import { morningCardDone, morningCardSize } from "$lib/tauri/bridge";
	import type { Morning } from "$lib/morning/morning";

	let morning = $state<Morning | null>(null);

	onMount(() => {
		getMorning()
			.then((m) => {
				if (m.enabled && m.yesterday) morning = m;
				else void morningCardDone();
			})
			.catch((e) => {
				console.error("[morning] could not load the card:", e);
				void morningCardDone();
			});
	});
</script>

<svelte:head><title>Morning</title></svelte:head>

{#if morning?.yesterday}
	{@const day = morning.yesterday}
	<MorningCard
		{day}
		today={morning.today}
		onresize={(width, height) => void morningCardSize(width, height)}
		onclose={() => void morningCardDone()}
		onopenday={() => void morningCardDone(day.route)}
	/>
{/if}
