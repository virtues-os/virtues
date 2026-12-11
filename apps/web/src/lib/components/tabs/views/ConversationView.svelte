<!--
	ConversationView.svelte

	One conversation, read top to bottom: the title and its properties, the
	summary, then the turns under a heading per exchange. Three kinds:
	- a message chat's messages between two nights, cut into exchanges where
	  the talk paused (`sessionize::messages`); Earlier and Later step through
	  the same chat, and so do the arrow keys;
	- an email thread, one section per email, its quoted replies and signature
	  folded under it (`sessionize::threads`);
	- a chat imported from another assistant, one exchange per question and
	  its answers.

	The path is the person it was with (a group sits under its name). The last
	segment is the title, renamed in place from the page bar. No counts and no
	"days since": the page says what was said.

	`?at=<message id>` arrives at that message, as a citation or a message's
	"Part of" line opens it.
-->

<script lang="ts">
	import { SvelteSet } from 'svelte/reactivity';
	import { copyText } from '$lib/utils/clipboard';
	import { Page } from '$lib';
	import Icon from '$lib/components/Icon.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import TableOfContents, { type TocHeading } from '$lib/components/TableOfContents.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { usePageCrumbs } from '$lib/stores/paneActions.svelte';
	import { identityOf } from '$lib/refs/identity.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import type { Tab } from '$lib/tabs/types';
	import type { Crumb } from '$lib/tabs/crumbs';
	import { toast } from 'svelte-sonner';
	import { projectMenuItems } from '$lib/utils/projectActions';
	import {
		clock,
		conversationRoute,
		getConversation,
		shortDay,
		whenInWords,
		type Conversation,
		type ConversationTurn,
	} from '$lib/conversations/api';

	let { tab }: { tab: Tab } = $props();

	const route = $derived(new URL(tab.route, 'http://app.invalid'));
	const id = $derived(decodeURIComponent(route.pathname.match(/^\/conversation\/(.+)$/)?.[1] ?? ''));
	const arriveAt = $derived(route.searchParams.get('at'));
	const arriveExchange = $derived(route.searchParams.get('exchange'));

	let conversation = $state<Conversation | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	// Pictures the server could not send: shown as a line, not a broken image.
	const missing = new SvelteSet<string>();
	let summaryNote = $state(false);

	$effect(() => {
		const wanted = id;
		if (!wanted) {
			error = "That link doesn't name a conversation.";
			loading = false;
			return;
		}
		loading = true;
		error = null;
		getConversation(wanted)
			.then((c) => {
				conversation = c;
				windowShellStore.updateTab(tab.id, { label: c.label });
			})
			.catch((e) => (error = e instanceof Error ? e.message : String(e)))
			.finally(() => (loading = false));
	});

	// The name as every surface shows it: a rename from the page bar or a tab
	// reaches this page through the same identity the tab reads.
	const label = $derived(
		conversation ? identityOf(tab.route, { title: conversation.label }).title || conversation.label : 'Conversation',
	);
	const untitled = $derived(!!conversation && !conversation.title && label === conversation.label);

	/** Who the path files it under: the person, or the group by its name. */
	const withWhom = $derived.by((): Crumb | null => {
		const c = conversation;
		if (!c) return null;
		if (!c.is_group && c.with.length === 1) {
			const p = c.with[0];
			return p.id ? { label: p.name, route: `/person/${p.id}` } : { label: p.name };
		}
		return { label: c.group_title ?? names(c.with.map((p) => p.name)) };
	});

	usePageCrumbs(() =>
		conversation && withWhom ? { glyph: 'wiki', crumbs: [withWhom, { label }] } : null,
	);

	/** "David Okafor, Nick and Priya Nair". */
	function names(list: string[]): string {
		if (list.length <= 1) return list[0] ?? 'Someone';
		return `${list.slice(0, -1).join(', ')} and ${list[list.length - 1]}`;
	}

	const headings = $derived<TocHeading[]>(
		conversation && conversation.exchanges.length > 1
			? conversation.exchanges.map((e) => ({
					id: `exchange-${e.ordinal}`,
					text: e.heading ?? clock(e.started_at, conversation!.timezone),
					level: 2,
				}))
			: [],
	);

	let host = $state<HTMLElement | null>(null);
	const scroller = $derived((host?.firstElementChild as HTMLElement | null) ?? null);

	// Arriving at a message: scroll it into the middle and mark it for a moment.
	let arrived = $state<string | null>(null);
	$effect(() => {
		const at = arriveAt ?? arriveExchange;
		if (!conversation || !at || !host) return;
		const el = arriveAt
			? host.querySelector<HTMLElement>(`[data-turn="${CSS.escape(at)}"]`)
			: host.querySelector<HTMLElement>(`[data-exchange="${CSS.escape(at)}"]`);
		if (!el) return;
		el.scrollIntoView({ block: arriveAt ? 'center' : 'start' });
		arrived = at;
		const t = setTimeout(() => (arrived = null), 2400);
		return () => clearTimeout(t);
	});

	/** Step to the conversation before or after this one in the same chat. */
	function step(by: -1 | 1) {
		const next = by < 0 ? conversation?.earlier : conversation?.later;
		if (next) windowShellStore.navigate(conversationRoute(next.id), { label: next.label });
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
		if ((e.target as HTMLElement | null)?.closest('input, textarea, select, [contenteditable]')) return;
		if (e.key === 'ArrowLeft' && conversation?.earlier) {
			e.preventDefault();
			step(-1);
		} else if (e.key === 'ArrowRight' && conversation?.later) {
			e.preventDefault();
			step(1);
		}
	}

	/** A plain click opens an in-app page in a tab; a modified click is the browser's. */
	function open(e: MouseEvent, to: string, label?: string) {
		if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
		e.preventDefault();
		windowShellStore.openTabFromRoute(to, { label });
	}

	function more(e: MouseEvent) {
		const c = conversation;
		if (!c) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const items: ContextMenuItem[] = [
			{
				id: 'copy',
				label: 'Copy link',
				icon: 'mynaui:link',
				action: async () => {
					try {
						await copyText(`${location.origin}${conversationRoute(c.id)}`);
						toast.success('Link copied');
					} catch {
						toast.error("Your browser didn't allow copying. Copy the address from the page bar instead.");
					}
				},
			},
			{
				id: 'records',
				label: 'Show the record',
				icon: 'mynaui:database',
				action: () => {
					windowShellStore.openTabFromRoute(`/record/${RECORD_TYPE_OF[c.kind]}/${c.id}`);
				},
			},
		];
		items.push(...projectMenuItems({ url: conversationRoute(c.id) }));
		contextMenu.show({ x: rect.left, y: rect.bottom + 4 }, items);
	}

	/** Whether a turn starts a new speaker inside its exchange. */
	const speakerChanges = (turns: ConversationTurn[], i: number) => i === 0 || turns[i - 1].who !== turns[i].who;

	/** "David Okafor loved this", "You and Nick liked this". */
	function reactionLine(turn: ConversationTurn): string[] {
		const byKind = new Map<string, string[]>();
		for (const r of turn.reactions) byKind.set(r.kind, [...(byKind.get(r.kind) ?? []), r.who]);
		return [...byKind].map(([kind, who]) => `${names(who)} ${kind} this`);
	}

	const isPicture = (mime: string | null) => !!mime && mime.startsWith('image/');

	/** Where each kind's raw row opens. */
	const RECORD_TYPE_OF = { messages: 'message_session', email: 'email_session', ai_chat: 'ai_chat_session' } as const;

	/** An email thread runs over days, so its sections say the day too. */
	const sectionTime = (c: Conversation, at: string) =>
		c.kind === 'email' ? `${shortDay(at, c.timezone)}, ${clock(at, c.timezone)}` : clock(at, c.timezone);
	const modelName = (m: string | null) => m?.split('/').pop() ?? null;
