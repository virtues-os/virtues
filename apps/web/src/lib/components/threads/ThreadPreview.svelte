<script lang="ts">
	/**
	 * A thread beside the Inbox's list: the thread's own page (`ThreadPage`),
	 * under a small bar that steps to the thread before or after it and opens
	 * it in a tab of its own. A task chosen in the page goes to the Inbox
	 * (`onTask`), which shows it in this same column when it lists it.
	 */
	import type { ProjectSummary, Task } from '$lib/api/client';
	import { Button, IconButton } from '$lib';
	import ThreadPage from '$lib/components/threads/ThreadPage.svelte';

	let {
		thread,
		onOpen,
		onStep,
		onTask,
	}: {
		thread: ProjectSummary;
		onOpen: () => void;
		onStep: (by: number) => void;
		/** True when the Inbox took the task and shows it. */
		onTask?: (task: Task) => boolean;
	} = $props();
</script>

<div class="preview">
	<div class="bar">
		<IconButton icon="mynaui:chevron-up" label="Previous thread" onclick={() => onStep(-1)} />
		<IconButton icon="mynaui:chevron-down" label="Next thread" onclick={() => onStep(1)} />
		<Button variant="secondary" onclick={onOpen}>Open</Button>
	</div>
	<ThreadPage threadId={thread.id} embedded onPickTask={onTask} />
</div>

<style>
	/* The Inbox's column can be wider than a page reads well at, so the
	   thread keeps the width its own tab gives it. */
	.preview {
		align-self: stretch;
		min-width: 0;
		max-width: var(--page-medium);
	}
	.bar {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 4px;
		margin-bottom: 12px;
	}
</style>
