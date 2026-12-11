<script lang="ts">
	/**
	 * A project beside the Inbox's list: the project's own page (`ProjectPage`).
	 * Its header also steps to the project before or after it and opens the
	 * project in a tab of its own. A task chosen in the page goes to the Inbox
	 * (`onTask`), which shows it in this same column when it lists it.
	 */
	import type { ProjectSummary, Task } from '$lib/api/client';
	import { Button, IconButton } from '$lib';
	import ProjectPage from '$lib/components/projects/ProjectPage.svelte';

	let {
		project,
		onOpen,
		onStep,
		onTask,
	}: {
		project: ProjectSummary;
		onOpen: () => void;
		onStep: (by: number) => void;
		/** True when the Inbox took the task and shows it. */
		onTask?: (task: Task) => boolean;
	} = $props();
</script>

<div class="preview">
	<ProjectPage projectId={project.id} embedded onPickTask={onTask}>
		{#snippet headerExtra()}
			<IconButton icon="mynaui:chevron-up" label="Previous project" onclick={() => onStep(-1)} />
			<IconButton icon="mynaui:chevron-down" label="Next project" onclick={() => onStep(1)} />
			<Button variant="secondary" onclick={onOpen}>Open</Button>
		{/snippet}
	</ProjectPage>
</div>

<style>
	/* The Inbox's column can be wider than a page reads well at, so the
	   project keeps the width its own tab gives it. */
	.preview {
		align-self: stretch;
		min-width: 0;
		max-width: var(--page-medium);
	}
</style>
