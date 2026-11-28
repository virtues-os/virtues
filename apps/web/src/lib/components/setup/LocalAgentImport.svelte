<!--
	Import the chats an AI agent keeps on this computer: Hermes Agent
	(~/.hermes/state.db, plus one per profile) or OpenClaw
	(~/.openclaw/agents/<id>/agent/openclaw-agent.sqlite). StepChats mounts
	one per agent, as a row of its framed list: the agent's name, one line
	under it, and the row's action at the right.

	In the Mac app, the row's Import finds the agent's databases and uploads
	a snapshot of each (`local_agent_stores` and `local_agent_snapshot` in
	src-tauri/src/local_agents.rs, shell surface 18), one after another,
	because the server reads one import at a time. In a browser, in an older
	app, when nothing is found, or after a copy fails, "Choose file" takes
	the file instead, and the lines under the row say where the agent keeps
	it. Either way the file goes through the chat import, which follows the
	run to its summary (`importFile`). Each import that finishes calls
	`onimported`, so the step reads the server's history again. A failed
	import or copy is said in the step's own words (importError.ts), and the
	error itself goes to the console.
-->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Button from '$lib/components/Button.svelte';
	import { importFile, isAbort, type ImportPhase } from '$lib/imports';
	import { shellSupports } from '$lib/tauri/bridge';
	import { isAppleKeyboard, isTauri } from '$lib/utils/platform';
	import { importErrorLine } from './importError';

	let {
		kind,
		arrived = null,
		onimported
	}: {
		kind: 'hermes' | 'openclaw';
		/** The step's line for this agent's chats on the server, when any are. */
		arrived?: string | null;
		/** One import finished. */
		onimported?: () => void;
	} = $props();

	/** The shell surface that has the two commands (src-tauri/src/lib.rs). */
	const LOCAL_AGENT_SURFACE = 18;

	const AGENTS = {
		hermes: {
			name: 'Hermes Agent',
			fileName: 'state.db',
			accept: '.db,.sqlite,.zip',
			where: [
				'Hermes Agent keeps its chats in state.db, in the .hermes folder in your home folder.',
				'A named profile has its own state.db in .hermes/profiles.'
			]
		},
		openclaw: {
			name: 'OpenClaw',
			fileName: 'openclaw-agent.sqlite',
			accept: '.sqlite,.db,.jsonl,.zip',
			where: [
				'OpenClaw keeps its chats in openclaw-agent.sqlite, in .openclaw/agents/main/agent in your home folder.',
				'An older OpenClaw keeps them in .openclaw/agents/main/sessions. Compress that folder and choose the zip.'
			]
		}
	} as const;
	const agent = $derived(AGENTS[kind]);

	/** A Mac, in the app or a browser: the only file dialog that hides
	 *  dot-folders behind Command-Shift-period. An iPad reports a Mac
	 *  platform too, and has touch points. */
	const onMac = isAppleKeyboard && typeof navigator !== 'undefined' && !navigator.maxTouchPoints;

	/** The databases the Mac app found, by label; null until it has looked. */
	let stores = $state<{ label: string }[] | null>(null);
	let looked = $state(false);
	/** A copy failed, so the file input is offered under the button. */
	let copyFailed = $state(false);
	let busy = $state(false);
	let status = $state<string | null>(null);
	let results = $state<string[]>([]);
	let problems = $state<string[]>([]);
	let fileInput = $state<HTMLInputElement | null>(null);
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
			// The file input below still works; the button needs the app.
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

	/** Upload one file and follow its import, keeping its summary or reason. */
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
					problems = [...problems, `${store.label}: The app couldn't copy these chats. Choose the file instead.`];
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

	async function onPick(e: Event) {
		const input = e.target as HTMLInputElement;
		const files = [...(input.files ?? [])];
		input.value = '';
		if (!files.length || busy) return;
		busy = true;
		results = [];
		problems = [];
		try {
			for (const file of files) await bringIn(file.name, file);
		} catch {
			// Leaving the page stops the following; the import carries on.
		} finally {
			busy = false;
			status = null;
		}
	}

	/** The file is chosen by hand: nothing was found, the app can't look, or
	 *  a copy failed. */
	const picking = $derived(!stores?.length || copyFailed);

	const line = $derived.by(() => {
		if (arrived) return arrived;
		if (!looked || stores?.length) return 'Keeps its chats on this computer.';
		if (stores) return 'No chats were found on this computer. Choose the file instead.';
		return 'Keeps its chats on this computer. Choose its file.';
	});
</script>

<div class="agent">
	<div class="agent-head">
		<span class="agent-words">
			<span class="agent-name">{agent.name}</span>
			<span class="agent-sub">{line}</span>
		</span>
		{#if looked}
			{#if stores?.length}
				<Button variant="secondary" disabled={busy} onclick={importFound} label="Import from {agent.name}">Import</Button>
			{:else}
				<Button variant="secondary" disabled={busy} onclick={() => fileInput?.click()}>Choose file</Button>
			{/if}
		{/if}
	</div>

	{#if looked && (picking || status || results.length || problems.length)}
		<div class="agent-more">
			{#if picking}
				{#each agent.where as where}
					<p>{where}</p>
				{/each}
				{#if onMac}
					<p>In the file dialog, press Command, Shift and the period key together to show hidden folders.</p>
				{/if}
				{#if copyFailed && stores?.length}
					<div class="agent-again">
						<Button variant="secondary" disabled={busy} onclick={() => fileInput?.click()}>Choose file</Button>
					</div>
				{/if}
				<input
					bind:this={fileInput}
					class="agent-hidden"
					type="file"
					aria-label="{agent.name} file"
					tabindex="-1"
					accept={agent.accept}
					multiple
					disabled={busy}
					onchange={onPick}
				/>
			{/if}
			{#if status}
				<p role="status">{status}</p>
			{/if}
			{#each results as said}
				<p class="agent-said">{said}</p>
			{/each}
			{#each problems as problem}
				<p role="alert" class="agent-said">{problem}</p>
			{/each}
		</div>
	{/if}
</div>

<style>
	/* One row of StepChats' framed list. */
	.agent-head {
		display: flex;
		align-items: center;
		gap: 16px;
		padding: 8px 16px;
	}
	.agent-words {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.agent-name {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.agent-sub {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	.agent-more {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 0 16px 12px;
	}
	.agent-more p {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}
	.agent-more p.agent-said {
		color: var(--color-foreground);
	}
	.agent-again {
		margin-top: 4px;
	}
	.agent-hidden {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}
</style>
