<script lang="ts">
	/**
	 * New project, write first (`CreateDialog`). You name the project, then
	 * say in a sentence what it is for. The sentence is the project's goal,
	 * kept as you wrote it. Under it, chips for what the dialog read or
	 * found:
	 *
	 * - **End**: a date in the sentence ("in March", "by June 12") is read
	 *   as the project's end date (`readEnd`) and its words are marked. A date
	 *   you pick from the chip wins over the sentence.
	 * - **Links**: who and what it is about. The first is the main link.
	 *   When the name is one a person, place, organization or object already
	 *   has, that subject is a link your server found, an outline chip kept
	 *   unless you remove it.
	 *
	 * The glyph before the name opens its icon and color. Return in the name
	 * moves to the sentence; Return in the sentence creates. Closing keeps the
	 * draft, so a slip does not lose what you wrote.
	 *
	 * While the app hides Virtues Tracking (`TRACKING_SHOWN`), a project made
	 * here has tracking off, though an older server turns it on with a goal.
	 */
	import CreateDialog from '$lib/components/create/CreateDialog.svelte';
	import CreateChip from '$lib/components/create/CreateChip.svelte';
	import CreatePlus from '$lib/components/create/CreatePlus.svelte';
	import EndDatePicker from '$lib/components/projects/EndDatePicker.svelte';
	import IconPicker from '$lib/components/IconPicker.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import RefPicker from '$lib/components/RefPicker.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import { readEnd } from '$lib/projects/readEnd';
	import { targetLabel, type ProjectTarget } from '$lib/projects/target';
	import { TRACKING_SHOWN } from '$lib/projects/tracking';
	import { newProjectDialog } from '$lib/stores/newProject.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { thingsStore } from '$lib/stores/things.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { accentCss } from '$lib/sidebar/pin-colors';
	import { PROJECT_ICON } from '$lib/utils/iconHelpers';
	import { memberIcon } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';
	import { untrack } from 'svelte';
	import { addProjectItem, matchSubjectName, type SubjectMatch } from '$lib/api/client';

	interface Link {
		url: string;
		name: string;
	}
	interface Draft {
		name: string;
		/** What it is for, in your words: the goal. */
		sentence: string;
		icon: string | null;
		color: string | null;
		/** A picked end date, 'none' once you took it off; null reads it from the sentence. */
		end: ProjectTarget | 'none' | null;
		/** Who and what it is about, as you linked them. */
		links: Link[];
	}

	/** An empty draft, linked to the subject at `url` when the opener gave one. */
	function blank(url: string | null): Draft {
		const object = url?.startsWith('/object/') ? thingsStore.byId(url.slice('/object/'.length)) : undefined;
		const links = url ? [{ url, name: object?.title ?? 'this page' }] : [];
		return { name: '', sentence: '', icon: null, color: null, end: null, links };
	}

	let draft = $state<Draft>(blank(null));

	// On each open, an empty draft takes the opener's subject; one with words
	// in it is kept. Only the opening is tracked, not the draft itself.
	$effect(() => {
		if (!newProjectDialog.isOpen) return;
		untrack(() => {
			if (!draft.name.trim() && !draft.sentence.trim()) draft = blank(newProjectDialog.under);
		});
	});

	// ── the end date ─────────────────────────────────────────────────────
	const read = $derived(draft.end === null ? readEnd(draft.sentence) : null);
	const end = $derived(draft.end === 'none' ? null : (draft.end ?? read?.target ?? null));
	const sentenceMarks = $derived<[number, number][]>(read ? [read.mark] : []);

	// ── a subject the name already belongs to ────────────────────────────
	// Asked a moment after typing stops; an answer for an older name is dropped.
	let match = $state<SubjectMatch | null>(null);
	/** The subjects whose match you removed. */
	let passed = $state<string[]>([]);
	$effect(() => {
		const name = draft.name.trim();
		match = null;
		if (!newProjectDialog.isOpen || name.length < 2) return;
		let stale = false;
		const timer = setTimeout(async () => {
			try {
				const found = await matchSubjectName(name);
				if (!stale) match = found[0] ?? null;
			} catch {
				// absent-ok: the match is an offer, and a server below API 14 has no such route.
			}
		}, 250);
		return () => {
			stale = true;
			clearTimeout(timer);
		};
	});
	const found = $derived<Link | null>(
		match && !passed.includes(match.url) && !draft.links.some((l) => l.url === match!.url) ? { url: match.url, name: match.name } : null,
	);
	/** Every link the project is made with, the main one first. */
	const links = $derived(found ? [...draft.links, found] : draft.links);

	// ── chips ────────────────────────────────────────────────────────────
	let endOpen = $state(false);
	let addingEnd = $state(false);
	let plusOpen = $state(false);
	let plusEl = $state<HTMLElement | null>(null);
	let glyphOpen = $state(false);

	// An End chip added from + goes again when its picker closes with nothing picked.
	$effect(() => {
		if (addingEnd && !endOpen) addingEnd = false;
	});

	const LINKABLE = /^\/(person|place|org|object)\//;
	let searchAt = $state<{ x: number; y: number } | null>(null);
	function searchUnder(el: HTMLElement | null) {
		const r = el?.getBoundingClientRect();
		searchAt = { x: r?.left ?? 0, y: (r?.bottom ?? 0) + 4 };
	}
	function addLink(link: Link) {
		searchAt = null;
		if (!draft.links.some((l) => l.url === link.url)) draft.links = [...draft.links, link];
	}
	function removeLink(link: Link) {
		if (found?.url === link.url) passed = [...passed, link.url];
		else draft.links = draft.links.filter((l) => l.url !== link.url);
	}
	/** Make a link the main one: a found one becomes yours, at the front. */
	function makeMain(link: Link) {
		draft.links = [link, ...draft.links.filter((l) => l.url !== link.url)];
	}

	/** The glyph as ProjectGlyph draws it, from the draft. */
	const glyph = $derived({ id: 'draft', name: draft.name, icon: draft.icon, accent_color: draft.color });

	// ── create ───────────────────────────────────────────────────────────
	let saving = $state(false);

	async function create() {
		const name = draft.name.trim();
		if (!name || saving) return;
		saving = true;
		try {
			const [main, ...rest] = links;
			const made = await projectStore.create(name, {
				icon: draft.icon,
				accent_color: draft.color,
				main_subject_url: main?.url ?? null,
				goal: draft.sentence.trim() || null,
			});
			// The rest is the project's to keep once it exists: its end date, its
			// other links, and tracking off while the app hides it. One that fails
			// says so; the project is made either way.
			try {
				const patch: { target_on?: string; target_span?: ProjectTarget['span']; is_tracking?: boolean } = {};
				if (end) Object.assign(patch, { target_on: end.on, target_span: end.span });
				if (!TRACKING_SHOWN && made.is_tracking) patch.is_tracking = false;
				if (Object.keys(patch).length) await projectStore.update(made.id, patch);
				for (const link of rest) await addProjectItem(made.id, link.url);
			} catch (e) {
				console.error('[NewProjectDialog] finishing the new project failed:', e);
				toast.error(`Your server made "${name}" but couldn't save all of it`, { description: 'Check its end date and links on its page' });
			}
			await newProjectDialog.onMade?.(made);
			const show = newProjectDialog.onOpen ?? ((route: string, label: string) => windowShellStore.openTabFromRoute(route, { label }));
			draft = blank(null);
			passed = [];
			newProjectDialog.close();
			show(`/project/${made.id}`, made.name);
		} catch (e) {
			toast.error("Your server couldn't create that project", {
				description: e instanceof Error ? e.message : 'Nothing changed. Try again',
			});
		} finally {
			saving = false;
		}
	}
