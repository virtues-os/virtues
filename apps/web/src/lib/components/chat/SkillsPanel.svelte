<!--
	SkillsPanel.svelte

	The `/` menu in the chat composer's tray: the skills `/name` starts, in
	the order the Skills page lists them, without the ones turned off there.
	As with the `@` menu, the field keeps the focus and what is typed after
	the `/` filters the list, so Up, Down, Enter and Escape are caught here
	before the editor sees them. Below the list sit New skill (the skill that
	writes skills, `new-skill`) and Manage skills (the Skills page), and the
	arrows reach them last.
-->
<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import { onMount } from "svelte";
	import type { SkillSummary } from "$lib/api/client";
	import { skills } from "$lib/stores/skillMenu.svelte";
	import { SKILLS_ROUTE } from "$lib/skills/routes";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { inComposition } from "$lib/utils/ime";

	let {
		query,
		active = true,
		onSelect,
		onClose,
	}: {
		query: string;
		/** False while the tray folds it away: it no longer takes keys. */
		active?: boolean;
		onSelect: (skill: SkillSummary) => void;
		onClose: () => void;
	} = $props();

	const uid = $props.id();
	let panelEl: HTMLDivElement | null = $state(null);
	let listEl: HTMLDivElement | null = $state(null);
	let selected = $state(0);
	let atEnd = $state(true);

	const matches = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return skills.items;
		const starts = skills.items.filter((s) => s.name.startsWith(q));
		const rest = skills.items.filter(
			(s) => !s.name.startsWith(q) && (s.name.includes(q) || s.description.toLowerCase().includes(q)),
		);
		return [...starts, ...rest];
	});
	// The rows the arrows walk: the matches, then New skill, then Manage skills.
	const MANAGE = "manage" as const;
	type Row = SkillSummary | typeof MANAGE;
	const rows = $derived<Row[]>([...matches, ...(skills.create ? [skills.create] : []), MANAGE]);
	const manageAt = $derived(rows.length - 1);

	function choose(row: Row) {
		if (row !== MANAGE) {
			onSelect(row);
			return;
		}
		onClose();
		// On the Skills page, in a tab of its own beside the chat or in the
		// one already open, so the chat keeps its place and whatever is
		// typed in it.
		if (windowShellStore.findTab((t) => t.type === "skills")) windowShellStore.openTabFromRoute(SKILLS_ROUTE, { focusExisting: true });
		else windowShellStore.openTabFromRoute(SKILLS_ROUTE, { label: "Skills", forceNew: true, adjacent: true });
	}

	$effect(() => {
		void query;
		selected = 0;
		listEl?.scrollTo({ top: 0 });
		queueMicrotask(updateFade);
	});

	function updateFade() {
		if (!listEl) return;
		atEnd = listEl.scrollTop + listEl.clientHeight >= listEl.scrollHeight - 2;
	}

	function move(by: number) {
		if (rows.length === 0) return;
		selected = (selected + by + rows.length) % rows.length;
		panelEl
			?.querySelector(`#${CSS.escape(`${uid}-row-${selected}`)}`)
			?.scrollIntoView({ block: "nearest" });
	}

	function onKeydown(e: KeyboardEvent) {
		if (!active || inComposition(e)) return;
		const shell = panelEl?.closest(".chat-input-wrapper");
		if (!shell || !shell.contains(e.target as Node)) return;
		let handled = true;
		if (e.key === "ArrowDown") move(1);
		else if (e.key === "ArrowUp") move(-1);
		else if (e.key === "Escape") onClose();
		else if ((e.key === "Enter" || e.key === "Tab") && !e.shiftKey && rows[selected]) choose(rows[selected]);
		else handled = false;
		if (handled) {
			e.preventDefault();
			e.stopPropagation();
		}
	}

	onMount(() => {
		// Each opening rereads the list, so a skill saved a moment ago is here.
		void skills.load();
		document.addEventListener("keydown", onKeydown, true);
		return () => document.removeEventListener("keydown", onKeydown, true);
	});
</script>

