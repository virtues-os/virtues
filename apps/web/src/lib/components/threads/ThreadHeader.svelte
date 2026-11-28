<script lang="ts">
	/**
	 * The top of a thread's page, under its cover. The tile in the thread's
	 * color (a click opens the icon and color picker), the name edited in
	 * place, then three labeled rows: Description, which every chat in the
	 * thread also follows; State; and Links, the people, places and
	 * organizations the thread's items link.
	 *
	 * With a cover the tile overlaps its bottom edge and the name sits under
	 * it; without one the tile stands beside the name.
	 *
	 * Chat and the ⋯ menu go in the page bar on the desktop, and at the top
	 * of the page on a phone. The menu holds the cover, Icon and color,
	 * Suggestions and insights, how far the thread's chats reach (Answers
	 * from, 0 to 100) and Delete. Finished and Archived end the thread; an
	 * ended thread says so once, with Reopen, and is read-only until then.
	 *
	 * The menu leaves out what the server is too old to keep: a cover needs
	 * API 7, and Answers from and Suggestions need API 6.
	 */
	import { threadState, type ProjectDetail, type ProjectGraphNode, type ThreadState } from '$lib/api/client';
	import CoverImagePicker from '$lib/components/CoverImagePicker.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import IconPicker from '$lib/components/IconPicker.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import { Button, IconButton } from '$lib';
	import { Popover } from '$lib/floating';
	import { boxApiVersion } from '$lib/boxApi';
	import { usePageActions } from '$lib/stores/paneActions.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { THREAD_ICON } from '$lib/utils/iconHelpers';
	import {
		changeOutcome,
		deleteProject,
		endProject,
		newChatInProject,
		openProjects,
		reopenProject,
	} from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';

	let {
		thread,
		links = [],
		onOpenLink,
		onAddLink,
	}: {
		thread: ProjectDetail;
		/** The people, places and organizations its items link. */
		links?: ProjectGraphNode[];
		onOpenLink?: (url: string) => void;
		/** Opens the picker that files a person, place or organization here. */
		onAddLink?: (e: MouseEvent) => void;
	} = $props();

	let nameDraft = $state('');
	let briefDraft = $state('');
	let nameFocused = $state(false);
	let briefFocused = $state(false);
	$effect(() => {
		if (!nameFocused) nameDraft = thread.name;
		if (!briefFocused) briefDraft = thread.instructions ?? '';
	});

	type Patch = {
		name?: string;
		instructions?: string | null;
		icon?: string | null;
		accent_color?: string | null;
		cover_url?: string | null;
		state?: ThreadState;
		answers_from?: number;
		is_suggesting?: boolean;
	};
	async function save(patch: Patch) {
		try {
			await projectStore.update(thread.id, patch);
		} catch (e) {
			toast.error("Your server couldn't save that", {
				description: e instanceof Error ? e.message : 'Nothing changed. Try again',
			});
		}
	}

	async function commitName() {
		nameFocused = false;
		const name = nameDraft.trim();
		if (!name) {
			nameDraft = thread.name;
			return;
		}
		if (name !== thread.name) await save({ name });
	}

	async function commitBrief() {
		briefFocused = false;
		const brief = briefDraft.trim() || null;
		if (brief !== (thread.instructions ?? null)) await save({ instructions: brief });
	}

	let iconOpen = $state(false);
	let stateOpen = $state(false);
	let menuOpen = $state(false);
	let coverOpen = $state(false);
	const color = $derived(projectColor(thread));
	const current = $derived(threadState(thread));
	const covered = $derived(!!thread.cover_url);
	/** An ended thread is read, not edited, until it is reopened. */
	const ended = $derived(!!thread.archived_at);

	const STATE_LABEL: Record<ThreadState, string> = {
		active: 'Active',
		background: 'Background',
		finished: 'Finished',
		archived: 'Archived',
	};

	/** The state's four choices. Ending and reopening go through it. */
	async function setState(next: ThreadState) {
		if (next === current) return;
		if (next === 'finished' || next === 'archived') {
			if (ended) await changeOutcome(thread, next);
			else await endProject(thread, next);
			return;
		}
		if (ended) await reopenProject(thread);
		if (next !== 'active') await save({ state: next });
	}

	function choose(close: () => void, change: () => void | Promise<void>) {
		close();
		void change();
	}

	// A server keeps only the fields it knows, so the menu offers only those.
	let boxApi = $state(0);
	$effect(() => {
		void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});

	// Answers from: the slider runs 0 to 100 and saves when you let go. The
	// words say what search does at that number, as `reach` in
	// virtues-core/src/search/query.rs works it out.
	let reach = $state(50);
	$effect(() => {
		reach = Math.round((thread.answers_from ?? 0.5) * 100);
	});
	const reachText = $derived(
		reach <= 5
			? 'Chats here search only what is in this thread.'
			: reach >= 95
				? 'Chats here search everything, and this thread gets no boost.'
				: `Chats here search everything. This thread's items are boosted ${(2 * (1 - reach / 100)).toFixed(1)}× the default.`,
	);

	// No confirm: a trip to Recently deleted, with the Undo in the toast. The
	// page it was on goes, so the window lands on the list.
	async function doDelete() {
		if (await deleteProject(thread)) openProjects();
	}

	function day(iso: string): string {
		return new Date(iso).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
	}

	const bar = usePageActions(() => actions);
