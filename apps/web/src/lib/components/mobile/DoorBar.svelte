<script lang="ts">
	/**
	 * The phone's door bar: the places every server has, along the bottom of
	 * the screen where the thumb is.
	 *
	 * Chat comes first. After it come Inbox, Tasks, Pages and Wiki. The
	 * desktop's sidebar has no Tasks or Pages door, so the bar keeps its own
	 * list; Inbox and Wiki leave it when the owner hid that door.
	 *
	 * The lit door is the place the open view belongs to, so a project lights
	 * Inbox, a task lights Tasks and a day lights Wiki. Tapping a door opens that
	 * place's front, which is also the way back from anything inside it.
	 * Wiki opens on yesterday's page, and that page's Browse opens the
	 * Wiki's front.
	 *
	 * MobileShell places the bar and hides it while the keyboard is up.
	 */
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { sidebarDoors, type DoorId } from "$lib/stores/sidebarDoors.svelte";
	import { tapHaptic } from "$lib/utils/haptics";
	import { getLocalDateSlug } from "$lib/utils/dateUtils";

	interface Place {
		/** The route the door opens: the place's front, or for Wiki, a day. */
		route: string;
		/** Whether a view at this route belongs to the place. */
		holds: (route: string) => boolean;
	}

	const CHAT: Place = { route: "/chat", holds: (r) => r === "/" || /^\/chat(-history)?([/?]|$)/.test(r) };

	/** The phone's places after Chat, in order. `door` is the desktop door that hides one. */
	const PLACES: { key: string; label: string; glyph: string; door?: DoorId; place: Place }[] = [
		{ key: "threads", label: "Inbox", glyph: "inbox", door: "threads", place: { route: "/inbox", holds: (r) => /^\/(inbox|projects?|insight)([/?]|$)/.test(r) } },
		{ key: "tasks", label: "Tasks", glyph: "tasks", place: { route: "/tasks", holds: (r) => /^\/tasks?([/?]|$)/.test(r) } },
		{ key: "pages", label: "Pages", glyph: "pages", place: { route: "/page", holds: (r) => /^\/page([/?]|$)/.test(r) } },
		{ key: "wiki", label: "Wiki", glyph: "wiki", door: "wiki", place: {
			// Yesterday's page, the newest day your server can have written:
			// it writes a day's page after the day ends. Read on each tap, so
			// the date is right after midnight.
			get route() {
				const d = new Date();
				d.setDate(d.getDate() - 1);
				return `/day/day_${getLocalDateSlug(d)}`;
			},
			holds: (r) => /^\/(wiki|day)([/?]|$)/.test(r),
		} },
	];

	const route = $derived(windowShellStore.activeTab?.route ?? "");

	const doors = $derived([
		{ key: "chat", label: "Chat", glyph: "chats", place: CHAT },
		...PLACES.filter((p) => !p.door || !sidebarDoors.hidden.has(p.door)),
	]);

	function open(label: string, place: Place) {
		tapHaptic();
		windowShellStore.openTabFromRoute(place.route, { label });
	}
</script>

<nav class="doors lq" aria-label="Places" style:--door-count={doors.length}>
	{#each doors as door (door.key)}
		{@const here = door.place.holds(route)}
		<button class="door" class:here aria-current={here ? "page" : undefined} onclick={() => open(door.label, door.place)}>
			<AtlasIcon name={door.glyph} size={20} bare />
			{door.label}
		</button>
	{/each}
</nav>

<style>
	.doors {
		position: absolute;
		left: 16px;
		right: 16px;
		/* Inside the home indicator's band on a phone that has one, 12px
		   from the edge on one that does not. MobileShell's dock inset
		   repeats this sum. */
		bottom: max(12px, calc(env(safe-area-inset-bottom) - 12px));
		/* Above everything the open view draws for itself, a page's
		   sticky bars included. The chat's composer box (z-index 10)
		   runs to the bottom edge to keep the bar's room, and under it
		   the doors took no taps. Menus, sheets and the phone's
		   full-screen pages (--z-page) still cover the bar. */
		z-index: calc(var(--z-sticky) + 1);
		display: grid;
		grid-template-columns: repeat(var(--door-count), minmax(0, 1fr));
		height: 52px;
		padding: 4px;
		border-radius: var(--radius-xl);
	}

	.door {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 2px;
		min-width: 0;
		border: 0;
		border-radius: var(--radius-lg);
		background: transparent;
		color: var(--color-foreground-muted);
		font: inherit;
		font-size: var(--text-caption);
		line-height: 16px;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
		transition:
			transform 0.32s cubic-bezier(0.34, 1.56, 0.64, 1),
			background-color 0.2s ease-out;
	}
	.door :global(svg) {
		color: var(--color-foreground);
	}
	.door.here {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	.door:active {
		transform: scale(0.94);
		transition-duration: 0.08s;
	}

	@media (prefers-reduced-motion: reduce) {
		.door,
		.door:active {
			transition: none;
			transform: none;
		}
	}
</style>
