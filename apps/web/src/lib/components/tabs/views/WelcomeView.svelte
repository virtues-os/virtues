<script lang="ts">
	/**
	 * /welcome: the page Setup opens the app on, for Welcome's answer
	 * (setup/meet/answerPage.ts). It reads what the setup pass made and draws
	 * the answer's page (MeetHome). While the pass still writes, it reads
	 * again now and then, so days fill in. With nothing to show yet it says
	 * what comes and when.
	 */
	import { onDestroy, onMount } from "svelte";
	import { goto } from "$app/navigation";
	import { getProfile, getSetupMeet, type SetupMeet } from "$lib/api/client";
	import Page from "$lib/components/Page.svelte";
	import MeetHome from "$lib/components/setup/meet/MeetHome.svelte";
	import { pageFor, welcomeLine, type AnswerPage } from "$lib/components/setup/meet/answerPage";
	import { isStartWith, type StartWith } from "$lib/settings/startWith";
	import { assistantName } from "$lib/stores/assistantName.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import type { Tab } from "$lib/tabs/types";

	let { tab }: { tab: Tab; active: boolean } = $props();

	const AGAIN_MS = 15_000;

	let meet = $state<SetupMeet | null>(null);
	let startWith = $state<StartWith | null>(null);
	let failed = $state(false);
	let timer: ReturnType<typeof setTimeout> | null = null;
	let live = true;

	const name = $derived(assistantName.name);
	const page = $derived<AnswerPage | null>(meet ? pageFor(meet, startWith) : null);

	const HEADING: Record<AnswerPage, (name: string) => { title: string; line: string }> = {
		days: (n) => ({ title: "Your last week", line: `${n} read your last week and wrote it down.` }),
		numbers: () => ({ title: "Your normal", line: "Your sleep this week beside your own usual range, and your weeks compared." }),
		insights: (n) => ({ title: "What stood out", line: `${n} read your last week beside your own history.` }),
		threads: () => ({ title: "What you're in the middle of", line: "Keep the ones that are right. They stay in your sidebar." }),
		ownership: (n) => ({ title: `What ${n} has so far`, line: `Everything ${n} reads stays yours.` }),
	};
	const heading = $derived(
		page
			? HEADING[page](name)
			: { title: "Your week", line: meet ? welcomeLine(meet, null, name) : "" },
	);

	// On the desktop the page's title is its tab's label.
	$effect(() => {
		if (meet && tab.label !== heading.title) windowShellStore.updateTab(tab.id, { label: heading.title });
	});

	/** Why some days come later, said once under the page. */
	const note = $derived(
		meet?.pass.stopped_for_wallet
			? "Your wallet ran out, so your server stopped writing your days. It writes the rest once you top up in Settings › Billing."
			: meet?.pass.stopped_at_limit
				? "Your server writes more of your last week later, one day at a time."
				: null,
	);

	/** The pass is still writing: read again later. */
	function writing(m: SetupMeet): boolean {
		return m.pass.state === "running" || m.compose?.state === "running" || m.compose?.state === "waiting";
	}

	async function read() {
		timer = null;
		try {
			const next = await getSetupMeet();
			if (!live) return;
			meet = next;
			failed = false;
			if (writing(next)) timer = setTimeout(read, AGAIN_MS);
		} catch {
			if (!live) return;
			if (!meet) failed = true;
			timer = setTimeout(read, AGAIN_MS);
		}
	}

	onMount(() => {
		void assistantName.load();
		void getProfile().then(
			(p) => {
				if (live) startWith = isStartWith(p.start_with) ? p.start_with : null;
			},
			() => {
				// Without the profile the page is the days one, the default.
			},
		);
		void read();
	});
	onDestroy(() => {
		live = false;
		if (timer) clearTimeout(timer);
	});
</script>

<Page title={heading.title} description={heading.line} maxWidth="medium">
	{#if meet && page}
		<MeetHome {meet} {page} {name} onopen={(route) => void goto(route)} onkept={() => void projectStore.load()} />
		{#if note}<p class="welcome-quiet welcome-note">{note}</p>{/if}
	{:else if failed}
		<p class="welcome-quiet">Your server didn't answer. Reload to read your week again.</p>
	{/if}
</Page>

<style>
	.welcome-note {
		margin-top: 32px;
	}
	.welcome-quiet {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
</style>
