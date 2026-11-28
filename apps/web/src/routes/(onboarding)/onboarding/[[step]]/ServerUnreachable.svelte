<!--
	Setup's page when the server didn't answer its first read. "Try again"
	reloads the app. Where the device can tell this device being offline from
	the server being off or refusing it (the app's own copy on the phone and
	the Mac), "See what's wrong" opens the reconnect screen, which can also
	pair again.
-->
<script lang="ts">
	import { goto } from "$app/navigation";
	import StepFrame from "$lib/components/setup/StepFrame.svelte";
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import { reloadApp } from "$lib/reload";

	let { canDiagnose = false }: { canDiagnose?: boolean } = $props();
</script>

<StepFrame
	title="Couldn't reach your server"
	subtitle="Check that it's on and connected to the internet, then try again."
>
	{#snippet actions()}
		{#if canDiagnose}
			<TextAction quiet onclick={() => goto("/reconnect")}>See what's wrong</TextAction>
		{/if}
		<Button onclick={() => reloadApp()}>Try again</Button>
	{/snippet}
</StepFrame>
