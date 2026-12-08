<script lang="ts">
	/**
	 * A text message (`data_communication_message`) in the bubbles it was sent
	 * in, with the few messages around it, so it reads in context. This one is
	 * outlined. Before your server has rolled the message into a conversation,
	 * it shows alone, from its own row.
	 */
	import { conversationRoute, getConversation, getConversationOf, type ConversationTurn } from "$lib/conversations/api";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import Facts from "./Facts.svelte";
	import { str } from "./format";
	import type { RecordViewProps } from "./index";
	import Panel from "./Panel.svelte";

	let { record }: RecordViewProps = $props();
	const row = $derived(record.row);
	const meta = $derived((row.metadata ?? {}) as Record<string, unknown>);

	/** Messages shown before and after this one. */
	const AROUND = 4;

	type Bubble = { id: string; mine: boolean; who: string; body: string; reactions: string[]; files: number };

	function bubble(t: ConversationTurn): Bubble {
		return {
			id: t.id,
			mine: t.from_me,
			who: t.who,
			body: (t.body ?? "").replace(/￼/g, "").trim(),
			reactions: t.reactions.map((r) => `${r.who} ${r.kind} this`),
			files: t.attachments.length,
		};
	}

	const own = $derived<Bubble>({
		id: record.record_id,
		mine: meta.is_from_me === true || meta.is_from_me === "true",
		who: str(row, "from_name") ?? str(row, "from_handle") ?? str(row, "from_identifier") ?? "Someone",
		body: String(row.body ?? "").replace(/￼/g, "").trim(),
		reactions: [],
		files: row.has_attachments === true ? 1 : 0,
	});

	let around = $state<Bubble[] | null>(null);
	let conversation = $state<{ id: string; label: string } | null>(null);
	$effect(() => {
		const id = record.record_id;
		around = null;
		conversation = null;
		getConversationOf(id)
			.then(async (c) => {
				if (!c) return;
				conversation = c;
				const full = await getConversation(c.id);
				const turns = full.exchanges.flatMap((e) => e.turns);
				const at = turns.findIndex((t) => t.id === id);
				if (at < 0) return;
				around = turns.slice(Math.max(0, at - AROUND), at + AROUND + 1).map(bubble);
			})
			// The message alone is still worth showing when its conversation can't load.
			.catch(() => (around = null));
	});

	const bubbles = $derived(around ?? [own]);
	const group = $derived(row.is_group_message === true);

	/** In a group, a run of messages by one person gets their name once. */
	function startsRun(i: number): boolean {
		return i === 0 || bubbles[i - 1].who !== bubbles[i].who || bubbles[i - 1].mine !== bubbles[i].mine;
	}

	const CHANNEL: Record<string, string> = { imessage: "iMessage", sms: "SMS", rcs: "RCS", whatsapp: "WhatsApp", signal: "Signal", telegram: "Telegram" };
	const channel = $derived.by(() => {
		const c = str(row, "channel");
		return c ? (CHANNEL[c.toLowerCase()] ?? c) : null;
	});

	function open(e: MouseEvent, route: string, label: string) {
		if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
		e.preventDefault();
		windowShellStore.openTabFromRoute(route, { label });
	}
</script>

<div class="view">
	<Panel label="Messages" foot={conversation ? foot : undefined}>
		<ol class="thread">
			{#each bubbles as b, i (b.id)}
				<li class="row" class:mine={b.mine} aria-current={bubbles.length > 1 && b.id === record.record_id ? "true" : undefined}>
					{#if group && !b.mine && startsRun(i)}<span class="name">{b.who}</span>{/if}
					<span class="bubble" class:this={bubbles.length > 1 && b.id === record.record_id}>
						{#if b.body}{b.body}{:else if b.files}<span class="file">{b.files === 1 ? "An attachment" : `${b.files} attachments`}</span>{/if}
					</span>
					{#each b.reactions as r, j (j)}<span class="reaction">{r}</span>{/each}
				</li>
			{/each}
		</ol>
	</Panel>

	<Facts
		facts={[
			{ label: "From", value: own.mine ? "You" : own.who },
			channel ? { label: "Sent by", value: channel } : null,
			group ? { label: "Group", value: str(meta, "group_title") ?? "A group" } : null,
			row.has_attachments === true ? { label: "Attachments", value: "Yes" } : null,
		]}
	/>
</div>

{#snippet foot()}
	{#if conversation}
		{@const to = conversationRoute(conversation.id, record.record_id)}
		<span>{bubbles.length > 1 ? `This message and the ${bubbles.length - 1} around it` : ""}</span>
		<a href={to} onclick={(e) => conversation && open(e, to, conversation.label)}>Open the conversation</a>
	{/if}
{/snippet}

<style>
	.view {
		display: flex;
		flex-direction: column;
		gap: 2.25rem;
	}
	.thread {
		list-style: none;
		margin: 0;
		padding: 1.1rem 1.4rem 1.4rem;
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
	}
	.row {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
	}
	.row.mine {
		align-items: flex-end;
	}
	.name {
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		margin: 0.6rem 0.9rem 0.25rem;
	}
	.bubble {
		max-width: min(30rem, 85%);
		padding: 0.55rem 0.9rem;
		border-radius: var(--radius-xl) var(--radius-xl) var(--radius-xl) var(--radius-xs);
		background: var(--color-surface-elevated);
		color: var(--color-foreground);
		font-size: 0.95rem;
		line-height: 1.45;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.mine .bubble {
		border-radius: var(--radius-xl) var(--radius-xl) var(--radius-xs) var(--radius-xl);
		background: color-mix(in srgb, var(--color-primary) 30%, var(--color-surface));
	}
	/* The message this page is about, among its neighbors. */
	.bubble.this {
		box-shadow: 0 0 0 2px var(--color-primary);
	}
	.file {
		color: var(--color-foreground-muted);
	}
	.reaction {
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
		margin: 0.2rem 0.9rem 0;
	}
</style>
