<!--
	The getting-started room's button: the app's Button under the room's three
	words. `primary` is the thing to do, `quiet` a bordered second choice, and
	`plain` the way back, with no box.
-->
<script lang="ts">
	// TODO(2026-12-07): migrate IntegrationsPicker, ConnectAiActions and
	// RoomControls onto Button directly and delete this file.
	import type { Snippet } from "svelte";
	import Button from "$lib/components/Button.svelte";

	interface Props {
		variant?: "primary" | "quiet" | "plain";
		type?: "button" | "submit";
		disabled?: boolean;
		title?: string;
		onclick?: () => void;
		children: Snippet;
	}
	let { variant = "quiet", type = "button", disabled = false, title, onclick, children }: Props = $props();

	const VARIANT = { primary: "primary", quiet: "secondary", plain: "ghost" } as const;
</script>

<Button variant={VARIANT[variant]} {type} {disabled} tip={title} {onclick}>
	{@render children()}
</Button>