</script>

{#snippet actions()}
	{#if !ended}
		<Button variant="secondary" icon="mynaui:message" onclick={() => newChatInProject(thread, { beside: true })}>Chat</Button>
	{/if}
	<Popover bind:open={menuOpen} placement="bottom-end" offset={4}>
		{#snippet trigger({ toggle }: { toggle: () => void })}
			<IconButton icon="mynaui:dots" label="Thread options" expanded={menuOpen} haspopup="menu" onclick={toggle} />
		{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<div class="menu" role="menu" aria-label="Thread options">
				{#if !ended && boxApi >= 7}
					<MenuItem
						icon="mynaui:image"
						label={covered ? 'Change cover' : 'Add cover'}
						onclick={() => {
							close();
							coverOpen = true;
						}}
					/>
					{#if covered}
						<MenuItem icon="mynaui:x" label="Remove cover" onclick={() => choose(close, () => save({ cover_url: null }))} />
					{/if}
				{/if}
				<MenuItem
					icon="mynaui:smile"
					label="Icon and color"
					onclick={() => {
						close();
						iconOpen = true;
					}}
				/>
				{#if boxApi >= 6}
					<div class="gap"></div>
					<MenuItem
						role="menuitemcheckbox"
						checked={thread.is_suggesting !== false}
						label="Suggestions and insights"
						description="Your server looks at this thread each morning."
						onclick={() => save({ is_suggesting: thread.is_suggesting === false })}
					/>
					<div class="reach">
						<div class="reach-head">
							<label class="reach-label" for={`reach-${thread.id}`}>Answers from</label>
							<output class="reach-num" for={`reach-${thread.id}`}>{reach}</output>
						</div>
						<input
							id={`reach-${thread.id}`}
							type="range"
							min="0"
							max="100"
							step="1"
							bind:value={reach}
							aria-valuetext={`${reach}. ${reachText}`}
							onchange={() => save({ answers_from: reach / 100 })}
						/>
						<div class="reach-ends" aria-hidden="true"><span>0 · This thread only</span><span>Everything · 100</span></div>
						<p class="reach-note">{reachText}</p>
					</div>
				{/if}
				<div class="gap"></div>
				<MenuItem
					icon="mynaui:trash"
					label="Delete thread"
					description="It goes to Recently deleted. Its chats, pages and files stay."
					destructive
					onclick={() => {
						close();
						doDelete();
					}}
				/>
			</div>
		{/snippet}
	</Popover>
{/snippet}

{#if !bar.inToolbar}
	<div class="actions-here" class:covered>{@render actions()}</div>
{/if}

<header class="head" class:covered>
	<Popover bind:open={iconOpen} placement="bottom-start" offset={4}>
		{#snippet trigger({ toggle }: { toggle: () => void })}
			<button
				type="button"
				class="tile"
				style={`--tile: ${color}`}
				aria-label="Change icon and color"
				data-tip="Icon and color"
				onclick={toggle}
			>
				<ProjectGlyph project={thread} size={covered ? 28 : 22} inherit />
			</button>
		{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<IconPicker
				value={thread.icon ?? null}
				onSelect={(icon) => save({ icon })}
				{close}
				color={thread.accent_color ?? null}
				onColorSelect={(accent_color) => save({ accent_color })}
				label={thread.name}
				fallback={THREAD_ICON}
			/>
		{/snippet}
	</Popover>

	<textarea
		class="title"
		bind:value={nameDraft}
		rows="1"
		readonly={ended}
		placeholder="Untitled thread"
		aria-label="Name"
		onfocus={() => (nameFocused = true)}
		onblur={commitName}
		onkeydown={(e) => {
			if (e.key === 'Enter') {
				e.preventDefault();
				e.currentTarget.blur();
			}
			if (e.key === 'Escape') {
				nameDraft = thread.name;
				e.currentTarget.blur();
			}
		}}
	></textarea>

	<!-- The cover picker hangs from the header's right edge, wherever the menu that opened it is. -->
	<Popover bind:open={coverOpen} placement="bottom-end" offset={4}>
		{#snippet trigger()}<span class="cover-anchor" aria-hidden="true"></span>{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<CoverImagePicker value={thread.cover_url ?? null} onSelect={(url) => save({ cover_url: url })} {close} />
		{/snippet}
	</Popover>
</header>

<div class="props">
{#if !ended || thread.instructions}
	<label class="pk" for={`thread-desc-${thread.id}`}>Description</label>
	<textarea
		id={`thread-desc-${thread.id}`}
		class="dek"
		readonly={ended}
		bind:value={briefDraft}
		rows="1"
		placeholder="What is this thread for? Every chat here follows it."
		aria-label="Description"
		onfocus={() => (briefFocused = true)}
		onblur={commitBrief}
		onkeydown={(e) => {
			if (e.key === 'Escape') {
				briefDraft = thread.instructions ?? '';
				e.currentTarget.blur();
			}
		}}
	></textarea>
{/if}

	<span class="pk">State</span>
	<div class="pv">
	<Popover bind:open={stateOpen} placement="bottom-start" offset={4}>
		{#snippet trigger({ toggle }: { toggle: () => void })}
			<button type="button" class="state" aria-haspopup="menu" aria-expanded={stateOpen} aria-label={`State: ${STATE_LABEL[current]}`} onclick={toggle}>
				{STATE_LABEL[current]}
				<Icon icon="mynaui:chevron-down" width="14" />
			</button>
		{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<div class="menu" role="menu" aria-label="State">
				<MenuItem role="menuitemradio" checked={current === 'active'} label="Active"
					description="In your sidebar and your week."
					onclick={() => choose(close, () => setState('active'))} />
				<MenuItem role="menuitemradio" checked={current === 'background'} label="Background"
					description="Out of your way until something needs you."
					onclick={() => choose(close, () => setState('background'))} />
				<div class="gap"></div>
				<MenuItem role="menuitemradio" checked={current === 'finished'} label="Finished"
					description="You did what it was for."
					onclick={() => choose(close, () => setState('finished'))} />
				<MenuItem role="menuitemradio" checked={current === 'archived'} label="Archived"
					description="Put away without finishing. Everything in it stays."
					onclick={() => choose(close, () => setState('archived'))} />
			</div>
		{/snippet}
	</Popover>
	</div>
	{#if links.length > 0 || (!ended && onAddLink)}
		<span class="pk">Links</span>
		<span class="pv links" aria-label="Linked in this thread">
			{#each links.slice(0, 8) as link, i (link.url)}
				<button type="button" class="link" onclick={() => onOpenLink?.(link.url)}>{link.name}</button>{i < Math.min(links.length, 8) - 1 ? ', ' : ''}
			{/each}
			{#if !ended && onAddLink}
				<button type="button" class="add-link" class:alone={links.length === 0} onclick={(e) => onAddLink?.(e)}>
					Add
				</button>
			{/if}
		</span>
	{/if}
</div>

{#if ended}
	<div class="ended">
		<Icon icon={current === 'archived' ? 'mynaui:archive' : 'mynaui:check-circle'} width="16" />
		<span>
			You {current === 'archived' ? 'archived' : 'finished'} this thread on {day(thread.archived_at!)}. Reopen it to add more.
		</span>
		<Button variant="secondary" onclick={() => reopenProject(thread)}>Reopen</Button>
	</div>
{/if}

<style>
	/* Chat and the menu, where there is no page bar to hold them. */
	.actions-here {
		display: flex;
		justify-content: flex-end;
		align-items: center;
		gap: 4px;
		margin-bottom: 8px;
	}
	.actions-here.covered {
		position: absolute;
		top: 8px;
		right: 8px;
		z-index: 1;
		margin: 0;
	}
	.head {
		position: relative;
		display: flex;
		align-items: center;
		gap: 16px;
	}
	.head.covered {
		flex-direction: column;
		align-items: flex-start;
		gap: 12px;
	}
	/* The thread's color at a sixth behind its glyph, as its tile wears it everywhere. */
	.tile {
		display: grid;
		place-items: center;
		flex: none;
		width: 44px;
		height: 44px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-lg);
		background: color-mix(in srgb, var(--tile) 16%, var(--color-page));
		color: var(--tile);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.tile:hover {
		background: color-mix(in srgb, var(--tile) 24%, var(--color-page));
		transition-duration: var(--motion-hover-in);
	}
	/* Over a cover the tile is larger, half on the picture, with the page's
	   own ground around it so it reads against any painting. */
	.head.covered .tile {
		width: 64px;
		height: 64px;
		margin-top: -32px;
		border-radius: var(--radius-xl);
		outline: 4px solid var(--color-page);
	}
	.title,
	.dek {
		display: block;
		padding: 0;
		border: 0;
		background: transparent;
		resize: none;
		overflow: hidden;
		outline: none;
		field-sizing: content;
	}
	.title {
		flex: 1 1 auto;
		min-width: 4ch;
		max-width: 100%;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 44px;
		color: var(--color-foreground);
	}
	.head.covered .title {
		width: 100%;
	}
	/* Three labeled rows under the name: the label at the left, the value
	   at the text's edge. */
	.props {
		display: grid;
		grid-template-columns: 132px minmax(0, 1fr);
		gap: 4px 0;
		align-items: start;
		margin-top: 20px;
	}
	.pk {
		min-height: 32px;
		font-size: var(--text-small);
		line-height: 32px;
		color: var(--color-foreground-muted);
	}
	.pv {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		min-height: 32px;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.dek {
		width: 100%;
		min-height: 32px;
		padding: 4px 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.title::placeholder,
	.dek::placeholder {
		color: var(--color-foreground-subtle);
	}
	.cover-anchor {
		position: absolute;
		top: 0;
		right: 0;
		width: 1px;
		height: 1px;
	}
	.state {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 4px 6px;
		margin: -4px -6px;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font: inherit;
		color: var(--color-foreground);
		cursor: pointer;
	}
	.state :global(svg) {
		color: var(--color-foreground-muted);
	}
	.state:hover,
	.state:focus-visible,
	.state[aria-expanded='true'] {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	.link,
	.add-link {
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		cursor: pointer;
	}
	.link {
		color: var(--color-primary);
	}
	.link:hover,
	.link:focus-visible {
		color: var(--color-foreground);
	}
	.add-link {
		margin-left: 8px;
		color: var(--color-foreground-subtle);
	}
	.add-link.alone {
		margin-left: 0;
	}
	.links {
		display: block;
		padding: 6px 0;
	}
	.add-link:hover,
	.add-link:focus-visible {
		color: var(--color-foreground);
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 260px;
		max-width: 320px;
		max-height: 420px;
		overflow-y: auto;
		padding: 4px;
	}
	.gap {
		height: 4px;
	}
	.reach {
		padding: 8px 12px 4px;
	}
	.reach-head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
	}
	.reach-label {
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.reach-num {
		font-size: var(--text-label);
		font-variant-numeric: tabular-nums;
		color: var(--color-foreground);
	}
	.reach input {
		width: 100%;
		margin: 12px 0 4px;
		accent-color: var(--color-primary);
	}
	.reach-ends {
		display: flex;
		justify-content: space-between;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.reach-note {
		margin: 6px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.ended {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 16px;
		padding: 12px 16px;
		border-radius: var(--radius-md);
		background: var(--fill-bg);
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.ended > :global(svg) {
		flex: none;
		color: var(--color-foreground-muted);
	}
	.ended > span {
		flex: 1 1 auto;
	}
	/* Narrow (a phone, or one side of a split): a smaller name. */
	@container (max-width: 560px) {
		.title {
			font-size: var(--text-heading);
			line-height: 34px;
		}
		.head.covered .tile {
			width: 48px;
			height: 48px;
			margin-top: -24px;
		}
		/* The label column narrows; the description takes the full width
		   under its label. */
		.props {
			grid-template-columns: 88px minmax(0, 1fr);
		}
		.props > .pk[for] {
			grid-column: 1 / -1;
			min-height: 0;
			line-height: 20px;
		}
		.dek {
			grid-column: 1 / -1;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.tile {
			transition: none;
		}
	}
</style>
