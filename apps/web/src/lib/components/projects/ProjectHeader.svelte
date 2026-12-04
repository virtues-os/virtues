<script lang="ts">
	/**
	 * The top of a project's page, under its cover: the tile, the name edited
	 * in place, the property table (Goal, End date and Links, labels on the left in
	 * muted text), and under it the abstract of the project's story when it
	 * has one: a few sentences on where the project stands, with the day
	 * they were written.
	 *
	 * - **Goal** is the goal in your words.
	 * - **End date** is a day, week, month or season
	 *   (`$lib/projects/target`), with or without a goal. Pressing it opens
	 *   its picker: the kind of span, a date inside it, and a line that
	 *   says which span that is. A choice is saved as it is made. A date
	 *   past is a plain date.
	 * - **Links** are the people, places, organizations and objects its items
	 *   link, the main one first in darker text. A name opens its menu: open
	 *   it, make it the main link, or take it out of the project when the
	 *   project holds it directly.
	 *
	 * The controls are Ask (a chat about the project, beside it), Add, and
	 * More, which holds the cover, icon and color, Write its story or Update
	 * its story (for a project with records),
	 * whether chats answer only from this project, Archive and Delete. In a
	 * project's own tab they sit in the page bar, or on a phone in its top
	 * bar (`usePageActions`); inside another view (`inBar` false: the Inbox)
	 * they sit beside the name, with what the view adds (`extra`). The
	 * Virtues Tracking switch is in its rail (`ProjectTracking`).
	 *
	 * The tile is paper with only its glyph in the project's color. With a
	 * cover the tile overlaps the cover's bottom edge. The menus leave out
	 * what the server is too old to keep. An archived project says so once,
	 * with Unarchive, and is read-only until then.
	 */
	import type { ProjectDetail, ProjectGraphNode } from '$lib/api/client';
	import { boxApiVersion } from '$lib/boxApi';
	import CoverImagePicker from '$lib/components/CoverImagePicker.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import IconPicker from '$lib/components/IconPicker.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import { Button, IconButton, Input } from '$lib';
	import Segmented from '$lib/components/Segmented.svelte';
	import { Popover } from '$lib/floating';
	import { projectStore } from '$lib/stores/project.svelte';
	import { usePageActions } from '$lib/stores/paneActions.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { TARGET_MIN_API, spanEnd, spanStart, targetLabel, targetOf, type ProjectTarget, type TargetSpan } from '$lib/projects/target';
	import { getLocalDateSlug, parseDateSlug } from '$lib/utils/dateUtils';
	import { untrack } from 'svelte';
	import { PROJECT_ICON } from '$lib/utils/iconHelpers';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { deleteProject, endProject, memberIcon, newChatInProject, openProjects, removeFromProject, reopenProject } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';
	import type { Snippet } from 'svelte';
	import { plain, type StorySentence } from '$lib/projects/story';

	let {
		project: given,
		links = [],
		linksReady = false,
		inBar = false,
		extra,
		onOpenLink,
		onAddLink,
		onNewTask,
		onNewPage,
		onUpload,
		onPick,
		abstract = [],
		abstractAt,
		hasStory = false,
		onWriteStory,
		writingStory = false,
	}: {
		project: ProjectDetail;
		/** The people, places, organizations and things its items link. */
		links?: ProjectGraphNode[];
		/** The links have been read, so an empty list means the project links none. */
		linksReady?: boolean;
		/** Put the controls in the page bar, in a project's own tab. */
		inBar?: boolean;
		/** Controls the view around the page adds after the page's own, such as the Inbox's previous, next and Open. */
		extra?: Snippet;
		onOpenLink?: (url: string) => void;
		/** Opens the picker for a person, place, organization or thing to link. */
		onAddLink?: (e: MouseEvent) => void;
		onNewTask: () => void;
		onNewPage: () => void;
		onUpload: () => void;
		/** Opens the picker for something you already have, or a link. */
		onPick: (e: MouseEvent) => void;
		/** The story's abstract, paragraph by paragraph. Empty when the project has no story. */
		abstract?: StorySentence[][];
		/** When the story was last written. */
		abstractAt?: string;
		/** The project has a story, so asking for one updates it. */
		hasStory?: boolean;
		/** Asks your server to write or update the story now. Given only when the project has records. */
		onWriteStory?: () => void;
		/** Your server is writing or updating the story. */
		writingStory?: boolean;
	} = $props();

	/**
	 * The project, kept through a switch. The controls are drawn in the page
	 * bar (`usePageActions`), which lets go of them a moment after this
	 * header goes; in that moment the page has no project to give, and the
	 * controls would read a project that is not there.
	 */
	// svelte-ignore state_referenced_locally
	let kept: ProjectDetail = given;
	const project = $derived.by(() => {
		if (given) kept = given;
		return given ?? kept;
	});

	let nameDraft = $state('');
	let nameFocused = $state(false);
	let goalDraft = $state('');
	let goalOpen = $state(false);
	$effect(() => {
		if (!nameFocused) nameDraft = project.name;
		if (!goalOpen) goalDraft = project.goal ?? '';
	});

	type Patch = {
		name?: string;
		icon?: string | null;
		accent_color?: string | null;
		cover_url?: string | null;
		target_on?: string | null;
		target_span?: ProjectTarget['span'];
		main_subject_url?: string | null;
		answers_from?: number;
		goal?: string | null;
		is_tracking?: boolean;
	};
	async function save(patch: Patch) {
		try {
			await projectStore.update(project.id, patch);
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
			nameDraft = project.name;
			return;
		}
		if (name !== project.name) await save({ name });
	}

	/**
	 * Grows the goal with its text where the browser lacks
	 * `field-sizing: content` (Firefox, older Safari).
	 */
	function autosize(node: HTMLTextAreaElement, _text: string) {
		if (CSS.supports('field-sizing', 'content')) return;
		const fit = () => {
			node.style.height = 'auto';
			node.style.height = `${node.scrollHeight}px`;
		};
		fit();
		node.addEventListener('input', fit);
		return { update: fit, destroy: () => node.removeEventListener('input', fit) };
	}

	async function commitGoal() {
		goalOpen = false;
		const goal = goalDraft.trim() || null;
		if (goal !== (project.goal ?? null)) await save({ goal });
	}

	let iconOpen = $state(false);
	let menuOpen = $state(false);
	let coverOpen = $state(false);
	const color = $derived(projectColor(project));
	const covered = $derived(!!project.cover_url);
	/** An archived project is read, not edited, until it is unarchived. */
	const ended = $derived(!!project.archived_at);

	function choose(close: () => void, change: () => void | Promise<void>) {
		close();
		void change();
	}

	// A server keeps only the fields it knows, so the page offers only those.
	let boxApi = $state(0);
	$effect(() => {
		void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});

	// ── the properties ───────────────────────────────────────────────────
	// The end date: a date you set, shown as written. Its picker holds a
	// kind of span and a day inside it, and saves each change as it is made.
	const target = $derived(targetOf(project));
	const targetText = $derived(target ? `${target.span === 'day' ? 'By ' : ''}${targetLabel(target)}` : '');
	const canTarget = $derived(!ended && boxApi >= TARGET_MIN_API);
	const SPANS: { value: TargetSpan; label: string }[] = [
		{ value: 'day', label: 'Day' },
		{ value: 'week', label: 'Week' },
		{ value: 'month', label: 'Month' },
		{ value: 'season', label: 'Season' },
	];
	let targetDay = $state(getLocalDateSlug());
	let targetSpan = $state<TargetSpan>('day');
	let targetOpen = $state(false);
	// The picker starts from the saved date each time it opens, and only
	// then: a project read again while it is open must not put back what
	// you are changing.
	$effect(() => {
		if (!targetOpen) return;
		untrack(() => {
			targetDay = target?.on ?? getLocalDateSlug();
			targetSpan = target?.span ?? 'day';
		});
	});
	/** The span the picker's day and kind make, or null while the date field is cleared or half typed. */
	const picked = $derived.by((): ProjectTarget | null => {
		if (!/^\d{4}-\d{2}-\d{2}$/.test(targetDay)) return null;
		return { on: getLocalDateSlug(spanStart(parseDateSlug(targetDay), targetSpan)), span: targetSpan };
	});
	/** What the picked span covers, in words: "Spring 2027, Mar 1 to May 31". */
	const pickedText = $derived.by(() => {
		if (!picked) return '';
		const short = (d: Date) => d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
		const name = targetLabel(picked);
		return picked.span === 'day' ? name : `${name}, ${short(parseDateSlug(picked.on))} to ${short(spanEnd(picked))}`;
	});
	function saveTarget() {
		if (!picked) return;
		if (target && target.on === picked.on && target.span === picked.span) return;
		void save({ target_on: picked.on, target_span: picked.span });
	}
	function chooseSpan(span: TargetSpan) {
		targetSpan = span;
		saveTarget();
	}

	/** Who and what it is about can be added: in words while there is none, and as a plus after the names once there is. */
	const canLink = $derived(!ended && linksReady && !!onAddLink);
	/** Choosing the main link came with API 11. */
	const canMain = $derived(!ended && boxApi >= 11);
	const main = $derived(project.main_subject_url ?? null);
	/** The main link first, then the rest as the graph orders them. */
	const ordered = $derived(main ? [...links.filter((l) => l.url === main), ...links.filter((l) => l.url !== main)] : links);
	// The row shows eight names until you ask for the rest.
	const LINKS_SHOWN = 8;
	let allLinks = $state(false);
	const shownLinks = $derived(allLinks ? ordered : ordered.slice(0, LINKS_SHOWN));

	/**
	 * A name's menu: open it, make it the main link, take it out of the
	 * project. A click opens it under the badge, so it works by touch and
	 * keyboard too; a right-click opens it at the pointer.
	 */
	function linkMenu(e: MouseEvent, link: ProjectGraphNode, under = false) {
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{ id: 'open', label: 'Open', icon: 'mynaui:external-link', action: () => onOpenLink?.(link.url) },
		];
		// A project always has one main link once it has a link, so the menu
		// only offers to move it.
		if (canMain && link.url !== main) {
			items.push({ id: 'main', label: 'Make it the main link', icon: 'mynaui:target', action: () => void save({ main_subject_url: link.url }) });
		}
		if (!ended && project.items.some((i) => i.url === link.url)) {
			items.push({
				id: 'remove',
				label: 'Remove from project',
				icon: 'mynaui:x',
				dividerBefore: true,
				variant: 'destructive',
				action: () => removeFromProject(project, link.url),
			});
		}
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show(under ? { x: box.left, y: box.bottom + 4 } : { x: e.clientX, y: e.clientY }, items);
	}

	// ── settings ─────────────────────────────────────────────────────────
	// A chat in the project answers from everything you have, with the
	// project's own things first (`answers_from` 0.5), or from the project
	// alone (0). Your server keeps a number; the page offers the two.
	const onlyHere = $derived((project.answers_from ?? 0.5) <= 0.05);

	// No confirm: a trip to Recently deleted, with the Undo in the toast. The
	// page it was on goes, so the window lands on the list.
	async function doDelete() {
		if (await deleteProject(project)) openProjects();
	}

	function day(iso: string): string {
		return new Date(iso).toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
	}

	/** A chat about the project, beside it, so the page stays in view. */
	function ask() {
		newChatInProject(project, { beside: true });
	}

	const bar = usePageActions(() => (inBar ? controls : null), { phone: true });
	const inline = $derived(!inBar || !bar.inToolbar);
