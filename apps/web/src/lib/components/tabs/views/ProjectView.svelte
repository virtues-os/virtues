<script lang="ts">
	/**
	 * A project's tab: the project's page (`ProjectPage`) for the project the
	 * route names. The tab wears the project's name and mark.
	 */
	import type { Tab } from '$lib/tabs/types';
	import ProjectPage from '$lib/components/projects/ProjectPage.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { projectIcon } from '$lib/projects/icon.svelte';

	let { tab, active = false }: { tab: Tab; active?: boolean } = $props();

	const projectId = $derived(tab.route.match(/^\/project\/([^/?#]+)/)?.[1] ?? null);

	// The store's copy, so a rename or a new mark from anywhere reaches the
	// tab, whichever door opened it.
	const detail = $derived(projectId ? (projectStore.getCached(projectId) ?? null) : null);
	$effect(() => {
		if (!detail) return;
		const icon = projectIcon(detail);
		if (tab.label !== detail.name || tab.icon !== icon) {
			windowShellStore.updateTab(tab.id, { label: detail.name, icon });
		}
	});
</script>

<ProjectPage {projectId} {active} route={tab.route} />
