<script lang="ts">
	/**
	 * The top of a thread's page. One row: the tile in the thread's color
	 * (a click opens the icon and color picker), the name edited in place,
	 * the state pill, Chat and the ⋯ menu. Under it the description, which
	 * every chat in the thread also follows, and a row of pills for the
	 * people, places and organizations the thread's items link.
	 *
	 * The pill shows only the state's value. Finished and Dropped end the
	 * thread; an ended thread says so once, with Reopen, and its name and
	 * description are read-only until then.
	 *
	 * ⋯ holds how far the thread's chats reach (Answers from), Suggestions
	 * and insights, the thing it sits under, Icon and color, Rename and
	 * Delete. Adding is not offered until your server can file on its own.
	 */
	import { threadState, type ProjectDetail, type ProjectGraphNode, type ThreadState } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import IconPicker from '$lib/components/IconPicker.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import { Button, IconButton } from '$lib';
	import { Popover } from '$lib/floating';
	import { projectStore } from '$lib/stores/project.svelte';
	import { thingsStore } from '$lib/stores/things.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { THREAD_ICON } from '$lib/utils/iconHelpers';
	import {
		changeOutcome,
		deleteProject,
		endProject,
		memberIcon,
		newChatInProject,
		openProjects,
		reopenProject,
	} from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';

	let {
		thread,
		links = [],
		onOpenLink,
	}: {
		thread: ProjectDetail;
		/** The people, places and organizations its items link. */
		links?: ProjectGraphNode[];
		onOpenLink?: (url: string) => void;
	} = $props();

	let nameDraft = $state('');
	let briefDraft = $state('');
	let nameFocused = $state(false);
	let briefFocused = $state(false);
	let titleEl: HTMLTextAreaElement | undefined = $state();
	$effect(() => {
		if (!nameFocused) nameDraft = thread.name;
		if (!briefFocused) briefDraft = thread.instructions ?? '';
	});

	type Patch = {
		name?: string;
		instructions?: string | null;
		icon?: string | null;
		accent_color?: string | null;
		state?: ThreadState;
		thing_id?: string | null;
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
	let underOpen = $state(false);
	const color = $derived(projectColor(thread));
	const current = $derived(threadState(thread));
	/** An ended thread is read, not edited, until it is reopened. */
	const ended = $derived(!!thread.archived_at);

	const STATE_LABEL: Record<ThreadState, string> = {
		active: 'Active',
		background: 'Background',
		finished: 'Finished',
		dropped: 'Dropped',
	};

	/** The pill's four choices. Ending and reopening go through it. */
	async function setState(next: ThreadState) {
		if (next === current) return;
		if (next === 'finished' || next === 'dropped') {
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

	// Answers from: the slider runs 0 to 100 and saves when you let go.
	let reach = $state(50);
	$effect(() => {
		reach = Math.round((thread.answers_from ?? 0.5) * 100);
	});
	const reachText = $derived(
		reach <= 5
			? 'Only what is in this thread'
			: reach >= 95
				? 'Everything, with nothing ranked first'
				: reach < 45
					? 'Mostly this thread'
					: reach > 55
						? 'Everything, this thread a little first'
						: 'Everything, with this thread first',
	);

	// No confirm: a trip to Recently deleted, with the Undo in the toast. The
	// page it was on goes, so the window lands on the list.
	async function doDelete() {
		if (await deleteProject(thread)) openProjects();
	}

	function day(iso: string): string {
		return new Date(iso).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
	}
</script>

<header class="head">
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
				<ProjectGlyph project={thread} size={22} inherit />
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
		bind:this={titleEl}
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

	<Popover bind:open={stateOpen} placement="bottom-start" offset={4}>
		{#snippet trigger({ toggle }: { toggle: () => void })}
			<button type="button" class="pill" aria-haspopup="menu" aria-expanded={stateOpen} aria-label={`State: ${STATE_LABEL[current]}`} onclick={toggle}>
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
				<MenuItem role="menuitemradio" checked={current === 'dropped'} label="Dropped"
					description="You stopped. Everything in it stays."
					onclick={() => choose(close, () => setState('dropped'))} />
			</div>
		{/snippet}
	</Popover>

	<span class="grow"></span>

	{#if !ended}
		<span class="chat"><Button variant="secondary" icon="mynaui:message" onclick={() => newChatInProject(thread, { beside: true })}>Chat</Button></span>
	{/if}

	<Popover bind:open={menuOpen} placement="bottom-end" offset={4}>
		{#snippet trigger({ toggle }: { toggle: () => void })}
			<IconButton icon="mynaui:dots" label="Thread options" expanded={menuOpen} haspopup="menu" onclick={toggle} />
		{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<div class="menu" role="menu" aria-label="Thread options">
				<div class="reach">
					<label class="reach-label" for={`reach-${thread.id}`}>Answers from</label>
					<input
						id={`reach-${thread.id}`}
						type="range"
						min="0"
						max="100"
						step="5"
						bind:value={reach}
						aria-valuetext={reachText}
						onchange={() => save({ answers_from: reach / 100 })}
					/>
					<div class="reach-ends" aria-hidden="true"><span>Only this thread</span><span>Everything</span></div>
					<p class="reach-note">{reachText}</p>
				</div>
				<div class="gap"></div>
				<MenuItem
					role="menuitemcheckbox"
					checked={thread.is_suggesting !== false}
					label="Suggestions and insights"
					description="Your server looks at this thread each morning."
					onclick={() => save({ is_suggesting: thread.is_suggesting === false })}
				/>
				<MenuItem
					icon="atlas:things"
					label={thread.thing_title ? `Sits under ${thread.thing_title}` : 'Sits under nothing'}
					onclick={() => {
						close();
						thingsStore.ensure();
						underOpen = true;
					}}
				/>
				<div class="gap"></div>
				<MenuItem icon="mynaui:smile" label="Icon and color" onclick={() => { close(); iconOpen = true; }} />
				{#if !ended}
					<MenuItem icon="mynaui:edit" label="Rename" onclick={() => { close(); titleEl?.focus(); titleEl?.select(); }} />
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
</header>

<Popover bind:open={underOpen} placement="bottom-end" offset={4}>
	{#snippet trigger()}<span class="under-anchor" aria-hidden="true"></span>{/snippet}
	{#snippet children({ close }: { close: () => void })}
		<div class="menu" role="menu" aria-label="The thing this thread sits under">
			<MenuItem role="menuitemradio" checked={!thread.thing_id} label="Nothing"
				onclick={() => choose(close, () => save({ thing_id: null }))} />
			{#each thingsStore.things as th (th.id)}
				<MenuItem role="menuitemradio" icon="atlas:things" checked={thread.thing_id === th.id} label={th.title}
					onclick={() => choose(close, () => save({ thing_id: th.id }))} />
			{/each}
			{#if thingsStore.loaded && thingsStore.things.length === 0}
				<p class="menu-note">Name a thing in your wiki to put this thread under it.</p>
			{/if}
		</div>
	{/snippet}
</Popover>

{#if !ended || thread.instructions}
	<textarea
		class="brief"
		readonly={ended}
		bind:value={briefDraft}
		rows="1"
		placeholder="What is this thread for? Every chat here follows it."
		aria-label="What this thread is for"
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

{#if links.length > 0}
	<div class="links" aria-label="Linked in this thread">
		{#each links.slice(0, 8) as link (link.url)}
			<button type="button" class="link" onclick={() => onOpenLink?.(link.url)}>
				<Icon icon={memberIcon(link.url)} width="14" />
				{link.name}
			</button>
		{/each}
	</div>
{/if}

{#if ended}
	<div class="ended">
		<Icon icon={current === 'dropped' ? 'mynaui:x-circle' : 'mynaui:check-circle'} width="16" />
		<span>
			You {current === 'dropped' ? 'dropped' : 'finished'} this thread on {day(thread.archived_at!)}. Reopen it to add more.
		</span>
		<Button variant="secondary" onclick={() => reopenProject(thread)}>Reopen</Button>
	</div>
{/if}

<style>
	.head {
		display: flex;
		align-items: center;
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
		background: color-mix(in srgb, var(--tile) 16%, transparent);
		color: var(--tile);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.tile:hover {
		background: color-mix(in srgb, var(--tile) 24%, transparent);
		transition-duration: var(--motion-hover-in);
	}
	.title,
	.brief {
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
		flex: 0 1 auto;
		min-width: 4ch;
		max-width: 100%;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 44px;
		color: var(--color-foreground);
	}
	.brief {
		width: 100%;
		margin-top: 12px;
		min-height: 26px;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 26px;
		color: var(--color-foreground-muted);
	}
	.brief:focus {
		color: var(--color-foreground);
	}
	.title::placeholder,
	.brief::placeholder {
		color: var(--color-foreground-subtle);
	}
	.grow {
		flex: 1 1 auto;
	}
	/* The state: a quiet pill, its value only. */
	.pill {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		flex: none;
		height: 26px;
		padding: 0 8px 0 11px;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.pill:hover,
	.pill:focus-visible,
	.pill[aria-expanded='true'] {
		background: var(--active-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.links {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin-top: 12px;
	}
	.link {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 28px;
		padding: 0 10px 0 8px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.link :global(svg) {
		color: var(--color-foreground-muted);
	}
	.link:hover,
	.link:focus-visible {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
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
	.menu-note {
		margin: 0;
		padding: 8px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.reach {
		padding: 8px 10px 4px;
	}
	.reach-label {
		display: block;
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.reach input {
		width: 100%;
		margin: 10px 0 2px;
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
	.under-anchor {
		display: block;
		height: 0;
		margin-left: auto;
		width: 1px;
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
	/* Narrow (a phone, or one side of a split): the tile and name take the
	   first line, and the pill, Chat and ⋯ the next, with ⋯ at the right. */
	@container (max-width: 560px) {
		.head {
			flex-wrap: wrap;
			row-gap: 10px;
		}
		.title {
			flex: 1 1 calc(100% - 60px);
			font-size: var(--text-heading);
			line-height: 32px;
		}
		.grow {
			display: none;
		}
		.chat {
			margin-left: auto;
		}
		.pill {
			height: 34px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.tile,
		.pill,
		.link {
			transition: none;
		}
	}
</style>
