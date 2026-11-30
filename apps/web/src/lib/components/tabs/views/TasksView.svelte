<script lang="ts">
	/**
	 * Tasks: every open task of yours, in List, Table, Calendar or Map. It is
	 * the split page the Inbox draws, with your tasks alone (`home="tasks"`).
	 * A task also shows in the Inbox on its day; this is where it lives.
	 */
	import type { Tab } from '$lib/tabs/types';
	import InboxView from './InboxView.svelte';

	let { tab, active = false }: { tab: Tab; active?: boolean } = $props();
</script>

<InboxView {tab} {active} home="tasks" />
