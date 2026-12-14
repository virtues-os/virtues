<!--
	WikiListPane: the list beside a wiki page, as a mail app keeps its list
	beside the message: your days, people, places, organizations or objects.
	Its head names where you are (Wiki › Days), and the last name is a menu of
	the other lists. It holds what the list does: go to a date (⌘G, days
	only), search (⌘F), and hide the list (⌘⇧D). WikiDetailView places it,
	keeps its width, and says which list to show.
-->
<script lang="ts">
	import { tick } from "svelte";
	import Icon from "$lib/components/Icon.svelte";
	import IconButton from "$lib/components/IconButton.svelte";
	import DayDatePicker from "./DayDatePicker.svelte";
	import DaysList from "./DaysList.svelte";
	import SubjectsList from "./SubjectsList.svelte";
	import MenuItem from "$lib/components/MenuItem.svelte";
	import { Popover } from "$lib/floating";
	import { glide, MENU_GLIDE } from "$lib/actions/glide";
	import { LIST_KINDS, kindLabel, type ListKind } from "$lib/wiki/subjectsList";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { getLocalDateSlug, parseDateSlug } from "$lib/utils/dateUtils";

	interface Props {
		/** Which list it shows. */
		kind: ListKind;
		/** The row whose page is beside the list: a day's `YYYY-MM-DD`, or a subject's id. */
		current: string | null;
		onKind: (kind: ListKind) => void;
		/** `step` is a move with the arrow keys. */
		onOpenDay: (date: string, step?: boolean) => void;
		onOpenSubject: (id: string, step?: boolean) => void;
		onHide: () => void;
	}

	let { kind, current, onKind, onOpenDay, onOpenSubject, onHide }: Props = $props();

	const search = $derived(LIST_KINDS.find((k) => k.kind === kind)?.search ?? "Search");
	let kindsOpen = $state(false);

	const today = getLocalDateSlug();
	let calendarOpen = $state(false);
	let searching = $state(false);
	let query = $state("");
	let field = $state<HTMLInputElement | null>(null);
	let list = $state<ReturnType<typeof DaysList> | ReturnType<typeof SubjectsList> | null>(null);

	/** ⌘G: the month opens under the calendar button. */
	export function openCalendar() {
		closeSearch();
		calendarOpen = true;
	}

	/** ⌘F: the head becomes a search field. */
	export async function startSearch() {
		calendarOpen = false;
		searching = true;
		await tick();
		field?.focus();
		field?.select();
	}

	function closeSearch() {
		searching = false;
		query = "";
	}

	function choose(k: ListKind) {
		kindsOpen = false;
		if (k === kind) return;
		closeSearch();
		onKind(k);
	}
</script>

<nav class="pane" aria-label={kind === "day" ? "Your days" : kindLabel(kind)}>
	<div class="head">
		{#if searching}
			<label class="field">
				<Icon icon="mynaui:search" width="15" />
				<input
					bind:this={field}
					bind:value={query}
					type="text"
					placeholder={search}
					aria-label={search}
					spellcheck="false"
					autocomplete="off"
					onkeydown={(e) => {
						if (e.key === "Escape") {
							e.preventDefault();
							closeSearch();
						} else if (e.key === "Enter") {
							e.preventDefault();
							list?.submit();
						}
					}}
				/>
				<IconButton icon="mynaui:x" label="Close the search" size="nested" onclick={closeSearch} />
			</label>
		{:else}
			<IconButton icon="mynaui:sidebar" label="Hide the list" shortcut={shortcuts.hint("mod+shift+d")} onclick={onHide} />
			<span class="crumbs">
				<button type="button" class="crumb" onclick={() => windowShellStore.open("/wiki", { label: "Wiki" })}>Wiki</button>
				<Icon icon="mynaui:chevron-right" width="12" />
				<Popover bind:open={kindsOpen} placement="bottom-start" offset={4}>
					{#snippet trigger()}
						<button
							type="button"
							class="crumb here kinds"
							aria-haspopup="menu"
							aria-expanded={kindsOpen}
							onclick={() => (kindsOpen = !kindsOpen)}
						>
							{kindLabel(kind)}
							<Icon icon="mynaui:chevron-down" width="12" />
						</button>
					{/snippet}
					{#snippet children()}
						<div class="menu" role="menu" aria-label="Lists" use:glide={MENU_GLIDE}>
							{#each LIST_KINDS as k (k.kind)}
								<MenuItem role="menuitemradio" label={k.label} checked={k.kind === kind} onclick={() => choose(k.kind)} />
							{/each}
						</div>
					{/snippet}
				</Popover>
			</span>
			<span class="acts">
				{#if kind === "day"}
					<DayDatePicker
						pageDate={parseDateSlug(current ?? today)}
						currentDateSlug={current ?? ""}
						todaySlug={today}
						onNavigateDay={(d) => onOpenDay(getLocalDateSlug(d))}
						bind:open={calendarOpen}
						placement="bottom-end"
					>
						{#snippet button({ toggle, open: shown })}
							<IconButton
								icon="mynaui:calendar"
								label="Go to a date"
								shortcut={shortcuts.hint("mod+g")}
								pressed={shown}
								haspopup="dialog"
								onclick={toggle}
							/>
						{/snippet}
					</DayDatePicker>
				{/if}
				<IconButton icon="mynaui:search" label={search} shortcut={shortcuts.hint("mod+f")} onclick={() => void startSearch()} />
			</span>
		{/if}
	</div>
	{#if kind === "day"}
		<DaysList bind:this={list} {current} query={searching ? query : ""} onOpen={onOpenDay} />
	{:else}
		{#key kind}
			<SubjectsList bind:this={list} {kind} {current} query={searching ? query : ""} onOpen={onOpenSubject} />
		{/key}
	{/if}
</nav>

<style>
	.pane {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-width: 0;
	}

	.head {
		display: flex;
		align-items: center;
		gap: 4px;
		height: 44px;
		flex: none;
		padding: 0 8px;
	}

	.crumbs {
		display: flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		margin-left: 4px;
		font-size: var(--text-label);
		color: var(--color-foreground-subtle);
	}
	.crumb {
		padding: 4px 6px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}
	button.crumb {
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	button.crumb:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.crumb.here {
		color: var(--color-foreground);
	}
	.kinds {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		color: var(--color-foreground);
	}
	.kinds :global(svg) {
		color: var(--color-foreground-subtle);
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 180px;
		padding: 4px;
		outline: none;
	}

	.acts {
		display: flex;
		align-items: center;
		gap: 4px;
		margin-left: auto;
	}

	.field {
		display: flex;
		align-items: center;
		gap: 8px;
		flex: 1;
		min-width: 0;
		height: 32px;
		padding: 0 4px 0 8px;
		border-radius: var(--radius-md);
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
	}
	.field input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: none;
		background: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.field input::placeholder {
		color: var(--color-foreground-subtle);
	}
</style>