</script>

<svelte:window {onkeydown} />

{#snippet moreButton()}
	<IconButton icon="mynaui:dots" label="More" onclick={more} />
{/snippet}

<div class="host" bind:this={host}>
	<Page title={label} maxWidth="reading" actions={conversation ? moreButton : undefined}>
		{#if loading && !conversation}
			<p class="state">Opening…</p>
		{:else if error}
			<p class="state error" role="alert">
				<Icon icon="mynaui:danger-circle" width="16" />
				{error}
			</p>
		{:else if conversation}
			{@const c = conversation}
			<div class="layout">
				<article class="conversation" aria-label={label}>
					<h1 class="title" class:untitled data-page-heading>{label}</h1>

					<dl class="props">
						<dt>With</dt>
						<dd class="people">
							{#each c.with as person, i (person.id ?? person.name)}
								{#if person.id}
									<a
										class="person"
										href={`/person/${person.id}`}
										onclick={(e) => open(e, `/person/${person.id}`, person.name)}>{person.name}</a
									>{:else}<span class="person">{person.name}</span>{/if}{#if i < c.with.length - 1}<span
										class="sep">,</span
									>{/if}
							{/each}
						</dd>
						<dt>When</dt>
						<dd>{whenInWords(c)}</dd>
						{#if c.subject && c.subject !== label}
							<dt>Subject</dt>
							<dd>{c.subject}</dd>
						{/if}
						<dt>How</dt>
						<dd>{c.how}</dd>
						{#if c.threads.length > 0}
							<dt>In</dt>
							<dd class="people">
								{#each c.threads as t, i (t.id)}
									<a
										class="person"
										href={`/project/${t.id}`}
										title={t.reason ? `Filed by your server: ${t.reason}` : undefined}
										onclick={(e) => open(e, `/project/${t.id}`, t.name)}>{t.name}</a
									>{#if i < c.threads.length - 1}<span class="sep">,</span>{/if}
								{/each}
							</dd>
						{/if}
					</dl>

					{#if c.summary}
						<section class="summary">
							<p>{c.summary}</p>
							<button class="note-toggle" onclick={() => (summaryNote = !summaryNote)} aria-expanded={summaryNote}>
								How this was written
							</button>
							{#if summaryNote}
								<p class="note">
									A model{modelName(c.summary_model) ? ` (${modelName(c.summary_model)})` : ''} wrote this summary
									from the messages below after the conversation ended. Deleting any of them removes it.
								</p>
							{/if}
						</section>
					{:else if c.is_open}
						<p class="quiet">This conversation is still going. It gets a summary after it ends.</p>
					{/if}

					{#each c.exchanges as exchange (exchange.id)}
						<section class="exchange" id={`exchange-${exchange.ordinal}`} data-exchange={exchange.id}>
							{#if c.exchanges.length > 1 || exchange.heading}
								<h2 class="exchange-heading">
									<span class="at">{sectionTime(c, exchange.started_at)}</span>
									{#if exchange.heading}<span class="dot">·</span> {exchange.heading}{/if}
								</h2>
							{/if}
							{#each exchange.turns as turn, i (turn.id)}
								<div class="turn" class:mine={turn.from_me} class:arrived={arrived === turn.id} data-turn={turn.id}>
									{#if speakerChanges(exchange.turns, i)}
										<p class="who">{turn.who}</p>
									{/if}
									{#if turn.body}
										<p class="words">{turn.body}</p>
									{/if}
									{#if turn.quoted}
										<details class="quoted">
											<summary>The rest of this email</summary>
											<p class="words">{turn.quoted}</p>
										</details>
									{/if}
									{#each turn.attachments as a (a.index)}
										{#if isPicture(a.mime_type) && !missing.has(`${turn.id}/${a.index}`)}
											<img
												class="picture"
												src={`/api/messages/${encodeURIComponent(turn.id)}/attachments/${a.index}`}
												alt={a.name ?? 'A picture in the conversation'}
												loading="lazy"
												onerror={() => missing.add(`${turn.id}/${a.index}`)}
											/>
										{:else if isPicture(a.mime_type)}
											<p class="attachment">This picture isn't on your server.</p>
										{:else}
											<p class="attachment">{a.name ?? 'An attachment'}</p>
										{/if}
									{/each}
									{#each reactionLine(turn) as line (line)}
										<p class="reaction">{line}</p>
									{/each}
								</div>
							{/each}
						</section>
					{/each}

					<footer class="after">
						{#if c.links.length > 0}
							<ul class="links">
								{#each c.links as link (link.id + link.direction)}
									<li>
										<span class="link-kind">{link.direction === 'continues' ? 'Continues' : 'Continued in'}</span>
										<a href={conversationRoute(link.id)} onclick={(e) => open(e, conversationRoute(link.id), link.label)}
											>{link.label}</a
										>
										{#if link.reason}<span class="reason">{link.reason}</span>{/if}
									</li>
								{/each}
							</ul>
						{/if}

						<nav class="steps" aria-label="Earlier and later conversations in this chat">
							{#if c.earlier}
								<button class="step" onclick={() => step(-1)}>
									<Icon icon="mynaui:chevron-left" width="16" />
									<span><span class="step-label">Earlier</span>{c.earlier.label}</span>
								</button>
							{:else}<span></span>{/if}
							{#if c.later}
								<button class="step later" onclick={() => step(1)}>
									<span><span class="step-label">Later</span>{c.later.label}</span>
									<Icon icon="mynaui:chevron-right" width="16" />
								</button>
							{/if}
						</nav>

						<p class="day">
							<a href={`/day/day_${c.day}`} onclick={(e) => open(e, `/day/day_${c.day}`)}>That day</a>
						</p>
					</footer>
				</article>
				<aside class="toc">
					<TableOfContents {headings} scrollContainer={scroller} />
				</aside>
			</div>
		{/if}
	</Page>
</div>

<style>
	.host {
		height: 100%;
		container-type: inline-size;
	}

	.layout {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 48px;
		gap: 24px;
	}

	.toc {
		position: relative;
	}

	@container (max-width: 760px) {
		.layout {
			grid-template-columns: minmax(0, 1fr);
		}
		.toc {
			display: none;
		}
	}

	.state {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--color-foreground-muted);
		font-size: var(--text-body);
	}

	.state.error {
		color: var(--color-error, var(--color-foreground));
	}

	.title {
		font-family: var(--font-serif);
		font-size: var(--text-title);
		font-weight: 400;
		line-height: 1.2;
		color: var(--color-foreground);
		margin: 0 0 20px;
	}

	.title.untitled {
		color: var(--color-foreground-muted);
	}

	.props {
		display: grid;
		grid-template-columns: 96px minmax(0, 1fr);
		row-gap: 6px;
		margin: 0 0 32px;
		font-size: var(--text-label);
	}

	.props dt {
		color: var(--color-foreground-muted);
	}

	.props dd {
		margin: 0;
		color: var(--color-foreground);
	}

	.person {
		color: var(--color-foreground);
		text-decoration: none;
	}

	a.person:hover {
		color: var(--color-primary, var(--color-foreground));
	}

	.sep {
		margin-right: 4px;
	}

	.summary {
		margin: 0 0 32px;
	}

	.summary p {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 1.55;
		color: var(--color-foreground);
		margin: 0;
	}

	.note-toggle {
		margin-top: 8px;
		padding: 0;
		border: 0;
		background: none;
		font-size: var(--text-small);
		color: var(--color-foreground-subtle, var(--color-foreground-muted));
		cursor: pointer;
	}

	.note-toggle:hover {
		color: var(--color-foreground-muted);
	}

	.summary p.note {
		margin-top: 6px;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}

	.quiet {
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		margin: 0 0 32px;
	}

	.exchange {
		margin: 0 0 40px;
		scroll-margin-top: 24px;
	}

	.exchange-heading {
		font-family: var(--font-sans);
		font-size: var(--text-label);
		font-weight: 400;
		color: var(--color-foreground);
		margin: 0 0 12px;
	}

	.exchange-heading .at,
	.exchange-heading .dot {
		color: var(--color-foreground-muted);
	}

	.turn {
		padding: 4px 0;
		border-radius: var(--radius-xs);
		transition: background-color 600ms ease;
	}

	.turn.arrived {
		background: var(--color-highlight);
	}

	.who {
		font-family: var(--font-sans);
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		margin: 12px 0 4px;
	}

	.words {
		font-family: var(--font-serif);
		font-size: var(--text-body);
		line-height: 1.6;
		color: var(--color-foreground);
		margin: 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}

	/* Your own turns sit back a step in ink, so the other side reads first. */
	.turn.mine .words {
		color: var(--color-foreground-muted);
	}

	.quoted {
		margin-top: 4px;
	}

	.quoted summary {
		font-size: var(--text-small);
		color: var(--color-foreground-subtle, var(--color-foreground-muted));
		cursor: pointer;
	}

	.quoted .words {
		color: var(--color-foreground-muted);
		margin-top: 4px;
	}

	.picture {
		display: block;
		max-width: min(100%, 360px);
		max-height: 360px;
		border-radius: var(--radius-sm);
		margin: 6px 0;
	}

	.attachment,
	.reaction {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		margin: 4px 0 0;
	}

	.after {
		margin-top: 48px;
		font-size: var(--text-label);
	}

	.links {
		list-style: none;
		padding: 0;
		margin: 0 0 24px;
		display: grid;
		gap: 12px;
	}

	.link-kind {
		color: var(--color-foreground-muted);
		margin-right: 6px;
	}

	.links a,
	.day a {
		color: var(--color-foreground);
		text-decoration: none;
	}

	.links a:hover,
	.day a:hover {
		color: var(--color-primary, var(--color-foreground));
	}

	.reason {
		display: block;
		color: var(--color-foreground-muted);
		margin-top: 4px;
	}

	.steps {
		display: flex;
		justify-content: space-between;
		gap: 16px;
		margin-bottom: 16px;
	}

	.step {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 0;
		border: 0;
		background: none;
		color: var(--color-foreground);
		text-align: left;
		cursor: pointer;
		font-size: var(--text-label);
	}

	.step.later {
		text-align: right;
	}

	.step:hover {
		color: var(--color-primary, var(--color-foreground));
	}

	.step-label {
		display: block;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	.day {
		margin: 0;
	}
</style>
