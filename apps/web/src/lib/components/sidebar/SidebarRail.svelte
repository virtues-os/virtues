<script lang="ts">
	/**
	 * The hidden sidebar's icons: the doors, Create, Go to and your pins,
	 * standing on the window's background with no panel of their own. The
	 * first icon stands where the open sidebar's first door does, so the rail
	 * lines up with the page's header beside it. Search stays in that header.
	 * Each icon is the same one the open sidebar shows (`data-rail-key`), and
	 * moves between the two places as the sidebar opens and closes
	 * (lib/sidebar/railMove).
	 */
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { sidebarDoors, type DoorId } from '$lib/stores/sidebarDoors.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { pinIsAt, pinsStore } from '$lib/stores/pins.svelte';
	import { projectColor } from '$lib/sidebar/pin-colors';
	import { KEYED_PINS, openPin, pinIcon, pinTitle } from '$lib/pins/pinView';
	import { dndManager, PROJECT_DROP_ATTR } from '$lib/stores/dndManager.svelte';
	import { parseRef } from '$lib/utils/refRoutes';
	import { SKILLS_ROUTE } from '$lib/skills/routes';
	import ProjectGlyph from '$lib/components/ProjectGlyph.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import AtlasIcon, { ROW_GLYPH_PX, ROW_GLYPH_STROKE } from './AtlasIcon.svelte';
	import { showHiddenSidebarMenu } from '$lib/sidebar/hiddenMenu';
	import { VERBS, verbMenus } from '$lib/sidebar/verbMenus.svelte';
	import { isNewChat, isTemporaryRoute } from '$lib/components/chat/state/chatRoute';

	const DOORS: Record<DoorId, { route: string; label: string }> = {
		threads: { route: '/inbox', label: 'Inbox' },
		wiki: { route: '/wiki', label: 'Wiki' },
		skills: { route: SKILLS_ROUTE, label: 'Skills' },
	};

	const route = $derived(windowShellStore.main?.route?.split('?')[0] ?? null);
	/** The main view is a new chat, empty and not temporary. Create stands for it. */
	const onNewChat = $derived.by(() => {
		const r = windowShellStore.main?.route;
		return !!r && isNewChat(r) && !isTemporaryRoute(r);
	});
	const pins = $derived(pinsStore.pins);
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

	<!-- Create and Go to open their menu beside the icon, on hover and on a
	     press, as their rows do in the open sidebar. The menu names the icon,
	     so it has no tip. -->
	{#each VERBS as verb (verb.id)}
		<button
			type="button"
			class="rail-icon"
			class:active={verbMenus.shown === verb.id || (verb.id === 'create' && onNewChat)}
			aria-label={verb.label}
			aria-haspopup="menu"
			aria-expanded={verbMenus.shown === verb.id}
			onpointerenter={(e) => verbMenus.rest(e, verb.id)}
			onpointerleave={() => verbMenus.leave()}
			onclick={(e) => verbMenus.show(e.currentTarget, verb.id, false)}
		>
			<span class="rail-glyph" data-rail-key={`verb:${verb.id}`}><AtlasIcon name={verb.glyph} size={ROW_GLYPH_PX} stroke={ROW_GLYPH_STROKE} bare /></span>
		</button>
	{/each}

	{#if pins.length}
		<hr class="rail-rule" />
		{#each pins as pin, index (pin.id)}
			{@const title = pinTitle(pin)}
			{@const ref = parseRef(pin.url)}
			{@const project = ref?.kind === 'project' ? projectStore.byId(ref.id) : undefined}
			<!-- A pinned project takes a dragged tab here too, and its tip
			     carries the pin's shortcut, since the rail has no labels. -->
			<button
				type="button"
				class="rail-icon"
				class:active={pinIsAt(pin, route)}
				class:drop-target={!!project && dndManager.projectTarget === project.id}
				class:flashed={pinsStore.flashed === pin.url}
				{...project ? { [PROJECT_DROP_ATTR]: project.id } : {}}
				aria-label={title}
				data-tip={title}
				data-tip-key={index < KEYED_PINS ? `mod+${index + 1}` : undefined}
				data-tip-side="right"
				onclick={() => openPin(pin)}
			>
				{#if project}
					<span class="rail-glyph" data-rail-key={`pin:${pin.id}`} style={`color: ${projectColor(project)}`}><ProjectGlyph {project} size={14} inherit /></span>
				{:else}
					<span class="rail-glyph" data-rail-key={`pin:${pin.id}`}><Icon icon={pinIcon(pin)} width="16" style="color: inherit" /></span>
				{/if}
				{#if project?.has_unseen}
					<span class="rail-dot" role="img" aria-label="Something new"></span>
				{/if}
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
		position: relative;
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

	/* A pinned project with a tab held over it, as its row shows in the open sidebar. */
	.rail-icon.drop-target,
	.rail-icon.drop-target:hover {
		background: var(--drop-tint);
	}

	/* A pin something just happened to (`pinsStore.flashed`): the drop tint
	   once, as on its row. As long as the store's FLASH_MS. */
	.rail-icon.flashed {
		animation: pin-flash 900ms var(--ease-premium);
	}

	@keyframes pin-flash {
		0%,
		35% {
			background: var(--drop-tint);
		}
	}

	/* Your server filed something new into this pinned project. The accent,
	   as on its row's dot, at the icon's corner. */
	.rail-dot {
		position: absolute;
		top: 4px;
		right: 4px;
		width: 6px;
		height: 6px;
		border-radius: var(--radius-full);
		background: var(--color-primary);
		pointer-events: none;
	}

	@media (prefers-reduced-motion: reduce) {
		/* The tint still shows, and goes without a fade. */
		.rail-icon.flashed {
			animation-timing-function: step-end;
		}
	}

	.rail-rule {
		width: 16px;
		margin: 6px 0;
		border: 0;
		border-top: 1px solid var(--color-border);
	}
</style>
