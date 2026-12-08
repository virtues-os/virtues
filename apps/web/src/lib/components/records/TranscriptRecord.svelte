<script lang="ts">
	/**
	 * A transcription record (`data_communication_transcription`) as a person
	 * reads it: the words as a conversation, with the figures about it below.
	 *
	 * The layout follows the speakers. Two speakers read as left and right
	 * bubbles, the way a chat does. Three or more read as a list of named turns,
	 * since sides stop meaning anything in a group. Words with no speaker tags
	 * read as plain paragraphs. The row carries no time for each turn, so the
	 * view shows the order of the turns and each speaker's share of the words,
	 * never when each one spoke.
	 */
	import { getProfile } from "$lib/api/client";
	import Bars from "./Bars.svelte";
	import Facts from "./Facts.svelte";
	import { minutesLabel, type Fact } from "./format";
	import Panel from "./Panel.svelte";
	import Section from "./Section.svelte";
	import type { RecordViewProps } from "./index";
	import { isUnnamed, taggedTurns, wordShares, type Turn } from "$lib/timeline/transcript";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);

	/** Turns shown before "Show all". */
	const FIRST_TURNS = 60;

	const text = $derived(typeof row.text === "string" ? row.text : "");
	const turns = $derived(taggedTurns(text));
	const shares = $derived(wordShares(turns));
	const speakers = $derived(shares.map((s) => s.speaker));
	const layout = $derived(speakers.length === 0 ? "prose" : speakers.length <= 2 ? "pair" : "group");

	// Your own name, to find you among a meeting's named speakers. The phone's
	// recorder names no one, so there you are never picked out.
	let names = $state<string[]>([]);
	$effect(() => {
		getProfile()
			.then((p) => {
				const full = p.full_name?.trim() ?? "";
				names = [full, p.preferred_name?.trim() ?? "", full.split(/\s+/)[0] ?? ""]
					.filter(Boolean)
					.map((n) => n.toLowerCase());
			})
			.catch(() => (names = []));
	});
	const you = $derived(speakers.find((s) => !isUnnamed(s) && names.includes(s.toLowerCase())) ?? null);

	function label(speaker: string): string {
		return speaker === you ? "You" : speaker;
	}

	// In a pair, you sit on the right. With no you among them, the second voice does.
	const right = $derived(layout === "pair" ? (you ?? speakers[1] ?? null) : null);

	/** Untagged words keep the line breaks they came with. */
	const paragraphs = $derived(text.split(/\n+/).map((p) => p.trim()).filter(Boolean));

	let showAll = $state(false);
	const shown = $derived(showAll ? turns : turns.slice(0, FIRST_TURNS));

	/** A run of turns by one speaker gets its name once, on the first bubble. */
	function startsRun(list: Turn[], i: number): boolean {
		return i === 0 || list[i - 1].speaker !== list[i].speaker;
	}

	const header = $derived.by(() => {
		if (layout === "prose") return null;
		if (speakers.length === 1) return label(speakers[0]);
		if (speakers.length === 2) return `${label(speakers[0])} and ${label(speakers[1])}`;
		return `${speakers.length} speakers`;
	});

	const seconds = $derived.by(() => {
		if (typeof row.duration_seconds === "number") return row.duration_seconds;
		const a = Date.parse(String(row.started_at ?? ""));
		const b = Date.parse(String(row.ended_at ?? ""));
		return Number.isNaN(a) || Number.isNaN(b) || b <= a ? null : (b - a) / 1000;
	});

	// Untagged words still come with the recorder's count of voices.
	const speakerCount = $derived(speakers.length || (typeof row.speaker_count === "number" ? row.speaker_count : 0));

	const words = $derived(text ? turns.reduce((n, t) => n + t.text.split(/\s+/).filter(Boolean).length, 0) : 0);

	const language = $derived.by(() => {
		const code = typeof row.language === "string" ? row.language : "";
		if (!code) return null;
		try {
			return new Intl.DisplayNames(undefined, { type: "language" }).of(code) ?? code;
		} catch {
			return code;
		}
	});

	const meta = $derived((row.metadata ?? {}) as Record<string, unknown>);
	const link = $derived(typeof meta.url === "string" && /^https?:\/\//.test(meta.url) ? meta.url : null);
	const actions = $derived(Array.isArray(meta.action_items) ? meta.action_items.filter((a): a is string => typeof a === "string" && !!a.trim()) : []);

	const facts = $derived(
		[
			seconds ? { label: "Length", value: minutesLabel(seconds / 60) } : null,
			speakerCount ? { label: "Speakers", value: String(speakerCount) } : null,
			words ? { label: "Words", value: words.toLocaleString() } : null,
			language ? { label: "Language", value: language } : null,
		] satisfies (Fact | null)[],
	);
</script>

<div class="transcript">
	{#if row.summary && typeof row.summary === "string" && row.summary !== row.title}
		<p class="summary">{row.summary}</p>
	{/if}

	<Panel label="Transcript" head={header || link ? headSnippet : undefined} foot={turns.length > FIRST_TURNS ? footSnippet : undefined}>
		{#if !text.trim()}
			<p class="empty">No words were heard in this recording.</p>
		{:else if layout === "prose"}
			<div class="spoken">
				{#each paragraphs as p, i (i)}<p>{p}</p>{/each}
			</div>
		{:else if layout === "pair"}
			<ol class="pair">
				{#each shown as t, i (i)}
					{@const side = t.speaker !== null && t.speaker === right ? "right" : "left"}
					<li class="bubble-row {side}">
						{#if t.speaker && startsRun(shown, i) && (side === "left" || !you)}<span class="name">{label(t.speaker)}</span>{/if}
						<span class="bubble">{t.text}</span>
					</li>
				{/each}
			</ol>
		{:else}
			<ol class="group">
				{#each shown as t, i (i)}
					<li class:cont={!startsRun(shown, i)}>
						{#if t.speaker && startsRun(shown, i)}<span class="name" class:you={t.speaker === you}>{label(t.speaker)}</span>{/if}
						<p>{t.text}</p>
					</li>
				{/each}
			</ol>
		{/if}
	</Panel>

	<Facts {facts} />

	{#if shares.length > 1}
		<Section title="Who spoke">
			<Bars items={shares.map((s) => ({ label: label(s.speaker), share: s.share, value: `${Math.round(s.share * 100)}% of the words` }))} />
		</Section>
	{/if}

	{#if actions.length}
		<Section title="Action items">
			<ul class="actions">
				{#each actions as a, i (i)}<li>{a}</li>{/each}
			</ul>
		</Section>
	{/if}
</div>

{#snippet headSnippet()}
	<span>{header ?? ""}</span>
	{#if link}<a href={link} target="_blank" rel="noopener noreferrer">Open the meeting</a>{/if}
{/snippet}

{#snippet footSnippet()}
	<span>{showAll ? `All ${turns.length} turns` : `The first ${FIRST_TURNS} of ${turns.length} turns`}</span>
	<button type="button" onclick={() => (showAll = !showAll)}>{showAll ? "Show fewer" : "Show all"}</button>
{/snippet}

<style>
	.transcript {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.summary {
		margin: -1rem 0 0;
		font-size: 1rem;
		line-height: 1.55;
		color: var(--color-foreground-muted);
	}

	.empty {
		margin: 0;
		padding: 1.5rem 1.4rem;
		color: var(--color-foreground-subtle);
		font-size: 0.9rem;
	}

	.spoken {
		padding: 1.25rem 1.4rem 1.5rem;
		overflow-wrap: break-word;
	}
	.spoken p {
		margin: 0 0 0.9rem;
		font-family: var(--font-serif);
		font-size: 1.1rem;
		line-height: 1.6;
		color: var(--color-foreground);
	}
	.spoken p:last-child {
		margin-bottom: 0;
	}

	/* Spoken words are set in the serif, so a transcript never reads as typed messages. */
	.pair {
		list-style: none;
		margin: 0;
		padding: 1.1rem 1.4rem 1.4rem;
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
	}
	.bubble-row {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
	}
	.bubble-row.right {
		align-items: flex-end;
	}
	.bubble-row .name {
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		margin: 0.6rem 0.9rem 0.25rem;
	}
	.bubble {
		max-width: min(32rem, 85%);
		padding: 0.6rem 0.95rem;
		border-radius: var(--radius-xl) var(--radius-xl) var(--radius-xl) var(--radius-xs);
		background: var(--color-surface-elevated);
		color: var(--color-foreground);
		font-family: var(--font-serif);
		font-size: 1.05rem;
		line-height: 1.45;
		overflow-wrap: anywhere;
	}
	.right .bubble {
		border-radius: var(--radius-xl) var(--radius-xl) var(--radius-xs) var(--radius-xl);
		background: color-mix(in srgb, var(--color-primary) 30%, var(--color-surface));
	}

	.group {
		list-style: none;
		margin: 0;
		padding: 0.6rem 1.4rem 1.2rem;
	}
	.group li {
		padding-top: 0.9rem;
	}
	.group li.cont {
		padding-top: 0.4rem;
	}
	.group .name {
		display: block;
		font-size: 0.8rem;
		color: var(--color-foreground-subtle);
		margin-bottom: 0.2rem;
	}
	.group .name.you {
		color: var(--color-primary);
	}
	.group p {
		margin: 0;
		font-family: var(--font-serif);
		font-size: 1.1rem;
		line-height: 1.55;
		color: var(--color-foreground);
	}

	.actions {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.actions li {
		padding: 0.6rem 0;
		border-top: 1px solid var(--color-border);
		font-size: 0.95rem;
		line-height: 1.5;
		color: var(--color-foreground);
	}
</style>
