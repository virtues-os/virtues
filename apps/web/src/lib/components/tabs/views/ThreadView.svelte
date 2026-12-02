<script lang="ts">
	/**
	 * A thread's tab: the thread's page (`ThreadPage`) for the thread the
	 * route names. The tab wears the thread's name and mark.
	 */
	import type { Tab } from '$lib/tabs/types';
	import ThreadPage from '$lib/components/threads/ThreadPage.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { threadIcon } from '$lib/threads/icon.svelte';

	let { tab, active = false }: { tab: Tab; active?: boolean } = $props();

	const threadId = $derived(tab.route.match(/^\/project\/([^/?#]+)/)?.[1] ?? null);

	// The store's copy, so a rename or a new mark from anywhere reaches the
	// tab, whichever door opened it.
	const detail = $derived(threadId ? (projectStore.getCached(threadId) ?? null) : null);
	$effect(() => {
		if (!detail) return;
		const icon = threadIcon(detail);
		if (tab.label !== detail.name || tab.icon !== icon) {
			windowShellStore.updateTab(tab.id, { label: detail.name, icon });
		}
	});
</script>

<ThreadPage {threadId} {active} route={tab.route} />
