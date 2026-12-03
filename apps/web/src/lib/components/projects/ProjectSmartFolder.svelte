<script lang="ts">
	/**
	 * Setting Smart folder up for a project, by example. The panel sits under
	 * the project's properties and adds nothing until you press Start adding.
	 *
	 * It shows the description your server judges records against (the
	 * project's, or a draft when it has none), then two groups of records:
	 * the ones it would add, each with why, and the ones it is not sure of.
	 * You correct it by moving a record ("Leave out", "Add") or by typing
	 * what to change, and your server rewrites the description to match.
	 * You can also edit the description yourself. One choice is left: how
	 * far back to look, with roughly how many earlier records that adds.
	 *
	 * Every answer asks a model and takes a couple of seconds, so the panel
	 * asks when a choice changes, never while you type, and dims its records
	 * while it waits. A newer question's answer replaces an older one's.
	 *
	 * `already` is a project whose goal turned Smart folder on: new records
	 * that fit come in as they arrive, and the panel only offers the look
	 * back. Cancel there records "from today", so the offer does not return.
	 */
	import { Button, TextAction } from '$lib';
	import Icon from '$lib/components/Icon.svelte';
	import { previewSmartFolder, startSmartFolder, type ProjectDetail, type SmartFolderBack, type SmartFolderExample, type SmartFolderPreview } from '$lib/api/client';
	import { projectStore } from '$lib/stores/project.svelte';
	import { memberIcon } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';
	import { untrack } from 'svelte';

	let {
		project,
		already = false,
		onOpen,
		onClose,
	}: {
		project: ProjectDetail;
		/** Smart folder is already on from a goal, so this sets up only the look back. */
		already?: boolean;
		onOpen: (url: string) => void;
		/** The panel is done: started, or cancelled. */
		onClose: () => void;
	} = $props();

	const BACKS: { id: SmartFolderBack; label: string }[] = [
		{ id: 'today', label: 'From today' },
		{ id: 'months_3', label: '3 months' },
		{ id: 'year', label: '1 year' },
		{ id: 'all', label: 'All time' },
	];

	let description = $state('');
	/** The description the shown records were judged against, so a blur with no edit asks nothing. */
	let judged = '';
	let back = $state<SmartFolderBack | null>(null);
	/** The records you moved in and out, by url. Both go with every question. */
	let add = $state<string[]>([]);
	let leave = $state<string[]>([]);
	let note = $state('');
	let preview = $state<SmartFolderPreview | null>(null);
	let busy = $state(false);
	let failed = $state<string | null>(null);
	let starting = $state(false);
	/** Counts the questions, so only the newest answer is shown. */
	let asked = 0;

	async function ask(body: Parameters<typeof previewSmartFolder>[1] = {}) {
		const mine = ++asked;
		busy = true;
		failed = null;
		try {
			const got = await previewSmartFolder(project.id, body);
			if (mine !== asked) return;
			preview = got;
			description = got.description;
			judged = got.description;
			back = got.back;
		} catch (e) {
			if (mine !== asked) return;
			failed = e instanceof Error && e.message ? e.message : "Your server couldn't work out what fits. Try again.";
		} finally {
			if (mine === asked) busy = false;
		}
	}

	// The first question: your server uses the project's description or drafts one, and proposes how far back.
	$effect(() => {
		void project.id;
		untrack(() => {
			preview = null;
			add = [];
			leave = [];
			note = '';
			void ask();
		});
	});

	/** What every later question carries. */
	const choices = () => ({ description: description.trim() || undefined, back: back ?? undefined, add, leave });

	function setBack(next: SmartFolderBack) {
		if (next === back || busy) return;
		back = next;
		void ask(choices());
	}
	function moveIn(e: SmartFolderExample) {
		leave = leave.filter((u) => u !== e.url);
		if (!add.includes(e.url)) add = [...add, e.url];
		void ask({ ...choices(), revise: true });
	}
	function moveOut(e: SmartFolderExample) {
		add = add.filter((u) => u !== e.url);
		if (!leave.includes(e.url)) leave = [...leave, e.url];
		void ask({ ...choices(), revise: true });
	}
	function correct() {
		const text = note.trim();
		if (!text || busy) return;
		note = '';
		void ask({ ...choices(), note: text, revise: true });
	}
	/** You edited the description by hand: the records are judged against it as written. */
	function describedByHand() {
		if (description.trim() === judged.trim() || !description.trim()) return;
		void ask(choices());
	}

	async function start(from: SmartFolderBack) {
		if (starting) return;
		starting = true;
		try {
			await startSmartFolder(project.id, { description: description.trim() || undefined, back: from, add, leave });
			await Promise.all([projectStore.get(project.id, { force: true }), projectStore.load()]);
			onClose();
		} catch (e) {
			toast.error("Your server couldn't start Smart folder", { description: e instanceof Error ? e.message : 'Nothing was added. Try again' });
		} finally {
			starting = false;
		}
	}
	/** Cancel. Where Smart folder is already on, that means nothing from before today, said once. */
	function cancel() {
		if (already) void start('today');
		else onClose();
	}

	function day(iso: string | null): string {
		if (!iso) return '';
		const d = new Date(iso);
		return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: d.getFullYear() === new Date().getFullYear() ? undefined : 'numeric' });
	}
	/** "About 140 records, from October on." */
	const size = $derived.by(() => {
		if (!preview) return '';
		if (preview.back === 'today' || preview.count === 0) return 'Nothing from before today comes in.';
		const from = preview.starts_on
			? `, from ${new Date(`${preview.starts_on}T00:00:00`).toLocaleDateString('en-US', { month: 'long', year: preview.starts_on.slice(0, 4) === String(new Date().getFullYear()) ? undefined : 'numeric' })} on`
			: '';
		return `About ${preview.count} ${preview.count === 1 ? 'record' : 'records'}${from}.`;
	});
