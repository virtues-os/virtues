<script lang="ts">
	/**
	 * The top of a thread's page, under its cover: the tile, the name edited
	 * in place with the page's four controls beside it, the description on one
	 * line, and a quiet line with the thread's target (a day, week, month or
	 * season, `$lib/threads/target`) and the people, places and organizations
	 * its items link. Pressing the target opens "Aim for", where a date and
	 * one of the four spans set it. The line is there before either is set:
	 * it then reads "Set a target" and "Link a person or place", each a
	 * button, so a new thread shows where both go. Once the thread links
	 * someone, a small plus after the names links another. A name opens that
	 * page beside the thread; its menu (right-click) also removes the link,
	 * when the person or place was added to the thread itself and not only
	 * named by something in it. The thread's list leaves these out, so the
	 * line is the one place they show.
	 *
	 * The controls: View (lines or icons, the order, which kinds, finished
	 * tasks, find), Add (a task, a page, a chat, files, or something you
	 * already have), Chat (opens beside the page) and the settings menu (the
	 * cover, icon and color, how far the thread's chats reach, suggestions,
	 * and finishing, archiving or deleting the thread).
	 *
	 * The tile is paper with only its glyph in the thread's color, so it does
	 * not compete with the cover; the color carries the thread in the sidebar,
	 * tabs and pickers. With a cover the tile overlaps its bottom edge.
	 *
	 * The settings menu leaves out what the server is too old to keep: a
	 * target needs API 8, a cover API 7, and Answers from and Suggestions API 6. An ended
	 * thread says so once, with Reopen, and is read-only until then.
	 */
	import { threadState, type ProjectDetail, type ProjectGraphNode } from '$lib/api/client';
	import { boxApiVersion } from '$lib/boxApi';
	import CoverImagePicker from '$lib/components/CoverImagePicker.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import IconPicker from '$lib/components/IconPicker.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import { Button, IconButton, Input } from '$lib';
	import { Popover } from '$lib/floating';
	import { projectStore } from '$lib/stores/project.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { TARGET_MIN_API, targetChoices, targetLabel, targetOf, type ThreadTarget } from '$lib/threads/target';
	import { threadViewPrefs, type ShowKind } from '$lib/threads/viewPrefs.svelte';
	import { getLocalDateSlug } from '$lib/utils/dateUtils';
	import { THREAD_ICON } from '$lib/utils/iconHelpers';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { deleteProject, endProject, newChatInProject, openProjects, removeFromProject, reopenProject } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';
	import { tick, type Snippet } from 'svelte';

	let {
		thread,
		links = [],
		linksReady = false,
		chat = true,
		extra,
		show,
		onShow,
		onFind,
		onOpenLink,
		onAddLink,
		onNewTask,
		onNewPage,
		onUpload,
		onPick,
	}: {
		thread: ProjectDetail;
		/** The people, places and organizations its items link. */
		links?: ProjectGraphNode[];
		/** The links have been read, so an empty list means the thread links none. */
		linksReady?: boolean;
		/** Show the Chat button. Off where the view around the page has its own field for asking. */
		chat?: boolean;
		/** Controls the view around the page adds after the page's own, such as the Inbox's previous, next and Open. */
		extra?: Snippet;
		/** Which kinds the list below is showing. */
		show: ShowKind;
		onShow: (kind: ShowKind) => void;
		onFind: () => void;
		onOpenLink?: (url: string) => void;
		/** Opens the picker for a person, place or organization to link. */
		onAddLink?: (e: MouseEvent) => void;
		onNewTask: () => void;
		onNewPage: () => void;
		onUpload: () => void;
		/** Opens the picker for something you already have, or a link. */
		onPick: (e: MouseEvent) => void;
	} = $props();

	let nameDraft = $state('');
	let briefDraft = $state('');
	let nameFocused = $state(false);
	let briefOpen = $state(false);
	let briefEl: HTMLTextAreaElement | undefined = $state();
	$effect(() => {
		if (!nameFocused) nameDraft = thread.name;
		if (!briefOpen) briefDraft = thread.instructions ?? '';
	});

	type Patch = {
		name?: string;
		instructions?: string | null;
		icon?: string | null;
		accent_color?: string | null;
		cover_url?: string | null;
		target_on?: string | null;
		target_span?: ThreadTarget['span'];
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

	async function openBrief() {
		briefOpen = true;
		await tick();
		briefEl?.focus();
	}
	async function commitBrief() {
		briefOpen = false;
		const brief = briefDraft.trim() || null;
		if (brief !== (thread.instructions ?? null)) await save({ instructions: brief });
	}

	let iconOpen = $state(false);
	let viewOpen = $state(false);
	let addOpen = $state(false);
	let menuOpen = $state(false);
	let coverOpen = $state(false);
	const color = $derived(projectColor(thread));
	const current = $derived(threadState(thread));
	const covered = $derived(!!thread.cover_url);
	/** An ended thread is read, not edited, until it is reopened. */
	const ended = $derived(!!thread.archived_at);

	function choose(close: () => void, change: () => void | Promise<void>) {
		close();
		void change();
	}

	// A server keeps only the fields it knows, so the menu offers only those.
	let boxApi = $state(0);
	$effect(() => {
		void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});

	// The target: a date you set, shown as written. The picker starts on the
	// target's day, or today, and offers the four spans that day sits in.
	const target = $derived(targetOf(thread));
	const targetText = $derived(target ? `${target.span === 'day' ? 'By ' : ''}${targetLabel(target)}` : '');
	const canTarget = $derived(!ended && boxApi >= TARGET_MIN_API);
	let targetOpen = $state(false);
	let targetDay = $state(getLocalDateSlug());
	$effect(() => {
		if (targetOpen) targetDay = target?.on ?? getLocalDateSlug();
	});
	/** The thread can take a link: offered in words while it has none, and as a plus after the names once it has. */
	const canLink = $derived(!ended && linksReady && !!onAddLink);
	// The line shows eight names until you ask for the rest.
	const LINKS_SHOWN = 8;
	let allLinks = $state(false);
	const shownLinks = $derived(allLinks ? links : links.slice(0, LINKS_SHOWN));

	/** A linked name's menu: open its page, and take it out when the thread holds it directly. */
	function linkMenu(e: MouseEvent, link: ProjectGraphNode) {
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{ id: 'open', label: 'Open', icon: 'mynaui:external-link', action: () => onOpenLink?.(link.url) },
		];
		if (!ended && thread.items.some((i) => i.url === link.url)) {
			items.push({
				id: 'remove',
				label: 'Remove from thread',
				icon: 'mynaui:x',
				dividerBefore: true,
				variant: 'destructive',
				action: () => void removeFromProject(thread, link.url),
			});
		}
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	/** A date field can be cleared; the choices need a whole date. */
	const choices = $derived(/^\d{4}-\d{2}-\d{2}$/.test(targetDay) ? targetChoices(targetDay) : []);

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

	const KINDS: { id: ShowKind; label: string }[] = [
		{ id: 'all', label: 'Everything' },
		{ id: 'tasks', label: 'Tasks' },
		{ id: 'pages', label: 'Pages' },
		{ id: 'files', label: 'Files' },
		{ id: 'links', label: 'Links' },
		{ id: 'chats', label: 'Chats' },
	];
</script>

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
				<ProjectGlyph project={thread} size={covered ? 24 : 22} inherit />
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

	<div class="row">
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

		<div class="actions">
			<Popover bind:open={viewOpen} placement="bottom-end" offset={4}>
				{#snippet trigger({ toggle }: { toggle: () => void })}
					<IconButton icon="mynaui:filter" label="View" expanded={viewOpen} haspopup="menu" onclick={toggle} />
				{/snippet}
				{#snippet children({ close }: { close: () => void })}
					<div class="menu" role="menu" aria-label="View">
						<div class="menu-label">Show as</div>
						<MenuItem role="menuitemradio" checked={threadViewPrefs.showAs === 'lines'} label="Lines"
							onclick={() => threadViewPrefs.set({ showAs: 'lines' })} />
						<MenuItem role="menuitemradio" checked={threadViewPrefs.showAs === 'icons'} label="Icons"
							onclick={() => threadViewPrefs.set({ showAs: 'icons' })} />
						<div class="menu-label">Arrange</div>
						<MenuItem role="menuitemradio" checked={threadViewPrefs.arrange === 'order'} label="Your order"
							onclick={() => threadViewPrefs.set({ arrange: 'order' })} />
						<MenuItem role="menuitemradio" checked={threadViewPrefs.arrange === 'recent'} label="Most recent first"
							onclick={() => threadViewPrefs.set({ arrange: 'recent' })} />
						<MenuItem role="menuitemradio" checked={threadViewPrefs.arrange === 'kind'} label="By kind"
							onclick={() => threadViewPrefs.set({ arrange: 'kind' })} />
						<div class="menu-label">Show</div>
						{#each KINDS as k (k.id)}
							<MenuItem role="menuitemradio" checked={show === k.id} label={k.label} onclick={() => onShow(k.id)} />
						{/each}
						<div class="gap"></div>
						<MenuItem
							role="menuitemcheckbox"
							checked={threadViewPrefs.finished}
							label="Finished tasks"
							onclick={() => threadViewPrefs.set({ finished: !threadViewPrefs.finished })}
						/>
						<MenuItem icon="mynaui:search" label="Find in this thread" shortcut="/" onclick={() => choose(close, onFind)} />
					</div>
				{/snippet}
			</Popover>

			{#if !ended}
				<Popover bind:open={addOpen} placement="bottom-end" offset={4}>
					{#snippet trigger({ toggle }: { toggle: () => void })}
						<button type="button" class="tool" aria-haspopup="menu" aria-expanded={addOpen} onclick={toggle}>
							<Icon icon="mynaui:plus" width="14" />Add
						</button>
					{/snippet}
					{#snippet children({ close }: { close: () => void })}
						<div class="menu" role="menu" aria-label="Add">
							<MenuItem icon="mynaui:check-circle" label="Task" onclick={() => choose(close, onNewTask)} />
							<MenuItem icon="mynaui:file-text" label="Page" onclick={() => choose(close, onNewPage)} />
							<MenuItem icon="mynaui:message" label="Chat" onclick={() => choose(close, () => newChatInProject(thread, { beside: true }))} />
							<div class="gap"></div>
							<MenuItem icon="mynaui:upload" label="Upload files…" onclick={() => choose(close, onUpload)} />
							<MenuItem
								icon="mynaui:link"
								label="A link, or something you already have…"
								onclick={(e: MouseEvent) => {
									close();
									onPick(e);
								}}
							/>
						</div>
					{/snippet}
				</Popover>
				{#if chat}
					<Button variant="secondary" icon="mynaui:message" onclick={() => newChatInProject(thread, { beside: true })}>Chat</Button>
				{/if}
			{/if}

			<Popover bind:open={menuOpen} placement="bottom-end" offset={4}>
				{#snippet trigger({ toggle }: { toggle: () => void })}
					<IconButton icon="mynaui:dots" label="Thread settings" expanded={menuOpen} haspopup="menu" onclick={toggle} />
				{/snippet}
				{#snippet children({ close }: { close: () => void })}
					<div class="menu" role="menu" aria-label="Thread settings">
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
							<MenuItem
								role="menuitemcheckbox"
								checked={thread.is_suggesting !== false}
								label="Suggestions and insights"
								description="Your server looks at this thread each morning."
								onclick={() => save({ is_suggesting: thread.is_suggesting === false })}
							/>
						{/if}
						<div class="gap"></div>
						{#if ended}
							<MenuItem icon="mynaui:undo" label="Reopen" onclick={() => choose(close, () => reopenProject(thread))} />
						{:else}
							<MenuItem icon="mynaui:check-circle" label="Finish" description="You did what it was for."
								onclick={() => choose(close, () => endProject(thread, 'finished'))} />
							<MenuItem icon="mynaui:archive" label="Archive" description="Put away without finishing. Everything in it stays."
								onclick={() => choose(close, () => endProject(thread, 'archived'))} />
						{/if}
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
			{#if extra}
				<span class="extra">{@render extra()}</span>
			{/if}
		</div>
	</div>

	<!-- The cover picker hangs from the header's right edge, wherever the menu that opened it is. -->
	<Popover bind:open={coverOpen} placement="bottom-end" offset={4}>
		{#snippet trigger()}<span class="cover-anchor" aria-hidden="true"></span>{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<CoverImagePicker value={thread.cover_url ?? null} onSelect={(url) => save({ cover_url: url })} {close} />
		{/snippet}
	</Popover>
</header>

{#if briefOpen}
	<textarea
		bind:this={briefEl}
		class="dek open"
		bind:value={briefDraft}
		rows="1"
		placeholder="What is this thread for? Every chat here follows it."
		aria-label="Description"
		onblur={commitBrief}
		onkeydown={(e) => {
			if (e.key === 'Escape') {
				briefDraft = thread.instructions ?? '';
				e.currentTarget.blur();
			}
		}}
	></textarea>
{:else if thread.instructions}
	<button type="button" class="dek" disabled={ended} aria-label="Description. Press to edit" onclick={openBrief}>{thread.instructions}</button>
{:else if !ended}
	<button type="button" class="dek empty" onclick={openBrief}>What is this thread for?</button>
{/if}

{#if target || canTarget || links.length > 0 || canLink}
	<div class="facts">
		<Popover bind:open={targetOpen} placement="bottom-start" offset={4}>
			{#snippet trigger({ toggle }: { toggle: () => void })}
				{#if target && canTarget}
					<button
						type="button"
						class="link"
						aria-haspopup="dialog"
						aria-expanded={targetOpen}
						aria-label={`Target: ${targetText}. Press to change`}
						onclick={toggle}>{targetText}</button
					>
				{:else if target}
					<span>{targetText}</span>
				{:else if canTarget}
					<button type="button" class="link empty" aria-haspopup="dialog" aria-expanded={targetOpen} onclick={toggle}>Set a target</button>
				{/if}
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu aim" role="dialog" aria-label="Aim for">
					<div class="menu-label">Aim for</div>
					<div class="aim-day">
						<Input type="date" bind:value={targetDay} id={`target-${thread.id}`} />
					</div>
					{#each choices as c (c.span)}
						<MenuItem
							role="menuitemradio"
							checked={target?.span === c.span && target.on === c.target.on}
							label={c.kind}
							shortcut={c.label}
							onclick={() => choose(close, () => save({ target_on: c.target.on, target_span: c.span }))}
						/>
					{/each}
					{#if target}
						<div class="gap"></div>
						<MenuItem label="No target" onclick={() => choose(close, () => save({ target_on: null }))} />
					{/if}
				</div>
			{/snippet}
		</Popover>{#if (target || canTarget) && (links.length > 0 || canLink)}<span class="sep" aria-hidden="true">·</span>{/if}
		{#each shownLinks as link, i (link.url)}
			<button type="button" class="link" onclick={() => onOpenLink?.(link.url)} oncontextmenu={(e) => linkMenu(e, link)}>{link.name}</button>{i < shownLinks.length - 1 ? ', ' : ''}
		{/each}
		{#if links.length > shownLinks.length}
			<button type="button" class="link" onclick={() => (allLinks = true)}>and {links.length - shownLinks.length} more</button>
		{/if}
		{#if canLink && links.length === 0}
			<button type="button" class="link empty" onclick={(e) => onAddLink?.(e)}>Link a person or place</button>
		{:else if canLink}
			<button type="button" class="link more" aria-label="Link another person or place" data-tip="Link another" onclick={(e) => onAddLink?.(e)}>
				<Icon icon="mynaui:plus" width="12" />
			</button>
		{/if}
	</div>
{/if}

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
	.head {
		position: relative;
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.head.covered {
		flex-direction: column;
		align-items: stretch;
		gap: 12px;
	}
	.row {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px;
		flex: 1 1 auto;
		min-width: 0;
	}
	/* Paper, with only the glyph in the thread's color. */
	.tile {
		display: grid;
		place-items: center;
		flex: none;
		align-self: flex-start;
		width: 44px;
		height: 44px;
		padding: 0;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-page);
		color: var(--tile);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.tile:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}
	/* Over a cover the tile sits half on the picture, ringed in the page's
	   own ground so it reads against any painting. */
	.head.covered .tile {
		width: 48px;
		height: 48px;
		margin-top: -24px;
		margin-left: var(--tile-inset, 0);
		background: var(--color-page);
		outline: 3px solid var(--color-page);
	}
	.title,
	.dek.open {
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
		flex: 1 1 240px;
		min-width: 4ch;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 44px;
		color: var(--color-foreground);
	}
	.title::placeholder,
	.dek.open::placeholder {
		color: var(--color-foreground-subtle);
	}
	.actions {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
	}
	/* What the view around the page adds stands a little apart from the page's own controls. */
	.extra {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		margin-left: 8px;
	}
	.tool {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		height: 34px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.tool:hover,
	.tool[aria-expanded='true'] {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	/* One line until you press it; then it opens to its full length. */
	.dek {
		display: block;
		width: 100%;
		max-width: 720px;
		margin-top: 8px;
		padding: 0;
		border: 0;
		background: transparent;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 28px;
		text-align: left;
		color: var(--color-foreground-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		cursor: text;
	}
	.dek.open {
		white-space: normal;
		min-height: 28px;
		color: var(--color-foreground);
	}
	.dek.empty {
		color: var(--color-foreground-subtle);
	}
	.dek:disabled {
		cursor: default;
	}
	.cover-anchor {
		position: absolute;
		top: 0;
		right: 0;
		width: 1px;
		height: 1px;
	}
	.aim {
		min-width: 280px;
	}
	.aim-day {
		padding: 4px 8px 8px;
	}
	.facts {
		margin: 4px 0 0;
		font-size: var(--text-small);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.link {
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	.link:hover,
	.link:focus-visible {
		color: var(--color-foreground);
	}
	/* Not set yet: as quiet as an empty description. */
	.link.empty {
		color: var(--color-foreground-subtle);
	}
	.link.empty:hover,
	.link.empty:focus-visible {
		color: var(--color-foreground-muted);
	}
	.sep {
		margin: 0 8px;
		color: var(--color-foreground-subtle);
	}
	/* The plus after the names: the line's height to press, and quiet until pointed at. */
	.link.more {
		display: inline-flex;
		align-items: center;
		height: 24px;
		padding: 0 4px;
		vertical-align: top;
		color: var(--color-foreground-subtle);
	}
	.link.more:hover,
	.link.more:focus-visible {
		color: var(--color-foreground);
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 240px;
		max-width: 320px;
		max-height: 480px;
		overflow-y: auto;
		padding: 4px;
	}
	.menu-label {
		padding: 8px 12px 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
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
	.reach-label,
	.reach-num {
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.reach-num {
		font-variant-numeric: tabular-nums;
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
	/* Narrow (a phone, or one side of a split): a smaller name, and the
	   controls on their own line under it. */
	@container (max-width: 560px) {
		.title {
			flex-basis: 100%;
			font-size: var(--text-heading);
			line-height: 34px;
		}
		.actions {
			margin-left: -8px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.tile {
			transition: none;
		}
	}
</style>
