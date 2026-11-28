<script lang="ts">
	/**
	 * A thread beside the Inbox's list: the thread's own page (`ThreadPage`),
	 * under a small bar that steps to the thread before or after it and opens
	 * it in a tab of its own.
	 */
	import type { ProjectSummary } from '$lib/api/client';
	import { Button, IconButton } from '$lib';
	import ThreadPage from '$lib/components/threads/ThreadPage.svelte';

	let {
		thread,
		onOpen,
		onStep,
	}: {
		thread: ProjectSummary;
		onOpen: () => void;
		onStep: (by: number) => void;
	} = $props();
</script>

<div class="preview">
	<div class="bar">
		<IconButton icon="mynaui:chevron-up" label="Previous thread" onclick={() => onStep(-1)} />
		<IconButton icon="mynaui:chevron-down" label="Next thread" onclick={() => onStep(1)} />
		<Button variant="secondary" onclick={onOpen}>Open</Button>
	</div>
	<ThreadPage threadId={thread.id} embedded />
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