</script>

<section class="setup" aria-label="Set up Smart folder" aria-busy={busy}>
	<p class="lead">
		{#if already}
			Smart folder adds what fits as it arrives. It can also look back for what you already have.
		{:else}
			Smart folder adds the records and conversations that fit this description.
		{/if}
	</p>

	{#if failed && !preview}
		<p class="failed">{failed} <TextAction inline onclick={() => void ask()}>Try again</TextAction></p>
		<div class="foot">
			<span></span>
			<span class="acts"><Button variant="ghost" onclick={onClose}>Close</Button></span>
		</div>
	{:else if !preview}
		<p class="waiting"><Icon icon="mynaui:spinner" width="14" class="spin" />Your server is reading what you have. This takes a few seconds.</p>
	{:else}
		<label class="field">
			<span class="label">Description</span>
			<textarea class="box" bind:value={description} rows="2" disabled={starting} onblur={describedByHand}></textarea>
		</label>

		<div class="groups" class:busy>
			{#if preview.add.length === 0 && preview.unsure.length === 0}
				<p class="none">Nothing you have fits this yet. Smart folder still adds what fits as it arrives.</p>
			{/if}
			{#if preview.add.length > 0}
				<div class="group">
					<h3 class="label">Would add</h3>
					<ul>
						{#each preview.add as e (e.url)}
							<li class="row">
								<button type="button" class="open" onclick={() => onOpen(e.url)}>
									<Icon icon={memberIcon(e.url)} width="16" />
									<span class="t"><span class="name">{e.title}</span><span class="why">{e.why ?? 'You added it'}</span></span>
								</button>
								<button type="button" class="pill quiet" disabled={busy} onclick={() => moveOut(e)}>Leave out</button>
								<span class="m">{day(e.occurred_at)}</span>
							</li>
						{/each}
					</ul>
				</div>
			{/if}
			{#if preview.unsure.length > 0}
				<div class="group">
					<h3 class="label">Not sure</h3>
					<ul>
						{#each preview.unsure as e (e.url)}
							<li class="row">
								<button type="button" class="open" onclick={() => onOpen(e.url)}>
									<Icon icon={memberIcon(e.url)} width="16" />
									<span class="t"><span class="name">{e.title}</span>{#if e.why}<span class="why">{e.why}</span>{/if}</span>
								</button>
								<button type="button" class="pill" disabled={busy} onclick={() => moveIn(e)}>Add</button>
								<button type="button" class="pill quiet" disabled={busy} onclick={() => moveOut(e)}>Leave out</button>
								<span class="m">{day(e.occurred_at)}</span>
							</li>
						{/each}
					</ul>
				</div>
			{/if}
		</div>

		<div class="correct">
			<input
				bind:value={note}
				placeholder="Tell your server what to change, like “only the club, not shopping”"
				aria-label="Tell your server what to change"
				disabled={starting}
				onkeydown={(e) => {
					if (e.key === 'Enter' && !e.isComposing) {
						e.preventDefault();
						correct();
					}
				}}
			/>
			{#if busy}<span class="updating"><Icon icon="mynaui:spinner" width="14" class="spin" />Updating</span>{/if}
		</div>
		{#if failed}<p class="failed">{failed}</p>{/if}

		<div class="back">
			<span class="label">How far back</span>
			<div class="seg" role="radiogroup" aria-label="How far back">
				{#each BACKS as b (b.id)}
					<button type="button" role="radio" aria-checked={back === b.id} disabled={busy || starting} onclick={() => setBack(b.id)}>{b.label}</button>
				{/each}
			</div>
			<span class="size">{size}</span>
		</div>

		<div class="foot">
			<span class="quiet-line">Nothing is added until you start.</span>
			<span class="acts">
				<Button variant="ghost" disabled={starting} onclick={cancel}>{already ? 'Not now' : 'Cancel'}</Button>
				<Button loading={starting} disabled={busy || !back} onclick={() => back && void start(back)}>Start adding</Button>
			</span>
		</div>
	{/if}
</section>

<style>
	.setup {
		display: flex;
		flex-direction: column;
		margin-top: 20px;
		padding: 16px 20px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--hover-bg);
	}
	.lead {
		margin: 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.waiting,
	.failed,
	.none {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 12px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.failed {
		display: block;
		color: var(--color-foreground);
	}
	.label {
		margin: 0;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		font-weight: 400;
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-top: 16px;
	}
	.box {
		width: 100%;
		min-height: 36px;
		max-height: 200px;
		padding: 8px 12px;
		border: 1px solid var(--color-border-field, var(--color-border));
		border-radius: var(--radius-md);
		background: var(--color-surface);
		resize: none;
		field-sizing: content;
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
		outline: none;
		transition: border-color var(--motion-hover-out) var(--ease-premium);
	}
	.box:focus {
		border-color: var(--color-primary);
	}
	/* The records dim while your server answers, and keep their place. */
	.groups {
		display: flex;
		flex-direction: column;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.groups.busy {
		opacity: 0.5;
	}
	.group {
		margin-top: 16px;
	}
	ul {
		margin: 4px 0 0;
		padding: 0;
		list-style: none;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: 44px;
	}
	.open {
		display: flex;
		align-items: center;
		gap: 12px;
		flex: 1 1 auto;
		min-width: 0;
		padding: 4px 0;
		border: 0;
		background: transparent;
		font: inherit;
		text-align: left;
		color: var(--color-foreground);
		cursor: pointer;
	}
	.open :global(svg) {
		flex: none;
		color: var(--color-foreground-muted);
	}
	.t {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.name,
	.why {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.name {
		font-size: var(--text-body);
		line-height: 20px;
	}
	.open:hover .name {
		text-decoration: underline;
		text-decoration-thickness: 1px;
		text-underline-offset: 3px;
	}
	.why {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.m {
		flex: none;
		min-width: 52px;
		text-align: right;
		font-size: var(--text-small);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground-muted);
	}
	.pill {
		flex: none;
		height: 24px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: color-mix(in srgb, var(--color-primary) 10%, transparent);
		font: inherit;
		font-size: var(--text-caption);
		color: var(--color-primary);
		cursor: pointer;
	}
	.pill.quiet {
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
	}
	.pill:disabled {
		cursor: default;
	}
	/* The correction: one line, sent with Return. */
	.correct {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 16px;
		padding: 0 12px;
		border: 1px solid var(--color-border-field, var(--color-border));
		border-radius: var(--radius-md);
		background: var(--color-surface);
	}
	.correct:focus-within {
		border-color: var(--color-primary);
	}
	.correct input {
		flex: 1 1 auto;
		min-width: 0;
		height: 36px;
		padding: 0;
		border: 0;
		background: transparent;
		outline: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.correct input::placeholder {
		color: var(--color-foreground-subtle);
	}
	.updating {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		flex: none;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.back {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 12px;
		margin-top: 16px;
	}
	.seg {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 4px;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
	}
	.seg button {
		height: 24px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.seg button[aria-checked='true'] {
		background: var(--color-surface);
		box-shadow: 0 0 0 1px var(--color-border);
		color: var(--color-foreground);
	}
	.seg button:disabled {
		cursor: default;
	}
	.size {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.foot {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		margin-top: 20px;
	}
	.quiet-line {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.acts {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	@media (prefers-reduced-motion: reduce) {
		.groups,
		.box {
			transition: none;
		}
	}
</style>
