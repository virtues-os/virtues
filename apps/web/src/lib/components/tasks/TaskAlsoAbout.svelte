<script lang="ts">
	/**
	 * A task's links, which are what else it is about: each opens what it
	 * names and has a way to remove it, and Add, which searches projects and subjects. The task's home is
	 * not offered, because it is already there.
	 */
	import type { Task, TaskLink, TaskPatch } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import RefPicker from '$lib/components/RefPicker.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { homeOf, linkFromUrl, sameLink, subjectIcon, subjectName, subjectUrl } from '$lib/tasks/homes';

	let {
		task,
		onSave,
		readonly = false,
		plain = false,
	}: {
		task: Task;
		onSave: (patch: TaskPatch) => void;
		readonly?: boolean;
		/** Full-size ink, for a column of properties. */
		plain?: boolean;
	} = $props();

	let searchAt = $state<{ x: number; y: number } | null>(null);
	let addEl = $state<HTMLButtonElement | null>(null);

	/** The search opens under Add, so the keyboard gets it in the right place too. */
	function search() {
		const r = addEl?.getBoundingClientRect();
		searchAt = { x: r?.left ?? 0, y: (r?.bottom ?? 0) + 4 };
	}
	const links = $derived(task.also_about ?? []);

	function save(next: TaskLink[]) {
		onSave({ also_about: next });
	}

	function found(entity: { url: string }) {
		searchAt = null;
		const link = linkFromUrl(entity.url);
		if (!link || links.some((l) => sameLink(l, link)) || sameLink(link, homeOf(task))) return;
		save([...links, link]);
	}
</script>

<span class="also" class:plain>
	{#each links as link (link.kind + link.id)}
		<span class="chip">
			<button
				type="button"
				class="fact"
				onclick={() => windowShellStore.openTabFromRoute(subjectUrl(link), { focusExisting: true })}
			>
				<Icon icon={subjectIcon(link.kind)} width="12" />
				{subjectName(link)}
			</button>
			{#if !readonly}
				<button
					type="button"
					class="remove"
					aria-label={`Remove the link to ${subjectName(link)}`}
					onclick={() => save(links.filter((l) => !sameLink(l, link)))}
				>
					<Icon icon="mynaui:x" width="12" />
				</button>
			{/if}
		</span>
	{/each}
	{#if !readonly}
		<button type="button" class="fact add" aria-label={plain && links.length === 0 ? undefined : "Add a link"} bind:this={addEl} onclick={search}>
			{#if !plain}Add{:else if links.length === 0}None{:else}<Icon icon="mynaui:plus" width="14" />{/if}
		</button>
	{:else if links.length === 0}
		<span class="none">{plain ? 'None' : 'Nothing else'}</span>
	{/if}
</span>

{#if searchAt}
	<RefPicker
		mode="single"
		position={searchAt}
		placeholder="Find a project, person, place, organization or object…"
		excludeIds={[...links.map(subjectUrl), ...(homeOf(task) ? [subjectUrl(homeOf(task)!)] : [])]}
		filter={(e) => !!linkFromUrl(e.url)}
		onSelect={found}
		onClose={() => (searchAt = null)}
	/>
{/if}

<style>
	.also {
		display: inline-flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 12px;
	}
	.chip {
		display: inline-flex;
		align-items: center;
	}
	.fact {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 0 4px;
		margin: 0 -4px;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font: inherit;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}
	.fact:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.remove {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 20px;
		height: 20px;
		margin-left: 4px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.remove:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	.plain .fact {
		font-size: var(--text-body);
		color: var(--color-foreground);
	}
	/* It lines up with the other rows' values, which sit 8px in from the
	   edge this row hangs over. */
	.plain .none {
		padding: 0 8px;
		font-size: var(--text-body);
		color: var(--color-foreground-muted);
	}
	/* In a column of properties each link is a chip, like the project above
	   it, and the way to add one reads as a value not yet set. */
	.plain {
		gap: 4px 8px;
		margin-left: -8px;
	}
	.plain .chip {
		min-height: 28px;
		padding: 0 4px 0 8px;
		border-radius: var(--radius-md);
	}
	.plain .chip:hover {
		background: var(--hover-bg);
	}
	.plain .chip .fact {
		margin: 0;
		padding: 0;
	}
	.plain .chip .fact:hover {
		background: none;
	}
	.plain .remove {
		margin-left: 0;
	}
	.plain .add {
		min-height: 28px;
		margin: 0;
		padding: 0 8px;
		border-radius: var(--radius-md);
		color: var(--color-foreground-muted);
	}
	.none {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	@media (prefers-reduced-motion: reduce) {
		.fact {
			transition: none;
		}
	}
</style>
