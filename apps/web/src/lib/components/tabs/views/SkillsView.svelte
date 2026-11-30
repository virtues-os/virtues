<script lang="ts">
	/**
	 * The Sites door: everything you set up, as cards that each show a preview
	 * of the site, or as a list. The ones that need you come first.
	 *
	 * A card or row opens the site: its view when it has one, and otherwise
	 * the page that says how it runs. A site with a conversation carries a
	 * chat button in the list, which opens it beside the door.
	 *
	 * Built-in applets, with their days and runs, are in Settings
	 * (`settings/AppletsPage.svelte`).
	 */
	import type { Tab } from '$lib/tabs/types';
	import { Page } from '$lib';
	import Icon from '$lib/components/Icon.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import AtlasIcon from '$lib/components/sidebar/AtlasIcon.svelte';
	import ListRow from '$lib/components/datagrid/ListRow.svelte';
	import UniversalDataGrid, { type Column } from '$lib/components/datagrid/UniversalDataGrid.svelte';
	import NewSkillSheet from '$lib/components/skills/NewSkillSheet.svelte';
	import SiteCard from '$lib/components/skills/SiteCard.svelte';
	import { isPlainSite, pageOf } from '$lib/skills/kind';
	import { runSkill, type Skill } from '$lib/api/client';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { skillsStore } from '$lib/stores/skills.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { skillGlyph, describeTriggers } from '$lib/skills/palette';
	import { actionOf, canRun, needsYou, problemOf, type SkillAction } from '$lib/skills/standing';
	import { formatRelativeTimestamp } from '$lib/utils/dateUtils';

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	let newSheetOpen = $state(false);
	let retrying = $state<string | null>(null);
	let err = $state<string | null>(null);

	$effect(() => {
		void skillsStore.load();
	});

	// Yours, the ones that need you first, then the ones that are on. A site
	// that only shows something has nothing to turn off, so it counts as on.
	// A built-in applet that needs you marks Settings instead.
	const skills = $derived(
		[...skillsStore.sites].sort(
			(a, b) =>
				Number(needsYou(b)) - Number(needsYou(a)) ||
				Number(isOff(a)) - Number(isOff(b)) ||
				a.name.localeCompare(b.name)
		)
	);

	// The first place in the grid makes a new one. A site is made by asking in
	// a chat, so this opens the sheet that starts that chat. It sits with the
	// sites, where the next one will appear, and not in the tab's toolbar.
	const NEW = 'new';
	const newSite = { id: NEW, name: 'New site', description: 'Ask for one in a chat', enabled: true, config: {}, triggers: [] } as unknown as Skill;
	const items = $derived(skillsStore.loaded ? [newSite, ...skills] : skills);

	function chatOf(a: Skill): string | null {
		const id = a.config?.chat_id;
		return typeof id === 'string' && id ? id : null;
	}

	/** Turned off, for one that has something to run. */
	const isOff = (a: Skill) => !a.enabled && !isPlainSite(a);

	/** The row's one date: when it last ran, or that it is off. A site with nothing to run says when it was made. */
	function when(a: Skill): string {
		if (isOff(a)) return 'Off';
		if (isPlainSite(a)) return `Made ${formatRelativeTimestamp(a.created_at)}`;
		const last = a.last_run?.started_at;
		return last ? formatRelativeTimestamp(last) : 'Not run yet';
	}


	// The columns are what search reads. Cards and rows draw themselves.
	const columns: Column<Skill>[] = [
		{ key: 'name', label: 'Name' },
		{ key: 'description', label: 'What it does', hidden: true },
	];

	function openHome(a: Skill) {
		if (a.id === NEW) {
			newSheetOpen = true;
			return;
		}
		windowShellStore.openTabFromRoute(pageOf(a), { label: a.name, focusExisting: true });
	}

	function openConversation(a: Skill) {
		const chat = chatOf(a);
		if (!chat) return;
		windowShellStore.openAside({ type: 'chat', label: a.name, route: `/chat/${chat}`, icon: 'atlas:applets' });
	}

	function act(a: Skill, action: SkillAction) {
		if (action.kind === 'fix') windowShellStore.openTabFromRoute(action.href, { focusExisting: true });
		else void retry(a);
	}

	async function retry(a: Skill) {
		retrying = a.id;
		err = null;
		try {
			await runSkill(a.id);
			await skillsStore.load();
		} catch (e) {
			err = e instanceof Error ? e.message : String(e);
		} finally {
			retrying = null;
		}
	}

	function rowMenu(a: Skill, e: MouseEvent) {
		e.preventDefault();
		if (a.id === NEW) return;
		const items: ContextMenuItem[] = [
			{ id: 'home', label: 'Open site', icon: 'atlas:applets', action: () => openHome(a) },
		];
		if (chatOf(a)) {
			items.push({ id: 'chat', label: 'Open conversation', icon: 'mynaui:message', action: () => openConversation(a) });
		}
		if (canRun(a)) {
			items.push({ id: 'run', label: 'Run now', icon: 'mynaui:play', action: () => void retry(a) });
		}
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}
</script>

