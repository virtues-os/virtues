<script lang="ts">
	/**
	 * New project, on the frame New task shares: its glyph and color, its
	 * name, an optional goal, then a chip for the subject it is linked to.
	 * When the name is one a person, place, organization or object already
	 * has, a second chip offers to link the project to it. How things get filed is not offered until your server can file
	 * on its own.
	 *
	 * Closing keeps the draft until it is empty or the project is made.
	 */
	import CreateDialog from '$lib/components/create/CreateDialog.svelte';
	import CreateChip from '$lib/components/create/CreateChip.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import IconPicker from '$lib/components/IconPicker.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import { newProjectDialog } from '$lib/stores/newProject.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { thingsStore } from '$lib/stores/things.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { accentCss } from '$lib/sidebar/pin-colors';
	import { PROJECT_ICON } from '$lib/utils/iconHelpers';
	import { toast } from 'svelte-sonner';
	import { untrack } from 'svelte';
	import { matchSubjectName, type SubjectMatch } from '$lib/api/client';

	interface Draft {
		name: string;
		goal: string;
		icon: string | null;
		color: string | null;
		/** The subject it starts linked to. */
		under: { url: string; title: string } | null;
	}

	/** An empty draft, linked to the subject at `url` when the opener gave one. */
	function blank(url: string | null): Draft {
		const object = url?.startsWith('/object/') ? thingsStore.byId(url.slice('/object/'.length)) : undefined;
		const under = url ? { url, title: object?.title ?? 'this page' } : null;
		return { name: '', goal: '', icon: null, color: null, under };
	}

	const KIND_WORD: Record<SubjectMatch['kind'], string> = {
		person: 'a person',
		place: 'a place',
		organization: 'an organization',
		object: 'an object',
	};

	let draft = $state<Draft>(blank(null));

	// The hint: a subject you already have under the name typed. It is asked
	// a moment after typing stops, and an answer for an older name is dropped.
	let match = $state<SubjectMatch | null>(null);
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
				// absent-ok: the hint is an offer, and a server below API 14 has no such route.
			}
		}, 250);
		return () => {
			stale = true;
			clearTimeout(timer);
		};
	});
	const hint = $derived(match && match.url !== draft.under?.url ? match : null);

	let saving = $state(false);
	let glyphOpen = $state(false);

	// On each open, an empty draft takes the opener's thing; one with words
	// in it is kept. Only the opening is tracked, not the draft itself.
	$effect(() => {
		if (!newProjectDialog.isOpen) return;
		untrack(() => {
			if (!draft.name.trim() && !draft.goal.trim()) draft = blank(newProjectDialog.under);
		});
	});

	/** The glyph as ProjectGlyph draws it, from the draft. */
	const glyph = $derived({ id: 'draft', name: draft.name, icon: draft.icon, accent_color: draft.color });

	async function create() {
		const name = draft.name.trim();
		if (!name || saving) return;
		saving = true;
		try {
			const made = await projectStore.create(name, {
				icon: draft.icon,
				accent_color: draft.color,
				main_subject_url: draft.under?.url ?? null,
				goal: draft.goal.trim() || null,
			});
			await newProjectDialog.onMade?.(made);
			const show = newProjectDialog.onOpen ?? ((route: string, label: string) => windowShellStore.openTabFromRoute(route, { label }));
			draft = blank(null);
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
	bind:body={draft.goal}
	bodyPlaceholder="Add a goal, if it has one"
	canCreate={!!draft.name.trim()}
	{saving}
	createLabel="Create project"
	onCreate={create}
>
	{#snippet crumb()}
		<Icon icon={PROJECT_ICON} width="14" />
		<span class="crumb-where">Projects</span>
		<Icon icon="mynaui:chevron-right" width="12" />
		<span>New project</span>
	{/snippet}

	{#snippet lead()}
		<Popover bind:open={glyphOpen} placement="bottom-start" offset={4}>
			{#snippet trigger({ toggle })}
				<button
					type="button"
					class="glyph"
					class:tinted={!!draft.color}
					style={draft.color ? `--tile: ${accentCss(draft.color)}` : undefined}
					aria-label="Choose an icon and color"
					data-tip="Icon and color"
					onclick={toggle}
				>
					<ProjectGlyph project={glyph} size={20} inherit />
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
		<CreateChip icon="mynaui:link" label={draft.under ? `Linked to ${draft.under.title}` : 'No link'} quiet={!draft.under}>
			{#snippet menu({ close })}
				<MenuItem
					role="menuitemradio"
					checked={!draft.under}
					label="No link"
					onclick={() => {
						draft.under = null;
						close();
					}}
				/>
				{#each thingsStore.things as th (th.id)}
					<MenuItem
						role="menuitemradio"
						icon="atlas:things"
						checked={draft.under?.url === `/object/${th.id}`}
						label={th.title}
						onclick={() => {
							draft.under = { url: `/object/${th.id}`, title: th.title };
							close();
						}}
					/>
				{/each}
			{/snippet}
		</CreateChip>
		{#if hint}
			<CreateChip
				icon="mynaui:plus"
				label={`You have ${KIND_WORD[hint.kind]} called ${hint.name}. Link to it`}
				onclick={() => (draft.under = { url: hint.url, title: hint.name })}
			/>
		{/if}
	{/snippet}
</CreateDialog>

<style>
	.crumb-where {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-foreground);
	}
	/* The project's glyph in its color at a sixth, as its tile wears it everywhere. */
	.glyph {
		display: grid;
		place-items: center;
		flex: none;
		width: 36px;
		height: 36px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.glyph:hover {
		background: var(--active-bg);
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
