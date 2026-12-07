<!--
	ComposerMentions: the `@` menu in the chat composer's tray. It is the
	page's `@` list (MentionList), with today's moments from the chat sky
	(`sky.ts`) as a first group, Today, when the query matches any.

	The field keeps the focus and what is typed after the `@` is the query,
	so the arrows, Enter, Tab and Escape are caught here before the editor
	sees them, as the page's menu catches them: Up and Down move the
	highlight, Enter or Tab adds the highlighted row, and Escape closes the
	menu and leaves the text as typed.

	The tray clips what overflows it, so no card shows beside a row here.

	Uses: GET /api/pages/search/refs (through lib/mentions/search.ts) and
	GET /api/sky/day (todaySky).
-->
<script lang="ts">
	import MentionList from "$lib/components/MentionList.svelte";
	import { onMount } from "svelte";
	import type { SkyMoment } from "$lib/api/client";
	import { menuKey } from "$lib/components/menuCommand";
	import type { MentionGroup, MentionRow } from "$lib/mentions/menu";
	import { inComposition } from "$lib/utils/ime";
	import { SKY_ICONS, momentMatches, span, todaySky } from "./sky";

	let {
		query,
		active = true,
		onSelect,
		onClose,
	}: {
		query: string;
		/** False while the tray folds it away: it no longer takes keys. */
		active?: boolean;
		onSelect: (row: MentionRow) => void;
		onClose: () => void;
	} = $props();

	/** How many of today's moments the Today group shows. */
	const TODAY_MAX = 4;

	const uid = $props.id();
	const LIST_ID = `${uid}-context`;

	let rootEl: HTMLDivElement | null = $state(null);
	let list: ReturnType<typeof MentionList> | null = $state(null);

	// A box without the sky has no moments, and the menu lists what search finds.
	let moments = $state<SkyMoment[]>([]);
	onMount(() => {
		todaySky()
			.then((day) => (moments = day.moments))
			.catch(() => (moments = []));
	});

	const today = $derived<MentionGroup>({
		id: "today",
		label: "Today",
		rows: moments
			.filter((m) => m.url && momentMatches(m, query))
			.slice(0, TODAY_MAX)
			.map((m) => ({
				key: `moment:${m.id}`,
				kind: "moment",
				name: m.label,
				label: m.label,
				url: m.url as string,
				icon: SKY_ICONS[m.kind],
				detail: span(m.start_hour, m.end_hour),
			})),
	});

	// Only while the field this menu belongs to has the keyboard.
	function onKeydown(e: KeyboardEvent) {
		if (!active || !list || inComposition(e)) return;
		const shell = rootEl?.closest(".chat-input-wrapper");
		if (!shell || !shell.contains(e.target as Node)) return;
		// Shift-Enter is a new line in the field, as it is without the menu.
		if (e.key === "Enter" && e.shiftKey) return;
		const action = menuKey(e.key, list.count());
		if (!action) return;
		e.preventDefault();
		e.stopPropagation();
		if (action === "close") onClose();
		else if (action === "next") list.move(1);
		else if (action === "previous") list.move(-1);
		else list.pick();
	}

	onMount(() => {
		document.addEventListener("keydown", onKeydown, true);
		return () => document.removeEventListener("keydown", onKeydown, true);
	});
</script>

<!-- A press inside the menu would otherwise take the focus from the field. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="composer-mentions" bind:this={rootEl} onmousedown={(e) => e.preventDefault()}>
	<MentionList
		bind:this={list}
		{query}
		id={LIST_ID}
		label="Add context"
		lead={today}
		dates={false}
		link={false}
		peeks={false}
		maxHeight="min(20rem, 40vh)"
		onPick={onSelect}
	/>
</div>

<style>
	.composer-mentions {
		width: 100%;
		min-width: 0;
	}
</style>
