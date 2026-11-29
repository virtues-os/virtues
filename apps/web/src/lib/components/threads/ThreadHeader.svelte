<script lang="ts">
	/**
	 * The top of a thread's page, under its cover: the tile, the name edited
	 * in place, the description on one line, a quiet line of facts, and a box
	 * to ask about the thread.
	 *
	 * The line says, in order: where the thread stands (Active, Finished or
	 * Archived, which opens a menu to change it), its target date (a day,
	 * week, month or season, `$lib/threads/target`), and who and what it is
	 * about: the people, places, organizations and things its items link,
	 * the main one first. Each is there before it is set, as a quiet button
	 * ("Target date", "Who or what it's about"). A name opens its page; its
	 * menu (right-click) makes it the main subject, or takes it out of the
	 * thread when the thread holds it directly. The thread's list leaves
	 * these out, so the line is the one place they show.
	 *
	 * The controls are View (lines or icons), Arrange (your order, newest
	 * first, by kind), Filter (which kinds, finished tasks), Find, Add and the
	 * settings menu. In a thread's own tab they sit in the page bar
	 * (`usePageActions`); inside another view (`inBar` false: the Inbox) or
	 * on a phone they sit beside the name, with what the view adds (`extra`).
	 *
	 * The ask box (`chat`) starts a chat in the thread beside the page with
	 * what you typed. The Inbox leaves it out, since it has its own.
	 *
	 * The tile is paper with only its glyph in the thread's color. With a
	 * cover the tile overlaps the cover's bottom edge. The settings menu
	 * leaves out what the server is too old to keep. An ended thread says so
	 * once, with Reopen, and is read-only until then.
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
	import { usePageActions } from '$lib/stores/paneActions.svelte';
	import { askVirtues } from '$lib/stores/pendingPrompt.svelte';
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
		thread: given,
		links = [],
		linksReady = false,
		chat = true,
		inBar = false,
		finding = false,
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
		/** The people, places, organizations and things its items link. */
		links?: ProjectGraphNode[];
		/** The links have been read, so an empty list means the thread links none. */
		linksReady?: boolean;
		/** Show the ask box. Off where the view around the page has its own. */
		chat?: boolean;
		/** Put the controls in the page bar, in a thread's own tab. */
		inBar?: boolean;
		/** Find is open, so its button shows held. */
		finding?: boolean;
		/** Controls the view around the page adds after the page's own, such as the Inbox's previous, next and Open. */
		extra?: Snippet;
		/** Which kinds the list below is showing. */
		show: ShowKind;
		onShow: (kind: ShowKind) => void;
		onFind: () => void;
		onOpenLink?: (url: string) => void;
		/** Opens the picker for a person, place, organization or thing to link. */
		onAddLink?: (e: MouseEvent) => void;
		onNewTask: () => void;
		onNewPage: () => void;
		onUpload: () => void;
		/** Opens the picker for something you already have, or a link. */
		onPick: (e: MouseEvent) => void;
	} = $props();

	/**
	 * The thread, kept through a switch. The controls are drawn in the page
	 * bar (`usePageActions`), which lets go of them a moment after this
	 * header goes; in that moment the page has no thread to give, and the
	 * controls would read a thread that is not there.
	 */
	// svelte-ignore state_referenced_locally
	let kept: ProjectDetail = given;
	const thread = $derived.by(() => {
		if (given) kept = given;
		return given ?? kept;
	});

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
		main_subject_url?: string | null;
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

	// A server keeps only the fields it knows, so the page offers only those.
	let boxApi = $state(0);
	$effect(() => {
		void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});

	// ── the line ─────────────────────────────────────────────────────────
	const STATE_WORD: Record<string, string> = { active: 'Active', background: 'Active', finished: 'Finished', archived: 'Archived' };

	// The target date: a date you set, shown as written. The picker starts on
	// the target's day, or today, and offers the four spans that day sits in.
	const target = $derived(targetOf(thread));
	const targetText = $derived(target ? `${target.span === 'day' ? 'By ' : ''}${targetLabel(target)}` : '');
	const canTarget = $derived(!ended && boxApi >= TARGET_MIN_API);
	let targetDay = $state(getLocalDateSlug());
	let targetOpen = $state(false);
	$effect(() => {
		if (targetOpen) targetDay = target?.on ?? getLocalDateSlug();
	});
	/** A date field can be cleared; the choices need a whole date. */
	const choices = $derived(/^\d{4}-\d{2}-\d{2}$/.test(targetDay) ? targetChoices(targetDay) : []);

	/** Who and what it is about can be added: in words while there is none, and as a plus after the names once there is. */
	const canLink = $derived(!ended && linksReady && !!onAddLink);
	/** Choosing a main subject came with API 11. */
	const canMain = $derived(!ended && boxApi >= 11);
	const main = $derived(thread.main_subject_url ?? null);
	/** The main subject first, then the rest as the graph orders them. */
	const ordered = $derived(main ? [...links.filter((l) => l.url === main), ...links.filter((l) => l.url !== main)] : links);
	// The line shows eight names until you ask for the rest.
	const LINKS_SHOWN = 8;
	let allLinks = $state(false);
	const shownLinks = $derived(allLinks ? ordered : ordered.slice(0, LINKS_SHOWN));

	/**
	 * A name's menu: open it, make it the main subject, take it out of the
	 * thread. A click opens it under the badge, so it works by touch and
	 * keyboard too; a right-click opens it at the pointer.
	 */
	function linkMenu(e: MouseEvent, link: ProjectGraphNode, under = false) {
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{ id: 'open', label: 'Open', icon: 'mynaui:external-link', action: () => onOpenLink?.(link.url) },
		];
		if (canMain) {
			items.push(
				link.url === main
					? { id: 'main', label: 'Not the main one', icon: 'mynaui:x', action: () => void save({ main_subject_url: null }) }
					: { id: 'main', label: 'Make it the main one', icon: 'mynaui:target', action: () => void save({ main_subject_url: link.url }) },
			);
		}
		if (!ended && thread.items.some((i) => i.url === link.url)) {
			items.push({
				id: 'remove',
				label: 'Remove from thread',
				icon: 'mynaui:x',
				dividerBefore: true,
				variant: 'destructive',
				action: async () => {
					if (link.url === main) await save({ main_subject_url: null });
					await removeFromProject(thread, link.url);
				},
			});
		}
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show(under ? { x: box.left, y: box.bottom + 4 } : { x: e.clientX, y: e.clientY }, items);
	}

	// ── the ask box ──────────────────────────────────────────────────────
	let askText = $state('');
	function ask() {
		const text = askText.trim();
		if (!text) return;
		askText = '';
		askVirtues(text, thread.id, { beside: true });
	}

	// ── settings ─────────────────────────────────────────────────────────
	// Answers from: 0 is only this thread, 100 is everything with no boost.
	let reach = $state(50);
	$effect(() => {
		reach = Math.round((thread.answers_from ?? 0.5) * 100);
	});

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
	const filtering = $derived(show !== 'all' || threadViewPrefs.finished);

	const bar = usePageActions(() => (inBar ? controls : null));
	const inline = $derived(!inBar || !bar.inToolbar);
