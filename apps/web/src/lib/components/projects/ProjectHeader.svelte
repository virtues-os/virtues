<script lang="ts">
	/**
	 * The top of a project's page, under its cover: the tile, the name edited
	 * in place, the description on one line, and a quiet line of facts.
	 *
	 * The line says, in order: where the project stands (Active, Finished or
	 * Archived, which opens a menu to change it), its target date (a day,
	 * week, month or season, `$lib/projects/target`), and who and what it is
	 * about: the people, places, organizations and things its items link,
	 * the main one first. Each is there before it is set, as a quiet button
	 * ("Target date", "Who or what it's about"). A name opens its page; its
	 * menu (right-click) makes it the main subject, or takes it out of the
	 * project when the project holds it directly. The project's list leaves
	 * these out, so the line is the one place they show.
	 *
	 * The controls are View (lines or icons), Arrange (your order, newest
	 * first, by kind), Filter (which kinds, finished tasks), Find, Add and the
	 * settings menu. In a project's own tab they sit in the page bar, or on
	 * a phone in its top bar (`usePageActions`); inside another view (`inBar`
	 * false: the Inbox) they sit beside the name, with what the view adds
	 * (`extra`).
	 *
	 * The tile is paper with only its glyph in the project's color. With a
	 * cover the tile overlaps the cover's bottom edge. The settings menu
	 * leaves out what the server is too old to keep. An ended project says so
	 * once, with Reopen, and is read-only until then.
	 */
	import { projectState, type ProjectDetail, type ProjectGraphNode, type ProjectState } from '$lib/api/client';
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
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { TARGET_MIN_API, targetChoices, targetLabel, targetOf, type ProjectTarget } from '$lib/projects/target';
	import { projectViewPrefs, type ShowKind } from '$lib/projects/viewPrefs.svelte';
	import { getLocalDateSlug } from '$lib/utils/dateUtils';
	import { PROJECT_ICON } from '$lib/utils/iconHelpers';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';
	import type { ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { deleteProject, endProject, newChatInProject, openProjects, removeFromProject, reopenProject } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';
	import type { Snippet } from 'svelte';

	let {
		project: given,
		links = [],
		linksReady = false,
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
		project: ProjectDetail;
		/** The people, places, organizations and things its items link. */
		links?: ProjectGraphNode[];
		/** The links have been read, so an empty list means the project links none. */
		linksReady?: boolean;
		/** Put the controls in the page bar, in a project's own tab. */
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
		state?: ProjectState;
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

	/**
	 * Moves the project to a state. An ended project is reopened first, and
	 * ending goes through the store so the lists move it.
	 */
	async function setState(next: ProjectState) {
		if (next === current) return;
		if (next === 'archived') return endProject(project);
		if (next === 'finished') {
			try {
				await projectStore.archive(project.id, 'finished');
			} catch (e) {
				toast.error("Your server couldn't finish that project", {
					description: e instanceof Error ? e.message : 'Nothing changed. Try again',
				});
			}
			return;
		}
		if (ended) await reopenProject(project);
		if (next === 'backlog' || current === 'backlog') await save({ state: next });
	}

	let iconOpen = $state(false);
	let menuOpen = $state(false);
	let coverOpen = $state(false);
	const color = $derived(projectColor(project));
	const current = $derived(projectState(project));
	const covered = $derived(!!project.cover_url);
	/** An ended project is read, not edited, until it is reopened. */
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

	// ── the line ─────────────────────────────────────────────────────────
	const STATE_WORD: Record<ProjectState, string> = { backlog: 'Backlog', active: 'Active', finished: 'Finished', archived: 'Archived' };
	const STATE_ORDER: ProjectState[] = ['backlog', 'active', 'finished', 'archived'];
	// Tracking works toward an end, so it needs a goal and a target date.
	const canTrack = $derived(!!project.goal && !!project.target_on);

	// The target date: a date you set, shown as written. The picker starts on
	// the target's day, or today, and offers the four spans that day sits in.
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
	// The line shows eight names until you ask for the rest.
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

	const KINDS: { id: ShowKind; label: string }[] = [
		{ id: 'all', label: 'Everything' },
		{ id: 'tasks', label: 'Tasks' },
		{ id: 'pages', label: 'Pages' },
		{ id: 'files', label: 'Files' },
		{ id: 'links', label: 'Links' },
		{ id: 'chats', label: 'Chats' },
	];
	const filtering = $derived(show !== 'all' || projectViewPrefs.finished);

	const bar = usePageActions(() => (inBar ? controls : null), { phone: true });
	const inline = $derived(!inBar || !bar.inToolbar);
</script>

<!-- View, Arrange, Filter, Find, Add and the settings menu. -->
{#snippet controls()}
	<div class="actions">
		<Popover placement="bottom-end" offset={4}>
			{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
				<IconButton icon={projectViewPrefs.showAs === 'icons' ? 'mynaui:grid' : 'mynaui:list'} label="View" expanded={open} haspopup="menu" onclick={toggle} />
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu" role="menu" aria-label="View">
					<MenuItem role="menuitemradio" icon="mynaui:list" checked={projectViewPrefs.showAs === 'lines'} label="Lines"
						onclick={() => choose(close, () => projectViewPrefs.set({ showAs: 'lines' }))} />
					<MenuItem role="menuitemradio" icon="mynaui:grid" checked={projectViewPrefs.showAs === 'icons'} label="Icons"
						onclick={() => choose(close, () => projectViewPrefs.set({ showAs: 'icons' }))} />
				</div>
			{/snippet}
		</Popover>
		<Popover placement="bottom-end" offset={4}>
			{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
				<IconButton icon="mynaui:sort" label="Arrange" expanded={open} haspopup="menu" onclick={toggle} />
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu" role="menu" aria-label="Arrange">
					<MenuItem role="menuitemradio" checked={projectViewPrefs.arrange === 'order'} label="Your order"
						onclick={() => choose(close, () => projectViewPrefs.set({ arrange: 'order' }))} />
					<MenuItem role="menuitemradio" checked={projectViewPrefs.arrange === 'recent'} label="Newest first"
						onclick={() => choose(close, () => projectViewPrefs.set({ arrange: 'recent' }))} />
					<MenuItem role="menuitemradio" checked={projectViewPrefs.arrange === 'kind'} label="By kind"
						onclick={() => choose(close, () => projectViewPrefs.set({ arrange: 'kind' }))} />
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
						checked={projectViewPrefs.finished}
						label="Finished tasks"
						onclick={() => projectViewPrefs.set({ finished: !projectViewPrefs.finished })}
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
				<IconButton icon="mynaui:dots" label="Project settings" expanded={menuOpen} haspopup="menu" onclick={toggle} />
			{/snippet}
			{#snippet children({ close }: { close: () => void })}
				<div class="menu" role="menu" aria-label="Project settings">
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
					{#if boxApi >= 13 && !ended}
						<MenuItem
							role="menuitemcheckbox"
							checked={!!project.is_tracking}
							disabled={!canTrack}
							label={canTrack ? 'Virtues Tracking' : 'Virtues Tracking needs a goal and a target date'}
							onclick={() => save({ is_tracking: !project.is_tracking })}
						/>
					{/if}
					<div class="gap"></div>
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

<!-- The description is always its own field, so clicking puts the caret
     where you clicked and the text wraps the same before and while you edit.
     Enter saves; Shift-Enter starts a new line; Escape puts it back. -->
{#if !ended}
	<textarea
		bind:this={briefEl}
		class="dek"
		bind:value={briefDraft}
		use:autosize={briefDraft}
		rows="1"
		placeholder="What is this project for?"
		aria-label="Description"
		onfocus={() => (briefOpen = true)}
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
{:else if project.instructions}
	<p class="dek">{project.instructions}</p>
{/if}

<!-- The goal is optional. A project with one can be finished and tracked. -->
{#if !ended}
	<textarea
		class="dek goal"
		bind:value={goalDraft}
		use:autosize={goalDraft}
		rows="1"
		placeholder="Add a goal"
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
{:else if project.goal}
	<p class="dek goal">{project.goal}</p>
{/if}

<div class="facts">
	<Popover placement="bottom-start" offset={4}>
		{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
			<button type="button" class="link" aria-haspopup="menu" aria-expanded={open} aria-label={`${STATE_WORD[current]}. Press to change`} onclick={toggle}>{STATE_WORD[current]}</button>
		{/snippet}
		{#snippet children({ close }: { close: () => void })}
			<div class="menu" role="menu" aria-label="Where it stands">
				{#each STATE_ORDER as s (s)}
					<MenuItem
						role="menuitemradio"
						checked={current === s}
						disabled={s === 'finished' && !project.goal && current !== 'finished'}
						label={s === 'finished' && !project.goal && current !== 'finished' ? 'Finished needs a goal' : STATE_WORD[s]}
						onclick={() => choose(close, () => setState(s))}
					/>
				{/each}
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
			<button type="button" class="link empty" aria-label="Add who or what it's about" onclick={(e) => onAddLink?.(e)}
				><Icon icon="mynaui:plus" width="12" />About</button
			>
		{:else if canLink}
			<button type="button" class="link more" aria-label="Add who or what it's about" data-tip="Add another" onclick={(e) => onAddLink?.(e)}>
				<Icon icon="mynaui:plus" width="12" />
			</button>
		{/if}
	{/if}
</div>

{#if ended}
	<div class="ended">
		<Icon icon="mynaui:archive" width="16" />
		<span>
			You {current === 'finished' ? 'finished' : 'archived'} this project on {day(project.archived_at!)}. Reopen it to add more.
		</span>
		<Button variant="secondary" onclick={() => reopenProject(project)}>Reopen</Button>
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
		flex: 1 1 240px;
		min-width: 4ch;
		font-family: var(--font-heading);
		font-weight: 400;
		font-size: var(--text-title);
		line-height: 44px;
		color: var(--color-foreground);
	}
	.title::placeholder,
	.dek::placeholder {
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
	/* The description at its full length, wrapped. It reads muted and turns
	   to full ink while you edit it. */
	/* The goal sits under the description at the body size, in the page's ink. */
	.dek.goal {
		margin-top: 4px;
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.dek {
		display: block;
		width: 100%;
		max-width: 720px;
		margin-top: 12px;
		padding: 0;
		border: 0;
		background: transparent;
		font-family: var(--font-body);
		font-weight: 400;
		font-size: var(--text-lead);
		line-height: 28px;
		text-align: left;
		color: var(--color-foreground-muted);
		white-space: pre-wrap;
		min-height: 28px;
		cursor: text;
	}
	.dek:focus {
		color: var(--color-foreground);
	}
	p.dek {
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
		gap: 4px;
		padding-left: 8px;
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