<Page title="Sites" maxWidth="full">
	{#if err}
		<p class="error-msg">{err}</p>
	{/if}

	<UniversalDataGrid
		{items}
		{columns}
		entityType="sites"
		viewModes={['grid', 'list']}
		defaultViewMode="grid"
		gridMinWidth="264px"
		showCounts={false}
		pageSize={100000}
		loading={!skillsStore.loaded && !skillsStore.error}
		error={skillsStore.error && skills.length === 0 ? "Your server couldn't send your sites." : null}
		emptyIcon="atlas:applets"
		emptyMessage={'No sites yet. Ask in chat for something to look at or keep track of, and it appears here.'}
		loadingMessage="Loading sites…"
		searchPlaceholder="Search sites"
		onItemClick={openHome}
		onItemContextMenu={rowMenu}
		onRetry={() => void skillsStore.load()}
	>
		{#snippet card(a: Skill)}
			{#if a.id === NEW}
				<div class="new-site">
					<div class="plus" aria-hidden="true"><Icon icon="mynaui:plus" width="20" /></div>
					<span class="new-name">New site</span>
					<span class="new-line">Ask for something to look at or keep track of</span>
				</div>
			{:else}
				<SiteCard site={a} />
			{/if}
		{/snippet}

		{#snippet listRow(a: Skill)}
			{@const trouble = problemOf(a)}
			<ListRow
				title={a.name}
				line={trouble ?? a.description ?? describeTriggers(a)}
				problem={!!trouble}
				note={a.id === NEW ? '' : when(a)}
			>
				{#snippet lead()}
					{#if a.id === NEW}<Icon icon="mynaui:plus" width="16" />{:else}<AtlasIcon name={skillGlyph(a)} size={16} bare />{/if}
				{/snippet}
			</ListRow>
		{/snippet}

		{#snippet rowActions(a: Skill)}
			<!-- The fix as a word: Reconnect when the sign-in lapsed, Retry when
			     another try can work, Run now when a run didn't start. -->
			{@const action = actionOf(a)}
			{#if action}
				<TextAction disabled={action.kind === 'run' && retrying === a.id} onclick={() => act(a, action)}>
					{action.kind === 'run' && retrying === a.id ? 'Starting…' : action.label}
				</TextAction>
			{/if}
			{#if chatOf(a)}
				<IconButton
					icon="mynaui:message"
					label={`Conversation with ${a.name}: ask it something or change it`}
					onclick={() => openConversation(a)}
				/>
			{/if}
		{/snippet}
	</UniversalDataGrid>

</Page>

<NewSkillSheet open={newSheetOpen} onClose={() => (newSheetOpen = false)} />

<style>
	/* The same shape as a site's card, so it reads as the next place in the grid. */
	.new-site {
		display: flex;
		flex-direction: column;
		gap: 4px;
		width: 100%;
		text-align: left;
	}
	.plus {
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: 8 / 5;
		margin-bottom: 4px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		color: var(--color-foreground-subtle);
	}
	.new-name {
		font-size: var(--text-label);
		font-weight: 500;
		color: var(--color-foreground);
	}
	.new-line {
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}
	.error-msg {
		margin: 0 0 1rem;
		font-size: 0.875rem;
		color: var(--color-error);
	}
</style>
