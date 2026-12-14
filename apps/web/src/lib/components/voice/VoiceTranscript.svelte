<script lang="ts">
	/**
	 * What was said out loud in a live voice session, kept on a chat row as a
	 * `voice` part and shown collapsed. On your row it is what led up to the
	 * request; on a reply, what was said after it. The words are the voice
	 * model's transcription, so a name or number can be misheard.
	 */
	import VoiceMark from "./VoiceMark.svelte";
	import { assistantName } from "$lib/stores/assistantName.svelte";

	interface Line {
		who: string;
		text: string;
	}

	let { lines, align = "start" }: { lines: Line[]; align?: "start" | "end" } = $props();

	// On your row (`end`) the lines close with the words the row already
	// shows, so those are left out: the toggle holds what led up to them.
	const shown = $derived.by(() => {
		if (align !== "end") return lines;
		let last = lines.length;
		while (last > 0 && lines[last - 1].who === "you") last--;
		return lines.slice(0, last);
	});

	let open = $state(false);
	$effect(() => {
		if (open) void assistantName.load();
	});
</script>

{#if shown.length > 0}
	<div class="voice-transcript" class:end={align === "end"}>
		<button type="button" class="toggle" aria-expanded={open} onclick={() => (open = !open)}>
			<VoiceMark size={16} />
			<span>Said out loud</span>
		</button>
		{#if open}
			<ol class="lines">
				{#each shown as line, i (i)}
					<li class="line" class:you={line.who === "you"}>
						<span class="who">{line.who === "you" ? "You" : assistantName.name}</span>
						<span class="text">{line.text}</span>
					</li>
				{/each}
			</ol>
		{/if}
	</div>
{/if}

<style>
	.voice-transcript {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 6px;
		margin: 4px 0;
		max-width: 36rem;
	}
	.voice-transcript.end {
		align-items: flex-end;
		margin-left: auto;
	}
	.toggle {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 2px 0;
		border: 0;
		background: none;
		/* The reply's body size, so the label reads with the text around it. */
		font-size: var(--md-body-size);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.toggle:hover {
		color: var(--color-foreground);
	}
	.lines {
		list-style: none;
		margin: 0;
		padding: 8px 0 8px 12px;
		border-left: 1px solid var(--color-border-subtle);
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 0.875rem;
		line-height: 1.45;
		color: var(--color-foreground-muted);
	}
	.line {
		display: flex;
		gap: 8px;
	}
	.who {
		flex: none;
		width: 4.5rem;
		color: var(--color-foreground-subtle);
	}
	.line.you .text {
		color: var(--color-foreground);
	}
</style>
