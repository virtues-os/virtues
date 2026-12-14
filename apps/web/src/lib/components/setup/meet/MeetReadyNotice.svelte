<!--
	Tells you when your week is ready, after you left its wait screen with
	"Open Virtues now". While the setup pass runs, the app shell checks
	every 30 seconds. When the week is composed and this device has not gone
	into the app from it for that pass, one toast says so, with Open, and
	stays until you act on it or close it. It says it once per pass on this
	device. Open goes to Welcome's answer's page, covered once with Welcome
	home, as the end of Setup does.

	Setup marks the pass seen (`markMeetSeen`) when it opens the app, so
	someone who waited on the page never gets the toast. A pass that ended
	without composing says nothing.

	After "Skip for now" on the gate (`markMeetSkipped`), the pass has not
	started. The shell asks every five minutes whether there is enough to
	read (GET /api/setup/readiness): three of the last seven days with
	enough for a page, and something from an iPhone. Once there is, it
	starts the pass and goes on as above. Without the skip, a pass that
	never started is left alone, so a server set up before the pass existed
	never starts one by itself.
-->
<script module lang="ts">
	const SEEN = "virtues:meet-seen";
	const TOLD = "virtues:meet-told";
	const SKIPPED = "virtues:meet-skipped";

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

	/** The gate calls this on "Skip for now": the shell starts the pass once
	 *  there is enough to read. */
	export function markMeetSkipped() {
		write(SKIPPED, "yes");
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
	import { getProfile, getSetupMeet, getSetupReadiness, startSetupPass, type SetupMeet } from "$lib/api/client";
	import { isStartWith, type StartWith } from "$lib/settings/startWith";
	import { assistantName } from "$lib/stores/assistantName.svelte";
	import { WELCOME_ROUTE, markWelcomeHome, pageFor, routeFor, welcomeLine } from "./answerPage";

	const CHECK_EVERY_MS = 30_000;
	const READY_EVERY_MS = 5 * 60_000;
	/** The wall's sources only an iPhone sends. */
	const PHONE_SOURCES = ["health", "places", "photos"];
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
		if (!started || meet.pass.state === "not_started") {
			if (read(SKIPPED) === "yes") await startWhenReady();
			return;
		}
		const composed = meet.compose?.state === "done";
		if (composed) {
			// Already on the week's own page: it needs no notice.
			if (window.location.pathname === WELCOME_ROUTE) {
				markMeetSeen(started);
				return;
			}
			if (read(SEEN) !== started && read(TOLD) !== started) {
				write(TOLD, started);
				toast("Your week is ready", {
					description: "Your server finished reading your last week.",
					duration: Number.POSITIVE_INFINITY,
					action: { label: "Open", onClick: () => void open(meet) },
				});
			}
			return;
		}
		// Still running: keep checking. Ended without a page: nothing to say.
		if (meet.pass.state === "running" || meet.compose?.state === "running" || meet.compose?.state === "waiting") {
			timer = setTimeout(check, CHECK_EVERY_MS);
		}
	}

	/** Open the answer's page, covered once with Welcome home, as Setup
	 *  would have. */
	async function open(meet: SetupMeet) {
		let startWith: StartWith | null = null;
		let who = "";
		try {
			const p = await getProfile();
			startWith = isStartWith(p.start_with) ? p.start_with : null;
			who = p.preferred_name?.trim() ?? "";
		} catch {
			// Without the profile: the days page, and no name in the cover.
		}
		markMeetSeen(meet.pass.started_at);
		markWelcomeHome({ who, line: welcomeLine(meet, pageFor(meet, startWith), assistantName.name) });
		await goto(routeFor(meet, startWith));
	}

	/** After a skip: start the pass once there is enough to read, else ask
	 *  again later. */
	async function startWhenReady() {
		try {
			const ready = await getSetupReadiness();
			if (ready.enough_days && ready.sources.some((s) => PHONE_SOURCES.includes(s))) {
				await startSetupPass();
				timer = setTimeout(check, CHECK_EVERY_MS);
				return;
			}
		} catch {
			// An older server, or one away for a moment: ask again later.
		}
		if (!stopped) timer = setTimeout(check, READY_EVERY_MS);
	}

	onMount(() => {
		void check();
	});
	onDestroy(() => {
		stopped = true;
		clearTimeout(timer);
	});
</script>