</script>

<!-- Ask, Add and More. -->
{#snippet controls()}
	<div class="actions">
		{#if !ended}
			<button type="button" class="tool" onclick={ask}><Icon icon="mynaui:message" width="14" />Ask</button>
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
						<MenuItem icon="mynaui:message" label="Chat" onclick={() => choose(close, () => newChatInProject(project, { beside: true }))} />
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
				<IconButton icon="mynaui:dots" label="More" expanded={menuOpen} haspopup="menu" onclick={toggle} />
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu" role="menu" aria-label="More">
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
					{#if boxApi >= 6 && !ended}
						<MenuItem
							role="menuitemcheckbox"
							checked={onlyHere}
							label="Answer only from this project"
							onclick={() => save({ answers_from: onlyHere ? 0.5 : 0 })}
						/>
					{/if}
					{#if onWriteStory && !ended}
						<MenuItem icon="mynaui:pen" label={hasStory ? 'Update its story' : 'Write its story'} disabled={writingStory} onclick={() => choose(close, onWriteStory)} />
					{/if}
					<div class="gap rule"></div>
					{#if !ended}
						<MenuItem icon="mynaui:archive" label="Archive project" onclick={() => choose(close, () => endProject(project))} />
					{/if}
					<MenuItem
						icon="mynaui:trash"
						label="Delete project"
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
				<ProjectGlyph project={project} size={covered ? 24 : 22} inherit />
			</button>
		{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<IconPicker
				value={project.icon ?? null}
				onSelect={(icon) => save({ icon })}
				{close}
				color={project.accent_color ?? null}
				onColorSelect={(accent_color) => save({ accent_color })}
				label={project.name}
				fallback={PROJECT_ICON}
			/>
		{/snippet}
	</Popover>

	<div class="row">
		<textarea
			class="title"
			data-page-heading
			bind:value={nameDraft}
			rows="1"
			readonly={ended}
			placeholder="Untitled project"
			aria-label="Name"
			onfocus={() => (nameFocused = true)}
			onblur={commitName}
			onkeydown={(e) => {
				if (e.key === 'Enter') {
					e.preventDefault();
					e.currentTarget.blur();
				}
				if (e.key === 'Escape') {
					nameDraft = project.name;
					e.currentTarget.blur();
				}
			}}
		></textarea>
		{#if inline}{@render controls()}{/if}
	</div>

	<CoverImagePicker open={coverOpen} value={project.cover_url ?? null} onSelect={(url) => save({ cover_url: url })} close={() => (coverOpen = false)} />
</header>

<!-- The property table. A field is always its own field, so a click puts
     the caret where you clicked. Enter saves; Shift-Enter starts a new
     line; Escape puts it back. -->
<dl class="props" aria-label="Properties">
	<div class="prop">
		<dt>Goal</dt>
		<dd>
			{#if !ended}
				<textarea
					class="field"
					bind:value={goalDraft}
					use:autosize={goalDraft}
					rows="1"
					placeholder="What do you want done?"
					aria-label="Goal"
					onfocus={() => (goalOpen = true)}
					onblur={commitGoal}
					onkeydown={(e) => {
						if (e.key === 'Escape') {
							goalDraft = project.goal ?? '';
							e.currentTarget.blur();
						} else if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
							e.preventDefault();
							e.currentTarget.blur();
						}
					}}
				></textarea>
			{:else}
				<p class="field">{project.goal ?? ''}</p>
			{/if}
		</dd>
	</div>
	{#if target || canTarget}
		<div class="prop">
			<dt>End date</dt>
			<dd>
				{#if canTarget}
					<Popover bind:open={targetOpen} placement="bottom-start" offset={4}>
						{#snippet trigger({ toggle }: { toggle: () => void })}
							<button type="button" class="field date" class:unset={!target} aria-haspopup="dialog" aria-expanded={targetOpen} onclick={toggle}
								>{target ? targetText : 'Add an end date'}</button
							>
						{/snippet}
						{#snippet children({ close }: { close: () => void })}
							<div class="aim" role="dialog" aria-label="End date">
								<Segmented value={targetSpan} options={SPANS} label="The end date is a" onchange={chooseSpan} />
								<Input type="date" bind:value={targetDay} id={`target-${project.id}`} onchange={saveTarget} />
								<p class="aim-says" aria-live="polite">{pickedText || 'Choose a date.'}</p>
								{#if target}
									<div class="aim-foot">
										<Button variant="ghost" onclick={() => choose(close, () => save({ target_on: null }))}>Remove end date</Button>
									</div>
								{/if}
							</div>
						{/snippet}
					</Popover>
				{:else}
					<p class="field">{targetText}</p>
				{/if}
			</dd>
		</div>
	{/if}
	<div class="prop">
		<dt>Links</dt>
		<dd class="links">
			{#each shownLinks as link (link.url)}
				<button
					type="button"
					class="link"
					class:main={link.url === main}
					data-tip={link.url === main ? 'Main link' : undefined}
					aria-haspopup="menu"
					onclick={(e) => linkMenu(e, link, true)}
					oncontextmenu={(e) => linkMenu(e, link)}><Icon icon={memberIcon(link.url)} width="12" />{link.name}</button
				>
			{/each}
			{#if ordered.length > shownLinks.length}
				<button type="button" class="link" onclick={() => (allLinks = true)}>and {ordered.length - shownLinks.length} more</button>
			{/if}
			{#if canLink}
				<button type="button" class="add-link" aria-label="Add a link: a person, place, organization or object" onclick={(e) => onAddLink?.(e)}>
					<Icon icon="mynaui:plus" width="12" />
				</button>
			{/if}
		</dd>
	</div>
</dl>

{#if abstract.length > 0}
	<div class="abstract">
		{#each abstract as paragraph, i (i)}
			<p>{plain(paragraph)}</p>
		{/each}
		{#if abstractAt}<div class="as-of">As of {day(abstractAt)}</div>{/if}
	</div>
{/if}
{#if writingStory}
	<p class="writing">
		<Icon icon="mynaui:spinner" width="14" class="spin" />{hasStory
			? "Your server is reading what came in since it wrote this project's story."
			: "Your server is writing this project's story."}
	</p>
{/if}

{#if ended}
	<div class="ended">
		<Icon icon="mynaui:archive" width="16" />
		<span>
			You archived this project on {day(project.archived_at!)}. Unarchive it to add more.
		</span>
		<Button variant="secondary" onclick={() => reopenProject(project)}>Unarchive</Button>
	</div>
{/if}

<style>
	/* The story's abstract: where the project stands, in the story's type. */
	.abstract {
		margin-top: 20px;
	}
	.abstract p {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 28px;
		color: var(--color-foreground);
		text-wrap: pretty;
	}
	.abstract p + p {
		margin-top: 12px;
	}
	.as-of {
		margin-top: 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.writing {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 16px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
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
	/* Paper, with only the glyph in the project's color. */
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
	.title {
		display: block;
		flex: 1 1 240px;
		min-width: 4ch;
		padding: 0;
		border: 0;
		background: transparent;
		resize: none;
		overflow: hidden;
		outline: none;
		field-sizing: content;
		font-family: var(--font-heading);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 44px;
		color: var(--color-foreground);
	}
	.title::placeholder {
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
		gap: 6px;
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

	/* The property table: muted labels on the left, values in the page's ink. */
	.props {
		display: flex;
		flex-direction: column;
		margin: 16px 0 0;
		font-size: var(--text-label);
		line-height: 20px;
	}
	.prop {
		display: flex;
		align-items: flex-start;
		gap: 12px;
		min-height: 32px;
	}
	dt {
		display: flex;
		align-items: center;
		flex: 0 0 104px;
		height: 32px;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	dd {
		flex: 1 1 0;
		min-width: 0;
		margin: 0;
	}
	.field {
		display: block;
		width: 100%;
		min-height: 32px;
		margin: 0;
		padding: 6px 0;
		border: 0;
		background: transparent;
		resize: none;
		overflow: hidden;
		outline: none;
		field-sizing: content;
		font: inherit;
		font-size: var(--text-label);
		line-height: 20px;
		text-align: left;
		color: var(--color-foreground);
		white-space: pre-wrap;
	}
	.field::placeholder {
		color: var(--color-foreground-subtle);
	}
	/* The end date reads as the goal does: plain text in the row, which opens its picker when pressed. */
	button.date {
		width: auto;
		cursor: pointer;
		border-radius: var(--radius-sm);
	}
	.date.unset {
		color: var(--color-foreground-subtle);
	}
	button.date:hover,
	.date[aria-expanded='true'] {
		color: var(--color-foreground);
	}
	.links {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		padding: 4px 0;
	}
	.link {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 24px;
		padding: 0 12px 0 8px;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	/* The main link comes first, in darker text. */
	.link.main {
		color: var(--color-foreground);
	}
	.link:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.add-link {
		display: inline-grid;
		place-items: center;
		width: 24px;
		height: 24px;
		padding: 0;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.add-link:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	/* The end date's picker: the kind of span, a day in it, and what that makes. */
	.aim {
		display: flex;
		flex-direction: column;
		gap: 12px;
		width: 320px;
		padding: 12px;
	}
	.aim :global(.segmented) {
		display: flex;
		width: 100%;
	}
	.aim :global(.segmented button) {
		flex: 1 1 0;
	}
	.aim-says {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.aim-foot {
		display: flex;
		justify-content: flex-end;
		margin: 0 -4px -4px;
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 240px;
		max-width: 320px;
		max-height: 520px;
		overflow-y: auto;
		padding: 4px;
	}
	.gap {
		height: 4px;
	}
	.gap.rule {
		height: 9px;
		margin: 0 8px;
		background: linear-gradient(var(--color-border), var(--color-border)) center / 100% 1px no-repeat;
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
	/* Narrow (a phone, or one side of a split): a smaller name, the controls
	   on their own line under it, and narrower labels. */
	@container (max-width: 560px) {
		.title {
			flex-basis: 100%;
			font-size: var(--text-heading);
			line-height: 34px;
		}
		.actions {
			margin-left: -8px;
		}
		dt {
			flex-basis: 84px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.tile,
		.link {
			transition: none;
		}
	}
</style>
