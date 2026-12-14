<script lang="ts">
	/**
	 * The phone's door bar: the places every server has, along the bottom of
	 * the screen where the thumb is.
	 *
	 * Chat and Pages come first. After them come the sidebar's doors (Inbox,
	 * Wiki and Skills) in the owner's order. A door hidden in the desktop
	 * sidebar is still here: there it is in the Go to menu, and the phone has
	 * no Go to, so the bar is the only way to the place.
	 * Each door is its icon alone, named for screen readers, so five fit on
	 * a small phone. The bar is a pill the composer's height, like the
	 * composer above it.
	 *
	 * The lit door is the place the open view belongs to, so a project or a
	 * task lights Inbox, a day lights Wiki and a skill lights Skills. Tapping a
	 * door opens that place's front, which is also the way back from anything
	 * inside it. Wiki opens on yesterday's page, and that page's Browse opens
	 * the Wiki's front.
	 *
	 * MobileShell places the bar and hides it while the keyboard is up.
	 */
	import AtlasIcon from "$lib/components/sidebar/AtlasIcon.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { sidebarDoors, type DoorId } from "$lib/stores/sidebarDoors.svelte";
	import { SKILLS_ROUTE } from "$lib/skills/routes";
	import { tapHaptic } from "$lib/utils/haptics";
	import { getLocalDateSlug } from "$lib/utils/dateUtils";

	interface Place {
		/** The route the door opens: the place's front, or for Wiki, a day. */
		route: string;
		/** Whether a view at this route belongs to the place. */
		holds: (route: string) => boolean;
	}

	const CHAT: Place = { route: "/chat", holds: (r) => r === "/" || /^\/chat(-history)?([/?]|$)/.test(r) };
	const PAGES: Place = { route: "/page", holds: (r) => /^\/page([/?]|$)/.test(r) };

	/** Where each of the sidebar's doors goes on the phone. */
	const PLACES: Record<DoorId, Place> = {
		threads: { route: "/inbox", holds: (r) => /^\/(inbox|projects?|insight|task)([/?]|$)/.test(r) },
		wiki: {
			// Yesterday's page, the newest day your server can have written:
			// it writes a day's page after the day ends. Read on each tap, so
			// the date is right after midnight.
			get route() {
				const d = new Date();
				d.setDate(d.getDate() - 1);
				return `/day/day_${getLocalDateSlug(d)}`;
			},
			holds: (r) => /^\/(wiki|day)([/?]|$)/.test(r),
		},
		// The Skills page, and a skill's own page at either of its addresses.
		skills: { route: SKILLS_ROUTE, holds: (r) => /^\/(skills?|site)([/?]|$)/.test(r) },
	};

	const route = $derived(windowShellStore.focusedTab?.route ?? "");

	const doors = $derived([
		{ key: "chat", label: "Chat", glyph: "chats", place: CHAT },
		{ key: "pages", label: "Pages", glyph: "pages", place: PAGES },
		...sidebarDoors.all.map((d) => ({ key: d.id, label: d.label, glyph: d.glyph, place: PLACES[d.id] })),
	]);

	function open(label: string, place: Place) {
		tapHaptic();
		windowShellStore.open(place.route, { label });
	}
</script>

<nav class="doors lq" aria-label="Places" style:--door-count={doors.length}>
	{#each doors as door (door.key)}
		{@const here = door.place.holds(route)}
		<button class="door" class:here aria-label={door.label} aria-current={here ? "page" : undefined} onclick={() => open(door.label, door.place)}>
			<AtlasIcon name={door.glyph} size={22} bare />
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
		height: 48px;
		padding: 4px;
		border-radius: var(--radius-full);
	}

	.door {
		display: flex;
		align-items: center;
		justify-content: center;
		min-width: 0;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-muted);
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
		transition:
			transform 0.32s cubic-bezier(0.34, 1.56, 0.64, 1),
			background-color 0.2s ease-out;
	}
	.door.here {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	.door:active {
		transform: scale(var(--press-scale));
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