<!-- A press inside the panel would otherwise take the focus from the field. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="skills-panel" bind:this={panelEl} onmousedown={(e) => e.preventDefault()}>
	<p class="panel-title" id="{uid}-title">Skills</p>
	<div
		class="skills-list"
		class:fade={!atEnd}
		bind:this={listEl}
		onscroll={updateFade}
		role="listbox"
		aria-labelledby="{uid}-title"
	>
		{#each matches as s, i (s.name)}
			<button
				type="button"
				id="{uid}-row-{i}"
				class="skill-row"
				class:selected={i === selected}
				role="option"
				aria-selected={i === selected}
				onmousemove={() => (selected = i)}
				onclick={() => onSelect(s)}
			>
				<span class="skill-tile"><Icon icon={s.icon ?? "mynaui:zap"} width="15" style="color: inherit" /></span>
				<span class="skill-name">{s.name}</span>
				<span class="skill-description">{s.description}</span>
			</button>
		{:else}
			<p class="skills-empty" role="status">
				{#if !skills.loaded}
					<!-- Nothing while the list is on its way. -->
				{:else if skills.failed}
					Your skills didn't load. Check that your server is reachable, then type / again.
				{:else if query}
					Nothing matches "{query}".
				{:else}
					You have nothing to start from chat yet.
				{/if}
			</p>
		{/each}
	</div>
	<div class="skill-foot">
		{#if skills.create}
			{@const i = matches.length}
			<button
				type="button"
				id="{uid}-row-{i}"
				class="skill-row create"
				class:selected={i === selected}
				onmousemove={() => (selected = i)}
				onclick={() => skills.create && onSelect(skills.create)}
			>
				<span class="skill-tile"><Icon icon="mynaui:plus" width="15" style="color: inherit" /></span>
				<span class="skill-name">New skill</span>
			</button>
		{/if}
		<button
			type="button"
			id="{uid}-row-{manageAt}"
			class="skill-row create manage"
			class:selected={manageAt === selected}
			onmousemove={() => (selected = manageAt)}
			onclick={() => choose(MANAGE)}
		>
			<span class="skill-name">Manage skills</span>
		</button>
	</div>
</div>

<style>
	.skills-panel {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		width: 100%;
		min-width: 0;
	}

	/* The panel's name, in the type of a group's name in the list. */
	.panel-title {
		margin: 0;
		padding: 0.125rem 0.5rem 0.25rem;
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
	}

	/* The same fixed height as the @ list, so the tray does not change size
	   as the query narrows it. */
	.skills-list {
		display: flex;
		flex-direction: column;
		height: 10.125rem;
		overflow-y: auto;
		overscroll-behavior: contain;
	}

	.skills-list.fade {
		mask-image: linear-gradient(to bottom, black calc(100% - 2.5rem), transparent);
	}

	.skill-row {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		flex-shrink: 0;
		width: 100%;
		min-height: 2.25rem;
		padding: 0.25rem 0.5rem 0.25rem 0.25rem;
		border-radius: var(--radius-md);
		text-align: left;
		cursor: pointer;
	}

	.skill-row.selected {
		background: var(--hover-bg);
	}

	.skill-tile {
		display: flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		width: 1.75rem;
		height: 1.75rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--color-surface);
		color: var(--color-foreground-muted);
	}

	.skill-name {
		flex-shrink: 0;
		font-size: 0.875rem;
		color: var(--color-foreground);
		white-space: nowrap;
	}

	.skill-description {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	.create .skill-name {
		color: var(--color-foreground-muted);
	}

	/* New skill and Manage skills share the row under the list. */
	.skill-foot {
		display: flex;
		align-items: center;
		gap: 0.125rem;
	}
	.skill-foot .create {
		flex: 1;
	}
	.skill-foot .manage {
		flex: 0 0 auto;
	}

	.skills-empty {
		margin: auto 0;
		padding: 0.75rem 0.5rem;
		text-align: center;
		font-size: 0.8125rem;
		color: var(--color-foreground-muted);
	}
</style>