</script>

<!-- View, Arrange, Filter, Find, Add and the settings menu. -->
{#snippet controls()}
	<div class="actions">
		<Popover placement="bottom-end" offset={4}>
			{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
				<IconButton icon={threadViewPrefs.showAs === 'icons' ? 'mynaui:grid' : 'mynaui:list'} label="View" expanded={open} haspopup="menu" onclick={toggle} />
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu" role="menu" aria-label="View">
					<MenuItem role="menuitemradio" icon="mynaui:list" checked={threadViewPrefs.showAs === 'lines'} label="Lines"
						onclick={() => choose(close, () => threadViewPrefs.set({ showAs: 'lines' }))} />
					<MenuItem role="menuitemradio" icon="mynaui:grid" checked={threadViewPrefs.showAs === 'icons'} label="Icons"
						onclick={() => choose(close, () => threadViewPrefs.set({ showAs: 'icons' }))} />
				</div>
			{/snippet}
		</Popover>
		<Popover placement="bottom-end" offset={4}>
			{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
				<IconButton icon="mynaui:sort" label="Arrange" expanded={open} haspopup="menu" onclick={toggle} />
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu" role="menu" aria-label="Arrange">
					<MenuItem role="menuitemradio" checked={threadViewPrefs.arrange === 'order'} label="Your order"
						onclick={() => choose(close, () => threadViewPrefs.set({ arrange: 'order' }))} />
					<MenuItem role="menuitemradio" checked={threadViewPrefs.arrange === 'recent'} label="Newest first"
						onclick={() => choose(close, () => threadViewPrefs.set({ arrange: 'recent' }))} />
					<MenuItem role="menuitemradio" checked={threadViewPrefs.arrange === 'kind'} label="By kind"
						onclick={() => choose(close, () => threadViewPrefs.set({ arrange: 'kind' }))} />
				</div>
			{/snippet}
		</Popover>
		<Popover placement="bottom-end" offset={4}>
			{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
				<IconButton icon="mynaui:filter" label="Filter" expanded={open} pressed={filtering} haspopup="menu" onclick={toggle} />
			{/snippet}
			{#snippet children()}
				<div class="menu" role="menu" aria-label="Filter">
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
				</div>
			{/snippet}
		</Popover>
		<IconButton icon="mynaui:search" label="Search" pressed={finding} onclick={onFind} />

		{#if !ended}
			<Popover placement="bottom-end" offset={4}>
				{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
					<button type="button" class="tool" aria-haspopup="menu" aria-expanded={open} onclick={toggle}>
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
							label="A link, or something you have"
							onclick={(e: MouseEvent) => {
								close();
								onPick(e);
							}}
						/>
					</div>
				{/snippet}
			</Popover>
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
								aria-valuetext={reach <= 5 ? 'This thread only' : reach >= 95 ? 'Everything' : `${reach}`}
								onchange={() => save({ answers_from: reach / 100 })}
							/>
							<div class="reach-ends" aria-hidden="true"><span>This thread</span><span>Everything</span></div>
						</div>
						<MenuItem
							role="menuitemcheckbox"
							checked={thread.is_suggesting !== false}
							label="Suggestions"
							onclick={() => save({ is_suggesting: thread.is_suggesting === false })}
						/>
					{/if}
					<div class="gap"></div>
					<MenuItem
						icon="mynaui:trash"
						label="Delete thread"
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
{/snippet}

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
		{#if inline}{@render controls()}{/if}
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
		placeholder="What is this thread for?"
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

<div class="facts">
	<Popover placement="bottom-start" offset={4}>
		{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
			<button type="button" class="link" aria-haspopup="menu" aria-expanded={open} aria-label={`${STATE_WORD[current]}. Press to change`} onclick={toggle}>{STATE_WORD[current]}</button>
		{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<div class="menu" role="menu" aria-label="Where it stands">
				<MenuItem role="menuitemradio" checked={!ended} label="Active" onclick={() => choose(close, () => (ended ? reopenProject(thread) : undefined))} />
				<MenuItem role="menuitemradio" checked={current === 'finished'} label="Finished"
					onclick={() => choose(close, () => (current === 'finished' ? undefined : endProject(thread, 'finished')))} />
				<MenuItem role="menuitemradio" checked={current === 'archived'} label="Archived"
					onclick={() => choose(close, () => (current === 'archived' ? undefined : endProject(thread, 'archived')))} />
			</div>
		{/snippet}
	</Popover>
	{#if target || canTarget}
		<Popover bind:open={targetOpen} placement="bottom-start" offset={4}>
			{#snippet trigger({ toggle }: { toggle: () => void })}
				{#if target && canTarget}
					<button type="button" class="link" aria-haspopup="dialog" aria-expanded={targetOpen} aria-label={`Target date: ${targetText}. Press to change`} onclick={toggle}>{targetText}</button>
				{:else if target}
					<span>{targetText}</span>
				{:else}
					<button type="button" class="link empty" aria-haspopup="dialog" aria-expanded={targetOpen} onclick={toggle}>Target date</button>
				{/if}
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu aim" role="dialog" aria-label="Target date">
					<div class="menu-label">Target date</div>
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
						<MenuItem label="No target date" onclick={() => choose(close, () => save({ target_on: null }))} />
					{/if}
				</div>
			{/snippet}
		</Popover>
	{/if}
	{#if links.length > 0 || canLink}
		{#each shownLinks as link, i (link.url)}
			<button
				type="button"
				class="link"
				class:main={link.url === main}
				data-tip={link.url === main ? 'The main one' : undefined}
				aria-haspopup="menu"
				onclick={(e) => linkMenu(e, link, true)}
				oncontextmenu={(e) => linkMenu(e, link)}>{link.name}</button
			>
		{/each}
		{#if ordered.length > shownLinks.length}
			<button type="button" class="link" onclick={() => (allLinks = true)}>and {ordered.length - shownLinks.length} more</button>
		{/if}
		{#if canLink && links.length === 0}
			<button type="button" class="link empty" onclick={(e) => onAddLink?.(e)}>Who or what it's about</button>
		{:else if canLink}
			<button type="button" class="link more" aria-label="Add who or what it's about" data-tip="Add another" onclick={(e) => onAddLink?.(e)}>
				<Icon icon="mynaui:plus" width="12" />
			</button>
		{/if}
	{/if}
</div>

{#if chat && !ended}
	<textarea
		class="ask"
		bind:value={askText}
		rows="1"
		placeholder={`Ask about ${thread.name || 'this thread'}`}
		aria-label="Ask about this thread. A chat opens beside the page."
		onkeydown={(e) => {
			if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
				e.preventDefault();
				ask();
			}
		}}
	></textarea>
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
		margin-top: 12px;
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
	/* The line under the description: a row of badges, each a button. */
	.facts {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		margin: 16px 0 0;
		font-size: var(--text-small);
		line-height: 24px;
		color: var(--color-foreground-muted);
	}
	.facts :global(.popover-trigger) {
		display: inline-flex;
	}
	.link {
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	.facts .link,
	.facts > span {
		display: inline-flex;
		align-items: center;
		height: 24px;
		padding: 0 12px;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.facts .link:hover,
	.facts .link:focus-visible,
	.facts .link[aria-expanded='true'] {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	/* Not set yet: the badge's outline only, as quiet as an empty description. */
	.facts .link.empty {
		background: transparent;
		outline: 1px solid var(--color-border);
		outline-offset: -1px;
		color: var(--color-foreground-subtle);
	}
	.facts .link.empty:hover,
	.facts .link.empty:focus-visible {
		color: var(--color-foreground-muted);
	}
	/* Add another: a round badge with a plus. */
	.facts .link.more {
		justify-content: center;
		width: 24px;
		padding: 0;
		background: transparent;
		color: var(--color-foreground-subtle);
	}
	.facts .link.more:hover,
	.facts .link.more:focus-visible {
		background: var(--hover-bg);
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
	/* The main subject leads the line, in the page's ink. */
	.facts .link.main {
		color: var(--color-foreground);
		background: var(--active-bg, var(--hover-bg));
	}
	/* Ask about the thread: a box across the page, under the line. */
	.ask {
		display: block;
		width: 100%;
		min-height: 44px;
		margin-top: 16px;
		padding: 10px 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		background: var(--color-page);
		resize: none;
		field-sizing: content;
		font: inherit;
		font-size: var(--text-label);
		line-height: 22px;
		color: var(--color-foreground);
		outline: none;
		transition: border-color var(--motion-hover-out) var(--ease-premium);
	}
	.ask::placeholder {
		color: var(--color-foreground-subtle);
	}
	.ask:hover,
	.ask:focus {
		border-color: var(--color-foreground-subtle);
		transition-duration: var(--motion-hover-in);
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
		.tile,
		.ask {
			transition: none;
		}
	}
</style>
