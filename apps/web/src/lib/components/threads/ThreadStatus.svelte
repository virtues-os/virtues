<script lang="ts">
	/**
	 * A thread's status: one to three sentences on where it stands, then a
	 * line that says who wrote it and when, with Edit. The citation chips
	 * open what the status rests on, beside the thread.
	 *
	 * Writing it here makes it yours: the server marks it as written by you,
	 * clears its citations, and never rewrites it (agents/plan/thread-agent-plan.md).
	 */
	import type { ProjectDetail } from '$lib/api/client';
	import { TextAction } from '$lib';
	import { projectStore } from '$lib/stores/project.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { toast } from 'svelte-sonner';

	let { thread }: { thread: ProjectDetail } = $props();

	const ended = $derived(!!thread.archived_at);
	let editing = $state(false);
	let draft = $state('');
	$effect(() => {
		if (!editing) draft = thread.current_status ?? '';
	});

	const refs = $derived(Array.isArray(thread.current_status_refs) ? thread.current_status_refs : []);

	async function save() {
		editing = false;
		const next = draft.trim();
		if (next === (thread.current_status ?? '')) return;
		try {
			await projectStore.update(thread.id, { current_status: next || null });
		} catch (e) {
			console.error('[ThreadStatus] saving the status failed:', e);
			toast.error("Your server couldn't save that", { description: 'Nothing changed. Try again' });
		}
	}

	function day(iso: string): string {
		const d = new Date(iso);
		const sameYear = d.getFullYear() === new Date().getFullYear();
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: sameYear ? undefined : 'numeric' });
	}

	const byline = $derived.by(() => {
		const who = thread.current_status_by === 'server' ? 'Your server wrote this' : 'You wrote this';
		return thread.current_status_at ? `${who} ${day(thread.current_status_at)}` : who;
	});
</script>

<section class="status" aria-label="Status">
	{#if editing}
		<!-- svelte-ignore a11y_autofocus -->
		<textarea
			class="text input"
			bind:value={draft}
			rows="1"
			autofocus
			placeholder="Where is this now? A sentence or three."
			aria-label="Status"
			onblur={save}
			onkeydown={(e) => {
				if (e.key === 'Enter' && !e.shiftKey) {
					e.preventDefault();
					(e.currentTarget as HTMLTextAreaElement).blur();
				} else if (e.key === 'Escape') {
					draft = thread.current_status ?? '';
					editing = false;
				}
			}}
		></textarea>
	{:else if thread.current_status}
		<p class="text">
			{thread.current_status}{#each refs as ref, i (ref)}<button
					type="button"
					class="cite"
					aria-label={`Source ${i + 1}`}
					onclick={() => windowShellStore.openRouteBeside(ref)}>{i + 1}</button
				>{/each}
		</p>
		<p class="meta">
			Status · {byline}{#if !ended}&nbsp;· <TextAction inline onclick={() => (editing = true)}>Edit</TextAction>{/if}
		</p>
	{:else if !ended}
		<TextAction onclick={() => (editing = true)}>Say where this stands</TextAction>
	{/if}
</section>

<style>
	.status {
		margin-top: 24px;
	}
	.text {
		display: block;
		width: 100%;
		margin: 0;
		padding: 0;
		border: 0;
		background: transparent;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 28px;
		color: var(--color-foreground);
	}
	.input {
		resize: none;
		outline: none;
		field-sizing: content;
	}
	.input::placeholder {
		color: var(--color-foreground-subtle);
	}
	.cite {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-width: 18px;
		height: 18px;
		margin-left: 4px;
		padding: 0 4px;
		border: 0;
		border-radius: var(--radius-sm);
		background: color-mix(in srgb, var(--color-primary) 10%, transparent);
		font-family: var(--font-sans);
		font-size: var(--text-caption);
		line-height: 18px;
		color: var(--color-primary);
		vertical-align: 3px;
		cursor: pointer;
	}
	.cite:hover,
	.cite:focus-visible {
		background: color-mix(in srgb, var(--color-primary) 18%, transparent);
	}
	.meta {
		margin: 4px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
</style>
