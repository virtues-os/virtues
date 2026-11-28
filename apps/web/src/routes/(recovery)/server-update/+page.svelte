<!--
	"Your server needs an update": this copy of the app needs a newer server
	than the one it reached ($lib/boxApi.ts, MIN_BOX_API). The app's gate sends
	people here instead of opening half-working. The update itself is the same
	one Settings runs (POST /api/system/update/apply, on every box since
	2026-07-28), so the screen can fix what it reports.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import { isMacOS } from "$lib/utils/platform";
	import StepFrame from "$lib/components/setup/StepFrame.svelte";
	import Button from "$lib/components/Button.svelte";
	import WaitingDots from "../WaitingDots.svelte";
	import { applyUpdate, getUpdateStatus, type UpdateStatus } from "$lib/api/client";
	import { boxApiVersion, MIN_BOX_API } from "$lib/boxApi";

	type Phase = "checking" | "available" | "none" | "updating" | "unreachable";
	let phase = $state<Phase>("checking");
	let status = $state<UpdateStatus | null>(null);
	let error = $state<string | null>(null);
	/** The update request is on its way: the button holds still so a second
	 *  press can't send it twice. */
	let starting = $state(false);

	/** A box downloading, migrating and restarting can take a while. */
	const UPDATE_WAIT_MS = 20 * 60_000;

	async function check() {
		phase = "checking";
		error = null;
		// Arrived here but the box is already new enough:
		// nothing to do, go back to the app.
		const v = await boxApiVersion(fetch, true);
		if (v !== null && v >= MIN_BOX_API) {
			window.location.replace("/");
			return;
		}
		try {
			status = await getUpdateStatus();
			phase = status.update_available ? "available" : "none";
		} catch {
			phase = "unreachable";
		}
	}

	async function update() {
		if (starting) return;
		starting = true;
		error = null;
		try {
			await applyUpdate();
		} catch (e) {
			console.error("[server-update] starting the update failed", e);
			error = "Your server couldn't start the update. Check that it's on and connected, then try again.";
			return;
		} finally {
			starting = false;
		}
		phase = "updating";
		const until = Date.now() + UPDATE_WAIT_MS;
		// The server goes away while it restarts. Once it has gone and come
		// back, its answer is final: new enough opens the app, and still too
		// old stops waiting instead of spinning out the full 20 minutes.
		let wentAway = false;
		while (Date.now() < until) {
			await new Promise((r) => setTimeout(r, 5000));
			const v = await boxApiVersion(fetch, true);
			if (v !== null && v >= MIN_BOX_API) {
				window.location.replace("/");
				return;
			}
			if (v === null) wentAway = true;
			else if (wentAway) break;
		}
		await check();
		// After `check`, which clears the note, so this one is seen.
		error = "Your server finished updating, but it's still not new enough for this app. Check for another update.";
	}

	onMount(() => void check());

	const title = $derived(phase === "updating" ? "Updating your server" : "Your server needs an update");
	const subtitle = $derived(
		phase === "checking"
			? "Checking for an update."
			: phase === "available"
				? "This version of the app needs a newer server."
				: phase === "updating"
					? "Your server is downloading and installing the update, then restarting."
					: phase === "none"
						? "This version of the app needs a newer server, and your server's update channel doesn't have one yet."
						: "Couldn't reach your server to check for an update.",
	);
	/** What follows the subtitle, in the page's body. */
	const detail = $derived(
		phase === "available"
			? `Updating to ${status?.latest ?? "the latest version"} takes a few minutes, and your server restarts once.`
			: phase === "updating"
				? "This page opens the app when it's done."
				: phase === "none"
					? "Check again later."
					: phase === "unreachable"
						? "Make sure it's on, then check again."
						: null,
	);
</script>

<svelte:head>
	<title>Update your server</title>
</svelte:head>

{#if isMacOS}<div class="setup-drag" data-tauri-drag-region aria-hidden="true"></div>{/if}

<main class="setup">
	<div>
		<StepFrame {title} {subtitle}>
			{#if detail}<p class="hint">{detail}</p>{/if}
			{#if phase === "checking" || phase === "updating"}
				<WaitingDots />
			{/if}
			{#if status && phase !== "checking"}
				<p class="hint">Your server is running {status.running_version}.</p>
			{/if}
			<p class="note" class:error={!!error} role={error ? "alert" : undefined}>{error ?? " "}</p>

			{#snippet actions()}
				{#if phase === "available"}
					<Button onclick={() => void update()} disabled={starting} loading={starting}>Update your server</Button>
				{:else if phase === "none" || phase === "unreachable"}
					<Button onclick={() => void check()}>Check again</Button>
				{/if}
			{/snippet}
		</StepFrame>
	</div>
</main>

<style>
	.hint {
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.note {
		min-height: 20px;
		margin: 12px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.note.error {
		color: var(--color-error);
	}
</style>
