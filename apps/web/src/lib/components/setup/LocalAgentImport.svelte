<!--
	An AI agent that keeps its chats on this computer: Hermes Agent
	(~/.hermes/state.db, plus one per profile) or OpenClaw
	(~/.openclaw/agents/<id>/agent/openclaw-agent.sqlite). StepChats mounts
	one per agent as a row of its framed list (ChatsRow).

	In the Mac app, the row looks for the agent's databases and, when it finds
	any, offers Import. Import uploads a snapshot of each one
	(`local_agent_stores` and `local_agent_snapshot` in
	src-tauri/src/local_agents.rs, shell surface 18), one after another,
	because the server reads one import at a time. Each import that finishes
	calls `onimported`, so the step reads the server's history again.

	Anywhere else, or when nothing is found or a copy fails, the row has no
	button. Its detail says which file to choose with the step's one "Choose a
	file", which takes agent files as well as exports. A failed import or copy
	is said in the step's own words (importError.ts), and the error itself
	goes to the console.
-->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Button from '$lib/components/Button.svelte';
	import { importFile, isAbort, type ImportPhase } from '$lib/imports';
	import { shellSupports } from '$lib/tauri/bridge';
	import { isAppleKeyboard, isTauri } from '$lib/utils/platform';
	import { chatMark } from '$lib/sources/brands';
	import ChatsRow from './ChatsRow.svelte';
	import { importErrorLine } from './importError';

	let {
		kind,
		arrived = null,
		delay = 0,
		onimported
	}: {
		kind: 'hermes' | 'openclaw';
		/** The step's line for this agent's chats on the server, when any are. */
		arrived?: string | null;
		/** When the row rises in, in seconds. */
		delay?: number;
		/** One import finished. */
		onimported?: () => void;
	} = $props();

	/** The shell surface that has the two commands (src-tauri/src/lib.rs). */
	const LOCAL_AGENT_SURFACE = 18;

	const AGENTS = {
		hermes: {
			name: 'Hermes Agent',
			fileName: 'state.db',
			choose: 'Choose state.db from .hermes in your home folder. A profile keeps its own in .hermes/profiles.',
			found: 'Import copies its chats from .hermes in your home folder, with each profile.'
		},
		openclaw: {
			name: 'OpenClaw',
			fileName: 'openclaw-agent.sqlite',
			choose:
				'Choose openclaw-agent.sqlite from .openclaw/agents/main/agent in your home folder. For an older OpenClaw, zip .openclaw/agents/main/sessions and choose the zip.',
			found: 'Import copies its chats from .openclaw in your home folder.'
		}
	} as const;
	const agent = $derived(AGENTS[kind]);

	/** A Mac, in the app or a browser: the only file dialog that hides
	 *  dot-folders behind Command-Shift-period. An iPad reports a Mac
	 *  platform too, and has touch points. */
	const onMac = isAppleKeyboard && typeof navigator !== 'undefined' && !navigator.maxTouchPoints;

	/** The databases the Mac app found, by label; null when it can't look. */
	let stores = $state<{ label: string }[] | null>(null);
	let looked = $state(false);
	/** A copy failed, so the detail says which file to choose instead. */
	let copyFailed = $state(false);
	let busy = $state(false);
	let status = $state<string | null>(null);
	let results = $state<string[]>([]);
	let problems = $state<string[]>([]);
	const stop = new AbortController();
	onDestroy(() => stop.abort());

	async function tauriInvoke<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
		const { invoke } = await import('@tauri-apps/api/core');
		return invoke<T>(cmd, args);
	}

	onMount(async () => {
		try {
			if (isTauri && (await shellSupports(LOCAL_AGENT_SURFACE))) {
				stores = await tauriInvoke<{ label: string }[]>('local_agent_stores', { kind });
			}
		} catch {
			// The step's file button still takes the file by hand.
			stores = null;
		} finally {
			looked = true;
		}
	});

	function phaseLine(label: string, phase: ImportPhase): string {
		return phase.step === 'uploading'
			? `Uploading the chats from ${label}, ${phase.percent}% sent.`
			: `Reading the chats from ${label}…`;
	}

	/** Upload one copy and follow its import, keeping its summary or reason. */
	async function bringIn(label: string, file: File) {
		try {
			const said = await importFile('chat_import', file, {
				onPhase: (p) => (status = phaseLine(label, p)),
				signal: stop.signal
			});
			results = [...results, said];
			onimported?.();
		} catch (e) {
			if (isAbort(e)) throw e;
			problems = [...problems, `${label}: ${importErrorLine(e, 'agent')}`];
		}
	}

	/** Copy and upload each database the app found, one after another. */
	async function importFound() {
		if (!stores?.length || busy) return;
		busy = true;
		results = [];
		problems = [];
		try {
			for (const [index, store] of stores.entries()) {
				status = `Copying the chats from ${store.label}…`;
				let bytes: ArrayBuffer;
				try {
					bytes = await tauriInvoke<ArrayBuffer>('local_agent_snapshot', { kind, index });
				} catch (e) {
					console.error('[setup] copying an agent database failed', e);
					problems = [...problems, `${store.label}: The app couldn't copy these chats. Use Choose a file instead.`];
					copyFailed = true;
					continue;
				}
				await bringIn(store.label, new File([bytes], agent.fileName));
			}
		} catch (e) {
			if (!isAbort(e)) problems = [...problems, importErrorLine(e, 'agent')];
		} finally {
			busy = false;
			status = null;
		}
	}

	/** The file is chosen by hand: the app can't look, found nothing, or a
	 *  copy failed. */
	const picking = $derived(!stores?.length || copyFailed);

	const line = $derived.by(() => {
		if (arrived) return arrived;
		if (!looked) return 'Keeps its chats on this computer.';
		if (stores?.length) return 'Found on this computer.';
		if (stores) return 'Not found on this computer.';
		return 'Its chat file is in a hidden folder.';
	});
</script>

{#snippet importAction()}
	<Button variant="secondary" disabled={busy} onclick={importFound} label="Import from {agent.name}">Import</Button>
{/snippet}

{#snippet progress()}
	{#if status}<p role="status">{status}</p>{/if}
	{#each results as said}<p class="agent-said">{said}</p>{/each}
	{#each problems as problem}<p role="alert" class="agent-said">{problem}</p>{/each}
{/snippet}

<ChatsRow
	id="chats-{kind}"
	mark={chatMark(kind)}
	name={agent.name}
	{line}
	{delay}
	action={looked && stores?.length ? importAction : undefined}
	below={status || results.length || problems.length ? progress : undefined}
>
	{#snippet detail()}
		{#if picking}
			<p>{agent.choose}</p>
			{#if onMac}<p>In the file dialog, press Command-Shift-period to see hidden folders.</p>{/if}
		{:else}
			<p>{agent.found}</p>
		{/if}
	{/snippet}
</ChatsRow>

<style>
	p.agent-said {
		color: var(--color-foreground);
	}
</style>
