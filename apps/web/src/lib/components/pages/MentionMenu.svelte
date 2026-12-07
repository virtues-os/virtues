<!--
	MentionMenu: the `@` menu in a page.

	The page keeps the focus: what is typed after the `@` is the query, read
	by the editor's trigger plugin and handed in here, and the arrows, Enter,
	Tab and Escape are caught before the editor sees them (as SlashMenu
	does). The list itself, with its groups, its sliding highlight and the
	card beside the highlighted row, is MentionList, which the chat composer
	and RefPicker draw too. Here it floats at the caret and offers the days
	the query names.

	The rest of the highlighted name is drawn faintly after the caret
	(`onHint`), and Tab or Enter writes it. A pick goes into the page at
	once, and the row blinks once as the menu fades out, so a key typed
	right after Enter is never held back.
-->
<script lang="ts">
	import MentionList from "$lib/components/MentionList.svelte";
	import { onMount } from "svelte";
	import { FloatingContent, useClickOutside, type VirtualAnchor } from "$lib/floating";
	import { focusOwner, pointFocusAt } from "$lib/components/contextMenu/activeDescendant";
	import { menuKey } from "$lib/components/menuCommand";
	import { inComposition } from "$lib/utils/ime";
	import { completionFor, type MentionRow } from "$lib/mentions/menu";

	interface Props {
		/** What is typed after the `@`. */
		query: string;
		/** Where the `@` is on screen: its left edge and the bottom of its line. */
		position: { x: number; y: number };
		/** Routes the page already mentions: they come first in their group. */
		inPage?: Set<string>;
		/** The page being written, left out of the menu. */
		self?: string;
		/** Whether the card beside the highlighted row may show: not with the veil on, or on a narrow screen. */
		peeks?: boolean;
		onSelect: (row: MentionRow) => void;
		onClose: () => void;
		/** The rest of the highlighted name, for the page to draw after the caret; empty for none. */
		onHint?: (text: string) => void;
	}

	let { query, position, inPage, self, peeks = true, onSelect, onClose, onHint }: Props = $props();

	/** The panel's padding plus a row's: the glyphs line up under the `@`. */
	const GLYPH_INSET = 12;

	const uid = $props.id();
	const LIST_ID = `${uid}-mentions`;

	let menuEl: HTMLDivElement | null = $state(null);
	let list: ReturnType<typeof MentionList> | null = $state(null);

	const anchor = $derived<VirtualAnchor>({ x: position.x - GLYPH_INSET, y: position.y, width: 0, height: 0 });

	useClickOutside(
		() => [menuEl],
		() => onClose(),
		() => true,
	);

	/**
	 * The menu has handed back a pick or closed. It may still be on screen
	 * while it fades out, and from then on it leaves the keys to the page.
	 */
	let done = false;

	function pick(row: MentionRow) {
		if (done) return;
		done = true;
		onSelect(row);
	}

	function onKeydown(e: KeyboardEvent) {
		if (done || !list || inComposition(e)) return;
		const action = menuKey(e.key, list.count());
		if (!action) return;
		e.preventDefault();
		e.stopPropagation();
		if (action === "close") {
			done = true;
			onClose();
		} else if (action === "next") list.move(1);
		else if (action === "previous") list.move(-1);
		else list.pick();
	}

	// The editor keeps the focus: it points at the list and at the row the
	// arrows reach, so a screen reader reads it.
	const owner = focusOwner();
	const pointed = owner ? pointFocusAt(owner, LIST_ID) : null;

	function highlighted(row: MentionRow | undefined, optionId: string | null) {
		onHint?.(completionFor(row, query));
		pointed?.highlight(optionId);
	}

	onMount(() => {
		document.addEventListener("keydown", onKeydown, true);
		return () => {
			document.removeEventListener("keydown", onKeydown, true);
			pointed?.release();
		};
	});
</script>

<FloatingContent {anchor} options={{ placement: "bottom-start", offset: 8, flip: true, shift: true, padding: 8 }} class="mention-menu-container">
	<!-- A press inside the menu would otherwise take the focus from the page. -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div bind:this={menuEl} class="mention-menu" onmousedown={(e) => e.preventDefault()}>
		<MentionList bind:this={list} {query} id={LIST_ID} label="Mention" {inPage} {self} {peeks} onPick={pick} onHighlight={highlighted} />
	</div>
</FloatingContent>

<style>
	:global(.mention-menu-container) {
		--z-floating: calc(var(--z-overlay) + 1);
		padding: 0;
		background: transparent;
		border: none;
		box-shadow: none;
	}

	.mention-menu {
		position: relative;
		width: 344px;
		max-width: calc(100vw - 16px);
		box-sizing: border-box;
		padding: 4px;
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		box-shadow: var(--shadow-float);
	}
</style>
