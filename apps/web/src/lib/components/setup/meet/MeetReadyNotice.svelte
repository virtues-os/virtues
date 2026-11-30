<!--
	Tells you when Meet yourself is ready, after you left its wait screen
	with "Open Virtues now". While the setup pass runs, the app shell checks
	every 30 seconds. When the page is composed and this device has not shown
	the wall for that pass, one toast says so, with Open, and stays until you
	act on it or close it. It says it once per pass on this device.

	The wall marks itself seen (`markMeetSeen`) for the pass it shows, so
	someone who waited on the page never gets the toast. A pass that never
	started, or one that ended without composing, says nothing.
-->
<script module lang="ts">
	const SEEN = "virtues:meet-seen";
	const TOLD = "virtues:meet-told";

	function read(key: string): string | null {
		try {
			return localStorage.getItem(key);
		} catch {
			return null;
		}
	}
	function write(key: string, value: string) {
		try {
			localStorage.setItem(key, value);
		} catch {
			/* private window: the toast may say it again, nothing worse */
		}
	}

	/** The wall calls this with its pass's start, so this device is not told
	 *  about a page it has already shown. */
	export function markMeetSeen(passStartedAt: string | null | undefined) {
		if (passStartedAt) write(SEEN, passStartedAt);
	}
</script>

<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { goto } from "$app/navigation";
	import { toast } from "svelte-sonner";
	import { getSetupMeet } from "$lib/api/client";

	const CHECK_EVERY_MS = 30_000;
	let timer: ReturnType<typeof setTimeout> | undefined;
	let stopped = false;

	async function check() {
		if (stopped) return;
		let meet;
		try {
			meet = await getSetupMeet();
		} catch {
			// An older server without the pass, or one that is away for a
			// moment: try again later.
			timer = setTimeout(check, CHECK_EVERY_MS);
			return;
		}
		const started = meet.pass.started_at;
		if (!started || meet.pass.state === "not_started") return;
		const composed = meet.compose?.state === "done";
		if (composed) {
			if (read(SEEN) !== started && read(TOLD) !== started) {
				write(TOLD, started);
				toast("Meet yourself is ready", {
					description: "Your server finished reading your last week.",
					duration: Number.POSITIVE_INFINITY,
					action: { label: "Open", onClick: () => void goto("/onboarding/meet") },
				});
			}
			return;
		}
		// Still running: keep checking. Ended without a page: nothing to say.
		if (meet.pass.state === "running" || meet.compose?.state === "running" || meet.compose?.state === "waiting") {
			timer = setTimeout(check, CHECK_EVERY_MS);
		}
	}

	onMount(() => {
		void check();
	});
	onDestroy(() => {
		stopped = true;
		clearTimeout(timer);
	});
</script>
