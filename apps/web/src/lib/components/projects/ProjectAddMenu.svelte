<script lang="ts">
	/**
	 * What you can add to a project, in one menu: a new task, page or chat,
	 * files to upload, or a link or something you already have. The page bar
	 * opens it from Add (`ProjectHeader`), and the bar over the project's
	 * list opens it from New (`ProjectList`), so it is in reach where you are
	 * looking.
	 */
	import type { ProjectDetail } from '$lib/api/client';
	import Icon from '$lib/components/Icon.svelte';
	import MenuItem from '$lib/components/MenuItem.svelte';
	import { Popover } from '$lib/floating';
	import { newChatInProject } from '$lib/utils/projectActions';

	let {
		project,
		label = 'Add',
		onNewTask,
		onNewPage,
		onUpload,
		onPick,
	}: {
		project: ProjectDetail;
		/** The button's word. */
		label?: string;
		onNewTask: () => void;
		onNewPage: () => void;
		onUpload: () => void;
		/** Opens the picker for something you already have, or a link, where you pressed. */
		onPick: (e: MouseEvent) => void;
	} = $props();

	function choose(close: () => void, change: () => void) {
		close();
		change();
	}
</script>

<Popover placement="bottom-end" offset={4}>
	{#snippet trigger({ open, toggle }: { open: boolean; toggle: () => void })}
		<button type="button" class="tool" aria-haspopup="menu" aria-expanded={open} onclick={toggle}>
			<Icon icon="mynaui:plus" width="14" />{label}
		</button>
	{/snippet}
	{#snippet children({ close }: { close: () => void })}
		<div class="menu" role="menu" aria-label={label}>
			<MenuItem icon="mynaui:check-circle" label="Task" onclick={() => choose(close, onNewTask)} />
			<MenuItem icon="mynaui:file-text" label="Page" onclick={() => choose(close, onNewPage)} />
			<MenuItem icon="mynaui:message" label="Chat" onclick={() => choose(close, () => newChatInProject(project, { beside: true }))} />
			<div class="gap"></div>
			<MenuItem icon="mynaui:upload" label="Upload files…" onclick={() => choose(close, onUpload)} />
			<MenuItem
				icon="mynaui:link"
				label="A link, or something you have"
				onclick={(e: MouseEvent) => {
					close();
					onPick(e);
				}}
			/>
		</div>
	{/snippet}
</Popover>

<style>
	.tool {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 34px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.tool:hover,
	.tool[aria-expanded='true'] {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	.menu {
		display: flex;
		flex-direction: column;
		min-width: 240px;
		padding: 4px;
	}
	.gap {
		height: 4px;
	}
</style>
