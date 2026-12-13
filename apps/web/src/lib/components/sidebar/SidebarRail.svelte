<script lang="ts">
	/**
	 * The hidden sidebar's icons: the doors, Go to and your projects,
	 * standing on the window's background with no panel of their own. The
	 * first icon stands where the open sidebar's first door does, so the
	 * rail lines up with the page's header beside it. Search and New stay
	 * in that header, so the rail has no Create.
	 * Each icon is the same one the open sidebar shows (`data-rail-key`), and
	 * moves between the two places as the sidebar opens and closes
	 * (lib/sidebar/railMove).
	 */
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { sidebarDoors, type DoorId } from '$lib/stores/sidebarDoors.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { SIDEBAR_PROJECTS } from '$lib/sidebar/projects';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { openProject } from '$lib/utils/projectActions';
	import { SKILLS_ROUTE } from '$lib/skills/routes';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import AtlasIcon, { ROW_GLYPH_PX, ROW_GLYPH_STROKE } from './AtlasIcon.svelte';
	import { showHiddenSidebarMenu } from '$lib/sidebar/hiddenMenu';
	import { showSidebarMenu } from '$lib/utils/newActions';

	const DOORS: Record<DoorId, { route: string; label: string }> = {
		threads: { route: '/inbox', label: 'Inbox' },
		wiki: { route: '/wiki', label: 'Wiki' },
		skills: { route: SKILLS_ROUTE, label: 'Skills' },
	};

	const route = $derived(windowShellStore.main?.route?.split('?')[0] ?? null);
	const projects = $derived(projectStore.projects.filter((p) => !p.archived_at).slice(0, SIDEBAR_PROJECTS));
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<nav class="rail" aria-label="Sidebar" oncontextmenu={showHiddenSidebarMenu}>
	{#each sidebarDoors.visible as door (door.id)}
		{@const d = DOORS[door.id]}
		<button
			type="button"
			class="rail-icon"
			class:active={route === d.route}
			aria-label={door.label}
			data-tip={door.label}
			data-tip-side="right"
			onclick={() => windowShellStore.open(d.route, { label: d.label, focusExisting: true })}
		>
			<span class="rail-glyph" data-rail-key={`door:${door.id}`}><AtlasIcon name={door.glyph} size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare fillable /></span>
		</button>
	{/each}

	<button
		type="button"
		class="rail-icon"
		aria-label="Go to"
		aria-haspopup="menu"
		data-tip="Go to"
		data-tip-side="right"
		onclick={(e) => {
			const r = e.currentTarget.getBoundingClientRect();
			showSidebarMenu('go-to', { x: r.left, y: r.top, width: r.width, height: r.height }, { inbox: sidebarDoors.hidden.has('threads') });
		}}
	>
		<span class="rail-glyph" data-rail-key="verb:go-to"><AtlasIcon name="go-to" size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare /></span>
	</button>

	{#if projects.length}
		<hr class="rail-rule" />
		{#each projects as p (p.id)}
			<button
				type="button"
				class="rail-icon"
				class:active={route === `/project/${p.id}`}
				aria-label={p.name}
				data-tip={p.name}
				data-tip-side="right"
				style={`--project-color: ${projectColor(p)}`}
				onclick={() => openProject(p)}
			>
				<span class="rail-glyph rail-project" data-rail-key={`project:${p.id}`}><ProjectGlyph project={p} size={14} inherit /></span>
			</button>
		{/each}
	{/if}
</nav>

<style>
	.rail {
		user-select: none;
		-webkit-user-select: none;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 4px;
		/* The open column's first door stands here (UnifiedSidebar). */
		margin-top: calc(var(--window-air) + 1px + (var(--main-header-h) + var(--chrome-tab-h)) / 2 + 4px);
	}

	.rail-icon {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		border-radius: var(--radius-md);
		color: var(--sidebar-ink);
		background: transparent;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}

	.rail-icon:hover {
		color: var(--sidebar-ink-strong);
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	.rail-icon.active,
	.rail-icon:active {
		color: var(--sidebar-ink-strong);
		background: var(--active-bg);
	}

	.rail-icon:is(:hover, .active) :global(.glyph-solid) {
		opacity: 1;
	}

	.rail-icon:is(:hover, .active) :global(.glyph-outline) {
		opacity: 0;
	}

	.rail-glyph {
		display: grid;
	}

	.rail-project {
		color: var(--project-color);
	}

	.rail-rule {
		width: 16px;
		margin: 6px 0;
		border: 0;
		border-top: 1px solid var(--color-border);
	}
</style>
