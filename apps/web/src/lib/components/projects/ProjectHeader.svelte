<script lang="ts">
	/**
	 * The top of a project's page, under its cover: the tile, the name edited
	 * in place, and the property table: Goal, Description and Links, labels
	 * on the left in muted text.
	 *
	 * - **Goal** is the goal in your words, and after them the end
	 *   date (a day, week, month or season, `$lib/projects/target`) as a
	 *   pill. Once there is a goal and no date, the pill is an outlined
	 *   "End date". A date past is a plain date.
	 * - **Description** shows on one line and opens in full on a click, where
	 *   it is edited. Smart folder and chats in the project read it.
	 * - **Links** are the people, places, organizations and objects its items
	 *   link, the main one first in darker text. A name opens its menu: open
	 *   it, make it the main link, or take it out of the project when the
	 *   project holds it directly.
	 *
	 * The controls are the Smart folder switch, Ask (a chat about the project,
	 * beside it), Add, and More, which holds how the list is shown, the
	 * cover, icon and color, how far chats reach, Archive and Delete. In a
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
	import { Popover } from '$lib/floating';
	import Switch from '$lib/components/settings/Switch.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { usePageActions } from '$lib/stores/paneActions.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { TARGET_MIN_API, targetChoices, targetLabel, targetOf, type ProjectTarget } from '$lib/projects/target';
	import { projectViewPrefs } from '$lib/projects/viewPrefs.svelte';
	import { getLocalDateSlug } from '$lib/utils/dateUtils';
	import { PROJECT_ICON } from '$lib/utils/iconHelpers';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { deleteProject, endProject, memberIcon, newChatInProject, openProjects, removeFromProject, reopenProject } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';
	import { tick, type Snippet } from 'svelte';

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
	let briefDraft = $state('');
	let nameFocused = $state(false);
	let briefOpen = $state(false);
	let briefEl: HTMLTextAreaElement | undefined = $state();
	let goalDraft = $state('');
	let goalOpen = $state(false);
	$effect(() => {
		if (!nameFocused) nameDraft = project.name;
		if (!briefOpen) briefDraft = project.instructions ?? '';
		if (!goalOpen) goalDraft = project.goal ?? '';
	});

	type Patch = {
		name?: string;
		instructions?: string | null;
		icon?: string | null;
		accent_color?: string | null;
		cover_url?: string | null;
		target_on?: string | null;
		target_span?: ProjectTarget['span'];
		main_subject_url?: string | null;
		answers_from?: number;
		goal?: string | null;
		is_tracking?: boolean;
		is_adding_automatic?: boolean;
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
	 * Grows the description with its text where the browser lacks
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

	/** The description opens in full where it was, with the caret at its end. */
	async function openBrief() {
		if (ended) return;
		briefOpen = true;
		await tick();
		briefEl?.focus();
		const end = briefEl?.value.length ?? 0;
		briefEl?.setSelectionRange(end, end);
	}

	async function commitBrief() {
		briefOpen = false;
		const brief = briefDraft.trim() || null;
		if (brief !== (project.instructions ?? null)) await save({ instructions: brief });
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
	/** Smart folder as a switch, and tracking with no target date, came with API 16. */
	const SWITCHES_MIN_API = 16;
	$effect(() => {
		void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});

	// ── the properties ───────────────────────────────────────────────────
	// Smart folder turns off at any time. Turning it on is offered for a
	// project with a goal: for one with only a name, your server is meant to
	// show its drafted description and a sample first, which is not built.
	const canSmartFolder = $derived(!!project.is_adding_automatic || !!project.goal);

	// The end date: a date you set, shown as written. The picker starts on
	// the date's day, or today, and offers the four spans that day sits in.
	const target = $derived(targetOf(project));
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
	// Answers from: 0 is only this project, 100 is everything with no boost.
	let reach = $state(50);
	$effect(() => {
		reach = Math.round((project.answers_from ?? 0.5) * 100);
	});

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

<!-- Smart folder, Ask, Add and More. -->
{#snippet controls()}
	<div class="actions">
		{#if boxApi >= SWITCHES_MIN_API && !ended}
			<label class="switch-row" data-tip={canSmartFolder ? undefined : 'Smart folder needs a goal'}>
				<span>Smart folder</span>
				<Switch
					small
					checked={!!project.is_adding_automatic}
					label="Smart folder"
					disabled={!canSmartFolder}
					onchange={(next) => save({ is_adding_automatic: next })}
				/>
			</label>
		{/if}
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
					<div class="menu-label">Show</div>
					<MenuItem role="menuitemradio" icon="mynaui:list" checked={projectViewPrefs.showAs === 'lines'} label="As lines"
						onclick={() => projectViewPrefs.set({ showAs: 'lines' })} />
					<MenuItem role="menuitemradio" icon="mynaui:grid" checked={projectViewPrefs.showAs === 'icons'} label="As icons"
						onclick={() => projectViewPrefs.set({ showAs: 'icons' })} />
					<div class="gap"></div>
					<MenuItem role="menuitemradio" checked={projectViewPrefs.arrange === 'order'} label="In your order"
						onclick={() => projectViewPrefs.set({ arrange: 'order' })} />
					<MenuItem role="menuitemradio" checked={projectViewPrefs.arrange === 'recent'} label="Newest first"
						onclick={() => projectViewPrefs.set({ arrange: 'recent' })} />
					<MenuItem
						role="menuitemcheckbox"
						checked={projectViewPrefs.finished}
						label="Finished tasks"
						onclick={() => projectViewPrefs.set({ finished: !projectViewPrefs.finished })}
					/>
					<div class="gap rule"></div>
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
								<label class="reach-label" for={`reach-${project.id}`}>Answers from</label>
								<output class="reach-num" for={`reach-${project.id}`}>{reach}</output>
							</div>
							<input
								id={`reach-${project.id}`}
								type="range"
								min="0"
								max="100"
								step="1"
								bind:value={reach}
								aria-valuetext={reach <= 5 ? 'This project only' : reach >= 95 ? 'Everything' : `${reach}`}
								onchange={() => save({ answers_from: reach / 100 })}
							/>
							<div class="reach-ends" aria-hidden="true"><span>This project</span><span>Everything</span></div>
						</div>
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

	<!-- The cover picker hangs from the header's right edge, wherever the menu that opened it is. -->
	<Popover bind:open={coverOpen} placement="bottom-end" offset={4}>
		{#snippet trigger()}<span class="cover-anchor" aria-hidden="true"></span>{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<CoverImagePicker value={project.cover_url ?? null} onSelect={(url) => save({ cover_url: url })} {close} />
		{/snippet}
	</Popover>
</header>

<!-- The property table. A field is always its own field, so a click puts
     the caret where you clicked. Enter saves; Shift-Enter starts a new
     line; Escape puts it back. -->
<dl class="props" aria-label="Properties">
	<div class="prop">
		<dt>Goal</dt>
		<dd class="goal-cell">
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
			<!-- An end date is offered once there is a goal for it to end. -->
			{#if target || (canTarget && goalDraft.trim())}
				<Popover bind:open={targetOpen} placement="bottom-start" offset={4}>
					{#snippet trigger({ toggle }: { toggle: () => void })}
						{#if target && canTarget}
							<button type="button" class="date" aria-haspopup="dialog" aria-expanded={targetOpen} aria-label={`End date: ${targetText}. Press to change`} onclick={toggle}>{targetText}</button>
						{:else if target}
							<span class="date">{targetText}</span>
						{:else}
							<button type="button" class="date empty" aria-haspopup="dialog" aria-expanded={targetOpen} onclick={toggle}
								><Icon icon="mynaui:plus" width="12" />End date</button
							>
						{/if}
					{/snippet}
					{#snippet children({ close }: { close: () => void })}
						<div class="menu aim" role="dialog" aria-label="End date">
							<div class="menu-label">End date</div>
							<div class="aim-day">
								<Input type="date" bind:value={targetDay} id={`target-${project.id}`} />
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
								<MenuItem label="No end date" onclick={() => choose(close, () => save({ target_on: null }))} />
							{/if}
						</div>
					{/snippet}
				</Popover>
			{/if}
		</dd>
	</div>
	<div class="prop">
		<dt>Description</dt>
		<dd>
			{#if briefOpen}
				<textarea
					bind:this={briefEl}
					class="field"
					bind:value={briefDraft}
					use:autosize={briefDraft}
					rows="1"
					placeholder="What is this project for?"
					aria-label="Description"
					onblur={commitBrief}
					onkeydown={(e) => {
						if (e.key === 'Escape') {
							briefDraft = project.instructions ?? '';
							e.currentTarget.blur();
						} else if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
							e.preventDefault();
							e.currentTarget.blur();
						}
					}}
				></textarea>
			{:else if ended}
				<p class="field">{project.instructions ?? ''}</p>
			{:else}
				<button type="button" class="field line" class:empty={!project.instructions} aria-label="Description. Press to edit" onclick={openBrief}
					>{project.instructions || 'What is this project for?'}</button
				>
			{/if}
		</dd>
	</div>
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
	/* Smart folder: its name, then its switch, a little apart from the buttons. */
	.switch-row {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		height: 34px;
		padding: 0 8px;
		margin-right: 8px;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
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
	.field::placeholder,
	.field.empty {
		color: var(--color-foreground-subtle);
	}
	/* The description at rest: one line, opened in full by a click. */
	.field.line {
		white-space: nowrap;
		text-overflow: ellipsis;
		cursor: text;
	}
	.goal-cell {
		display: flex;
		align-items: flex-start;
		gap: 12px;
	}
	/* The goal is as wide as its words, so the end date follows them. Where
	   the browser cannot size a field by its text, the goal fills the row
	   and the date sits at its end. */
	.goal-cell .field {
		flex: 0 1 auto;
		width: auto;
		min-width: 12ch;
	}
	@supports not (field-sizing: content) {
		.goal-cell .field {
			flex: 1 1 auto;
		}
	}
	.goal-cell :global(.popover-trigger) {
		display: inline-flex;
		flex: none;
	}
	/* The end date: a pill after the goal's words, as a link is a pill, so
	   it reads as a thing to press and not as more of the goal. Before it is
	   set it is the outline with a plus, as Add a link is. */
	.date {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		height: 24px;
		margin-top: 4px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font: inherit;
		font-size: var(--text-small);
		white-space: nowrap;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	span.date {
		cursor: default;
	}
	.date.empty {
		padding-left: 8px;
		background: transparent;
		outline: 1px solid var(--color-border);
		outline-offset: -1px;
	}
	button.date:hover,
	.date[aria-expanded='true'] {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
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
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 240px;
		max-width: 320px;
		max-height: 520px;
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
	.gap.rule {
		height: 9px;
		margin: 0 8px;
		background: linear-gradient(var(--color-border), var(--color-border)) center / 100% 1px no-repeat;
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
		.link,
		.date {
			transition: none;
		}
	}
</style>
