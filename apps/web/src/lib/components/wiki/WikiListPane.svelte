<!--
	WikiListPane: the list beside a wiki page, as a mail app keeps its list
	beside the message. Its head names where you are (Wiki › Days) and holds
	what the list does: go to a date (⌘G), search (⌘F), and hide the list
	(⌘⇧D). WikiDetailView places it and keeps its width.
-->
<script lang="ts">
	import { tick } from "svelte";
	import Icon from "$lib/components/Icon.svelte";
	import IconButton from "$lib/components/IconButton.svelte";
	import DayDatePicker from "./DayDatePicker.svelte";
	import DaysList from "./DaysList.svelte";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { getLocalDateSlug, parseDateSlug } from "$lib/utils/dateUtils";

	interface Props {
		/** The open day, `YYYY-MM-DD`, when the page beside the list is a day. */
		current: string | null;
		onOpenDay: (date: string) => void;
		onHide: () => void;
	}

	let { current, onOpenDay, onHide }: Props = $props();

	const today = getLocalDateSlug();
	let calendarOpen = $state(false);
	let searching = $state(false);
	let query = $state("");
	let field = $state<HTMLInputElement | null>(null);
	let list = $state<ReturnType<typeof DaysList> | null>(null);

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

	function open(date: string) {
		onOpenDay(date);
	}
</script>

<nav class="pane" aria-label="Your days">
	<div class="head">
		{#if searching}
			<label class="field">
				<Icon icon="mynaui:search" width="15" />
				<input
					bind:this={field}
					bind:value={query}
					type="text"
					placeholder="Search your days, or type a date"
					aria-label="Search your days"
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
			<IconButton icon="mynaui:sidebar" label="Hide your days" shortcut={shortcuts.hint("mod+shift+d")} onclick={onHide} />
			<span class="crumbs">
				<button type="button" class="crumb" onclick={() => windowShellStore.open("/wiki", { label: "Wiki" })}>Wiki</button>
				<Icon icon="mynaui:chevron-right" width="12" />
				<span class="crumb here" aria-current="location">Days</span>
			</span>
			<span class="acts">
				<DayDatePicker
					pageDate={parseDateSlug(current ?? today)}
					currentDateSlug={current ?? ""}
					todaySlug={today}
					onNavigateDay={(d) => open(getLocalDateSlug(d))}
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
				<IconButton icon="mynaui:search" label="Search your days" shortcut={shortcuts.hint("mod+f")} onclick={() => void startSearch()} />
			</span>
		{/if}
	</div>
	<DaysList bind:this={list} {current} query={searching ? query : ""} onOpen={open} />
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
