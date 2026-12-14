<script lang="ts">
	/**
	 * One task's page: the task whole (TaskDetail) in the page frame. The tab
	 * wears the task's title, and the path names its project: Projects / Its
	 * project / The task. The line above the title opens it as a menu, and
	 * Recents reads the project from it.
	 */
	import type { Tab } from '$lib/tabs/types';
	import type { Task } from '$lib/api/client';
	import type { CrumbPath } from '$lib/tabs/crumbs';
	import TaskDetail from '$lib/components/tasks/TaskDetail.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { usePageCrumbs } from '$lib/stores/paneActions.svelte';
	import { usePageWidth } from '$lib/stores/pageWidth.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { projectCrumb, projectsCrumb } from '$lib/tabs/crumbs';

	let { tab }: { tab: Tab; active?: boolean } = $props();

	// The medium width, as a project's page has; the page bar can change it.
	const width = usePageWidth(() => 'medium');

	const taskId = $derived(tab.route.match(/^\/task\/([^/?#]+)/)?.[1] ?? null);
	let task = $state<Task | null>(null);

	$effect(() => {
		if (task && tab.label !== task.title) windowShellStore.updateTab(tab.id, { label: task.title });
	});

	const crumbProject = $derived(
		task?.project_id ? [...projectStore.projects, ...projectStore.archived].find((p) => p.id === task?.project_id) : undefined,
	);
	const path = $derived<CrumbPath | null>(
		task
			? {
					glyph: 'projects',
					crumbs: [
						projectsCrumb(),
						...(crumbProject ? [projectCrumb(crumbProject.id, crumbProject.name || 'Untitled project')] : []),
						{ label: task.title },
					],
				}
			: null,
	);
	usePageCrumbs(() => path);
</script>

<div class="task-page" style:--task-page-width={`calc(${width.css} + 96px)`}>
	<TaskDetail {taskId} page={path} bind:current={task} />
</div>

<style>
	.task-page {
		width: 100%;
		height: 100%;
		overflow-y: auto;
	}
</style>