</script>

<CreateDialog
	open={newProjectDialog.isOpen}
	onClose={() => newProjectDialog.close()}
	label="New project"
	bind:title={draft.name}
	titlePlaceholder="Name the project"
	bind:body={draft.sentence}
	bodyPlaceholder="What is it for? A sentence is enough."
	bodyMarks={sentenceMarks}
	bodyAlways
	canCreate={!!draft.name.trim()}
	{saving}
	createLabel="Create project"
	onCreate={create}
>
	{#snippet lead()}
		<Popover bind:open={glyphOpen} placement="bottom-start" offset={4}>
			{#snippet trigger({ toggle })}
				<button
					type="button"
					class="glyph"
					class:tinted={!!draft.color}
					style={draft.color ? `--tile: ${accentCss(draft.color)}` : undefined}
					aria-label="Choose an icon and color"
					title="Icon and color"
					onclick={toggle}
				>
					<ProjectGlyph project={glyph} size={18} inherit />
				</button>
			{/snippet}
			{#snippet children({ close })}
				<IconPicker
					value={draft.icon}
					onSelect={(v) => (draft.icon = v)}
					{close}
					color={draft.color}
					onColorSelect={(c) => (draft.color = c)}
					label={draft.name || 'New project'}
					fallback={PROJECT_ICON}
				/>
			{/snippet}
		</Popover>
	{/snippet}

	{#snippet chips()}
		{#if end || addingEnd}
			<CreateChip bind:open={endOpen} icon="mynaui:calendar" label={end ? `Ends ${targetLabel(end)}` : 'End date'} quiet={!end}>
				{#snippet menu({ close })}
					<EndDatePicker
						target={end}
						onPick={(next) => (draft.end = next)}
						onRemove={end
							? () => {
									draft.end = 'none';
									close();
								}
							: undefined}
					/>
				{/snippet}
			</CreateChip>
		{/if}

		{#each links as link, i (link.url)}
			<CreateChip icon={memberIcon(link.url)} label={link.name} guessed={link.url === found?.url}>
				{#snippet menu({ close })}
					<MenuItem
						role="menuitemcheckbox"
						icon={memberIcon(link.url)}
						checked
						label={i === 0 ? `Main link: ${link.name}` : `Linked to ${link.name}`}
						onclick={() => {
							removeLink(link);
							close();
						}}
					/>
					{#if i > 0}
						<MenuItem
							icon="mynaui:star"
							label="Make it the main link"
							onclick={() => {
								makeMain(link);
								close();
							}}
						/>
					{/if}
				{/snippet}
			</CreateChip>
		{/each}

		<CreatePlus label={end ? 'Add a link' : 'Add an end date or a link'} bind:open={plusOpen} bind:anchor={plusEl}>
			{#snippet items({ close })}
				{#if !end}
					<MenuItem
						icon="mynaui:calendar"
						label="End date"
						onclick={() => {
							close();
							addingEnd = true;
							endOpen = true;
						}}
					/>
				{/if}
				<MenuItem
					icon="mynaui:link"
					label="Link"
					onclick={() => {
						close();
						searchUnder(plusEl);
					}}
				/>
			{/snippet}
		</CreatePlus>

		<!-- Inside the dialog, so it stacks over it as the chips' pickers do. -->
		{#if searchAt}
			<RefPicker
				mode="single"
				position={searchAt}
				placeholder="Find a person, place, organization or object…"
				excludeIds={links.map((l) => l.url)}
				filter={(e) => LINKABLE.test(e.url)}
				onSelect={(e) => addLink({ url: e.url, name: e.name })}
				onClose={() => (searchAt = null)}
			/>
		{/if}
	{/snippet}
</CreateDialog>

<style>
	/* The project's glyph in its color at a sixth, as its tile wears it everywhere. */
	.glyph {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.glyph:hover,
	.glyph:focus-visible {
		background: var(--active-bg);
		outline: none;
		transition-duration: var(--motion-hover-in);
	}
	.glyph.tinted {
		background: color-mix(in srgb, var(--tile) 16%, transparent);
		color: var(--tile);
	}
	@media (prefers-reduced-motion: reduce) {
		.glyph {
			transition: none;
		}
	}
</style>
