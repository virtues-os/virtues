<script lang="ts">
	/**
	 * New project: a full dialog in two panes. The left builds the project:
	 * its glyph and name, then Goal, Description and Links, the same three
	 * fields as the page's property table. The right says what your server
	 * will do, under the two titles the page uses, each with its switch.
	 *
	 * A project needs only a name. A goal turns Virtues Tracking and Smart
	 * folder on, and either can be turned off here before the project is
	 * made. With no goal tracking is off, since it needs one. Smart folder
	 * can still be turned on: the project is made, and its page opens Smart
	 * folder's setup, where your server shows what it would add and you
	 * correct it (`ProjectSmartFolder`). That needs a project to search for,
	 * so it cannot happen in the dialog. A server below API 19 has no setup,
	 * and there Smart folder needs a goal.
	 *
	 * From API 19 your server can draft the description from the name, the
	 * goal and the main link ("Draft one"), into the field for you to edit.
	 *
	 * When the name is one a person, place, organization or object already
	 * has, a line under the name offers to link the project to it. The first
	 * link is the main one.
	 *
	 * Cancel and the close button throw the draft away. Escape and a click
	 * outside keep it, so a slip does not lose what you wrote. ⌘Return
	 * creates from anywhere in the dialog.
	 */
	import Modal from '$lib/components/Modal.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import IconPicker from '$lib/components/IconPicker.svelte';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import RefPicker from '$lib/components/RefPicker.svelte';
	import ShapeChart from '$lib/components/projects/ShapeChart.svelte';
	import { looksForText, tasksShape } from '$lib/projects/shape';
	import Switch from '$lib/components/settings/Switch.svelte';
	import { Button, IconButton, TextAction } from '$lib';
	import { boxApiVersion } from '$lib/boxApi';
	import Popover from '$lib/floating/primitives/Popover.svelte';
	import { newProjectDialog } from '$lib/stores/newProject.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { thingsStore } from '$lib/stores/things.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { accentCss } from '$lib/sidebar/pin-colors';
	import { PROJECT_ICON } from '$lib/utils/iconHelpers';
	import { memberIcon } from '$lib/utils/projectActions';
	import { toast } from 'svelte-sonner';
	import { untrack } from 'svelte';
	import { addProjectItem, draftProjectDescription, matchSubjectName, type SubjectMatch } from '$lib/api/client';

	interface Link {
		url: string;
		name: string;
	}
	interface Draft {
		name: string;
		goal: string;
		description: string;
		icon: string | null;
		color: string | null;
		/** Who and what it is about. The first is the main link. */
		links: Link[];
		/** Each switch as you last set it; unset, it follows the goal. */
		tracking: boolean | null;
		smart: boolean | null;
	}

	/** An empty draft, linked to the subject at `url` when the opener gave one. */
	function blank(url: string | null): Draft {
		const object = url?.startsWith('/object/') ? thingsStore.byId(url.slice('/object/'.length)) : undefined;
		const links = url ? [{ url, name: object?.title ?? 'this page' }] : [];
		return { name: '', goal: '', description: '', icon: null, color: null, links, tracking: null, smart: null };
	}

	const KIND_WORD: Record<SubjectMatch['kind'], string> = {
		person: 'a person',
		place: 'a place',
		organization: 'an organization',
		object: 'an object',
	};

	let draft = $state<Draft>(blank(null));
	const hasGoal = $derived(!!draft.goal.trim());

	// Drafting a description and setting Smart folder up by example came with API 19.
	let boxApi = $state(0);
	$effect(() => {
		if (newProjectDialog.isOpen) void boxApiVersion().then((v) => (boxApi = v ?? 0));
	});
	const canSetUp = $derived(boxApi >= 19);

	// A goal turns both on. With only a name Smart folder is yours to turn on,
	// where your server can set it up. Smart folder off takes tracking with it,
	// as on the page.
	const smart = $derived(hasGoal ? (draft.smart ?? true) : canSetUp && draft.smart === true);
	const tracking = $derived(hasGoal && smart && (draft.tracking ?? true));

	let drafting = $state(false);
	/** Your server drafts the description from what the dialog has so far. It goes in the field, yours to edit. */
	async function draftDescription() {
		const name = draft.name.trim();
		if (!name || drafting) return;
		drafting = true;
		try {
			const { text } = await draftProjectDescription({ name, goal: draft.goal.trim() || null, main_subject_url: draft.links[0]?.url ?? null });
			// What you typed while it was drafting stays.
			if (!draft.description.trim()) draft.description = text;
		} catch (e) {
			toast.error("Your server couldn't draft a description", { description: e instanceof Error ? e.message : 'Write one yourself, or try again' });
		} finally {
			drafting = false;
		}
	}

	// The hint: a subject you already have under the name typed. It is asked
	// a moment after typing stops, and an answer for an older name is dropped.
	let match = $state<SubjectMatch | null>(null);
	/** The name whose hint you answered "Not now" to. */
	let passed = $state<string | null>(null);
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
	const hint = $derived(match && match.url !== passed && !draft.links.some((l) => l.url === match!.url) ? match : null);

	let saving = $state(false);
	let glyphOpen = $state(false);
	let nameEl = $state<HTMLInputElement | null>(null);

	// On each open, an empty draft takes the opener's thing; one with words
	// in it is kept. Only the opening is tracked, not the draft itself.
	$effect(() => {
		if (!newProjectDialog.isOpen) return;
		untrack(() => {
			if (!draft.name.trim() && !draft.goal.trim() && !draft.description.trim()) draft = blank(newProjectDialog.under);
		});
		requestAnimationFrame(() => nameEl?.focus());
	});

	/** The glyph as ProjectGlyph draws it, from the draft. */
	const glyph = $derived({ id: 'draft', name: draft.name, icon: draft.icon, accent_color: draft.color });

	// ── links ────────────────────────────────────────────────────────────
	const LINKABLE = /^\/(person|place|org|object)\//;
	let pickerPos = $state<{ x: number; y: number } | null>(null);
	function openPicker(e: MouseEvent) {
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		pickerPos = { x: box.left, y: box.bottom + 4 };
	}
	function addLink(link: Link) {
		pickerPos = null;
		if (!draft.links.some((l) => l.url === link.url)) draft.links = [...draft.links, link];
	}

	async function create() {
		const name = draft.name.trim();
		if (!name || saving) return;
		saving = true;
		try {
			const [main, ...rest] = draft.links;
			const made = await projectStore.create(name, {
				icon: draft.icon,
				accent_color: draft.color,
				main_subject_url: main?.url ?? null,
				goal: draft.goal.trim() || null,
				instructions: draft.description.trim() || null,
			});
			// The rest is the project's to keep once it exists: its other links
			// and a switch you turned off. One that fails says so; the project
			// is made either way.
			try {
				const patch: { is_adding_automatic?: boolean; is_tracking?: boolean } = {};
				if (hasGoal && !smart && made.is_adding_automatic) patch.is_adding_automatic = false;
				else if (hasGoal && !tracking && made.is_tracking) patch.is_tracking = false;
				if (Object.keys(patch).length > 0) await projectStore.update(made.id, patch);
				for (const link of rest) await addProjectItem(made.id, link.url);
			} catch (e) {
				console.error('[NewProjectDialog] finishing the new project failed:', e);
				toast.error(`Your server made "${name}" but couldn't save all of it`, { description: 'Check its links and switches on its page' });
			}
			// Smart folder on with only a name: its page sets it up by example.
			if (smart && !hasGoal) newProjectDialog.setUpSmartFolderFor = made.id;
			await newProjectDialog.onMade?.(made);
			const show = newProjectDialog.onOpen ?? ((route: string, label: string) => windowShellStore.openTabFromRoute(route, { label }));
			draft = blank(null);
			passed = null;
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

	/** Cancel and the close button: you meant to stop, so the next open starts empty. */
	function discard() {
		draft = blank(null);
		passed = null;
		newProjectDialog.close();
	}

	function onKeydown(e: KeyboardEvent) {
		if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
			e.preventDefault();
			void create();
		}
	}

	// What a tracked project counts until your server reads its goal: its
	// tasks, week by week. The dialog sets no end date, so that is the shape.
	const shape = tasksShape(0, null);
</script>

<Modal open={newProjectDialog.isOpen} onClose={() => newProjectDialog.close()} label="New project" width="2xl" bare veil>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="frame" onkeydown={onKeydown}>
		<div class="build">
			<div class="top">
				<span class="label">New project</span>
				<IconButton icon="mynaui:x" label="Close" onclick={discard} />
			</div>

			<div class="name-row">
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
				<input bind:this={nameEl} bind:value={draft.name} class="name" placeholder="Name the project" aria-label="Project name" />
			</div>

			{#if hint}
				<div class="hint">
					<span class="hint-words"><Icon icon={memberIcon(hint.url)} width="14" />You have {KIND_WORD[hint.kind]} called {hint.name}.</span>
					<button type="button" class="pill" onclick={() => addLink({ url: hint.url, name: hint.name })}>Link to it</button>
					<button type="button" class="pill quiet" onclick={() => (passed = hint.url)}>Not now</button>
				</div>
			{/if}

			<label class="field">
				<span class="field-label">Goal</span>
				<textarea bind:value={draft.goal} class="box" rows="1" placeholder="What do you want done?"></textarea>
			</label>
			<div class="field">
				<div class="field-head">
					<label class="field-label" for="new-project-description">Description</label>
					{#if drafting}
						<span class="field-note">Drafting</span>
					{:else if canSetUp && draft.name.trim() && !draft.description.trim()}
						<TextAction inline quiet onclick={() => void draftDescription()}>Draft one</TextAction>
					{/if}
				</div>
				<textarea id="new-project-description" bind:value={draft.description} class="box" rows="2" placeholder="What is this project for?" disabled={drafting}></textarea>
			</div>
			<div class="field">
				<span class="field-label">Links</span>
				<div class="links">
					{#each draft.links as link, i (link.url)}
						<span class="link" class:main={i === 0} data-tip={i === 0 ? 'Main link' : undefined}>
							<Icon icon={memberIcon(link.url)} width="12" />{link.name}
							<button type="button" class="unlink" aria-label={`Remove ${link.name}`} onclick={() => (draft.links = draft.links.filter((l) => l.url !== link.url))}>
								<Icon icon="mynaui:x" width="10" />
							</button>
						</span>
					{/each}
					<button type="button" class="add-link" aria-label="Add a link: a person, place, organization or object" onclick={openPicker}>
						<Icon icon="mynaui:plus" width="12" />
					</button>
				</div>
			</div>

			<div class="foot">
				<Button variant="ghost" onclick={discard}>Cancel</Button>
				<Button loading={saving} disabled={!draft.name.trim()} onclick={create}>Create project</Button>
			</div>
		</div>

		<div class="does">
			<section aria-label="Virtues Tracking">
				<div class="head">
					<h3 class:off={!tracking}>Virtues Tracking</h3>
					<Switch small checked={tracking} label="Virtues Tracking" disabled={!smart} onchange={(next) => (draft.tracking = next)} />
				</div>
				{#if !hasGoal}
					<p class="line">Needs a goal. It turns on when you add one.</p>
				{:else if !smart}
					<p class="line">Off. It needs Smart folder on.</p>
				{:else if !tracking}
					<p class="line">Off. Your server does not follow this goal.</p>
				{:else}
					<p class="line">{looksForText(shape)} With an end date, it sets them against an even pace.</p>
					<div class="eg-label">Example of your chart</div>
					<div class="eg"><ShapeChart {shape} example /></div>
				{/if}
			</section>

			<section aria-label="Smart folder">
				<div class="head">
					<h3 class:off={!smart}>Smart folder</h3>
					<span data-tip={hasGoal || canSetUp ? undefined : 'Smart folder needs a goal'}>
						<Switch small checked={smart} label="Smart folder" disabled={!hasGoal && !canSetUp} onchange={(next) => (draft.smart = next)} />
					</span>
				</div>
				{#if smart && hasGoal}
					<p class="line">
						Adds the records and conversations that fit the goal and the description, as they arrive. On the project's page you can have it look back for what
						you already have.
					</p>
				{:else if smart}
					<p class="line">When you create the project, your server shows what it would add. You correct it, and nothing is added until you start.</p>
				{:else}
					<p class="line">Off. Your server adds nothing to this project.</p>
				{/if}
			</section>
		</div>

		<!-- Inside the dialog, so it opens over the veil and its presses are the dialog's. -->
		{#if pickerPos}
			<RefPicker
				mode="single"
				position={pickerPos}
				placeholder="A person, place, organization or object…"
				excludeIds={draft.links.map((l) => l.url)}
				filter={(e) => LINKABLE.test(e.url)}
				onSelect={(e) => addLink({ url: e.url, name: e.name })}
				onClose={() => (pickerPos = null)}
			/>
		{/if}
	</div>
</Modal>


<style>
	.frame {
		display: flex;
		min-height: 520px;
	}
	.build {
		display: flex;
		flex-direction: column;
		flex: 0 0 520px;
		min-width: 0;
		padding: 20px 32px 24px;
	}
	.top {
		display: flex;
		align-items: center;
		justify-content: space-between;
		min-height: 32px;
		margin-right: -8px;
	}
	.label {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.name-row {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 12px;
	}
	.name-row :global(.popover-trigger) {
		display: inline-flex;
		flex: none;
	}
	.name {
		flex: 1 1 auto;
		min-width: 0;
		padding: 0;
		border: 0;
		background: transparent;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-heading);
		line-height: 32px;
		color: var(--color-foreground);
		outline: none;
	}
	.name::placeholder,
	.box::placeholder {
		color: var(--color-foreground-subtle);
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
	/* A subject you already have under this name, with the two answers. */
	.hint {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-top: 12px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.hint-words {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		min-width: 0;
		margin-right: 4px;
	}
	.pill {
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
	.field {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-top: 20px;
	}
	.field-label,
	.field-note {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.field-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		font-size: var(--text-small);
	}
	.box {
		width: 100%;
		min-height: 36px;
		max-height: 160px;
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
	.links {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.link {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 24px;
		padding: 0 4px 0 8px;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.link.main {
		color: var(--color-foreground);
	}
	.unlink {
		display: inline-grid;
		place-items: center;
		width: 16px;
		height: 16px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-subtle);
		cursor: pointer;
	}
	.unlink:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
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
	.foot {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 8px;
		margin-top: auto;
		padding-top: 24px;
	}

	/* What your server will do: the page's two titles, each with its switch. */
	.does {
		display: flex;
		flex-direction: column;
		gap: 32px;
		flex: 1 1 0;
		min-width: 0;
		padding: 24px 32px;
		border-left: 1px solid var(--color-border);
		background: var(--hover-bg);
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	h3 {
		margin: 0;
		font-family: var(--font-sans);
		font-size: var(--text-small);
		font-weight: 400;
		line-height: 20px;
		color: var(--color-foreground);
	}
	h3.off {
		color: var(--color-foreground-muted);
	}
	.line {
		margin: 8px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.eg-label {
		margin-top: 16px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
	}
	.eg {
		max-width: 268px;
		margin-top: 8px;
	}
	/* Narrow (a phone): the panes stack, what your server will do under the fields. */
	@media (max-width: 760px) {
		.frame {
			flex-direction: column;
			min-height: 0;
		}
		.build {
			flex-basis: auto;
			padding: 16px 20px 20px;
		}
		.does {
			padding: 20px;
			border-top: 1px solid var(--color-border);
			border-left: 0;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.glyph,
		.box {
			transition: none;
		}
	}
</style>
