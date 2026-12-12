<script lang="ts">
	/**
	 * The Skills page, which the sidebar's Skills door opens. One switch at
	 * the top chooses whose skills it shows, and both sides are cards
	 * (`SkillCard`).
	 *
	 * Yours is everything you set up: sites, skills and tasks. The first
	 * place in the grid makes a new one, and the ones that need you come
	 * first. A card opens the skill's page.
	 *
	 * Virtues is the skills that came with your server. Each card carries a
	 * switch, and turning one off asks first (`mayTurnOff`), because your
	 * assistant and other pages use them. The server's own tasks are on the
	 * Server tasks page in Settings, which the last row opens.
	 *
	 * On the phone the switch spans the page, the cards are one column of
	 * words with no pictures (`compact`), and New skill is the + in the top
	 * bar. Search is in the menu there, so the page has no field.
	 */
	import type { Tab } from '$lib/tabs/types';
	import { Page } from '$lib';
	import Button from '$lib/components/Button.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import PillTabs from '$lib/components/PillTabs.svelte';
	import SearchField from '$lib/components/SearchField.svelte';
	import LoadError from '$lib/components/settings/LoadError.svelte';
	import Switch from '$lib/components/settings/Switch.svelte';
	import NewSkillSheet from '$lib/components/skills/NewSkillSheet.svelte';
	import SkillCard from '$lib/components/skills/SkillCard.svelte';
	import { KIND_WORD, isPlainSite, neverRuns, pageOf, startsItself } from '$lib/skills/kind';
	import { patchSkill, runSkill, type Skill } from '$lib/api/client';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { mobileLayout } from '$lib/stores/mobileLayout.svelte';
	import { usePageActions } from '$lib/stores/paneActions.svelte';
	import { skillsStore } from '$lib/stores/skills.svelte';
	import { skills as menu } from '$lib/stores/skillMenu.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import { describeTriggers } from '$lib/skills/palette';
	import { SERVER_TASKS_ROUTE } from '$lib/skills/routes';
	import { actionOf, canRun, problemOf, sentence, skillLine, type SkillAction } from '$lib/skills/standing';
	import { mayTurnOff } from '$lib/skills/turnOff';
	import { DEFAULT_ASSISTANT_NAME } from '$lib/settings';
	import { openSettingsPage } from '$lib/settings/focus';
	import { whenInWords } from '$lib/utils/dateUtils';

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	const phone = $derived(mobileLayout.isMobile);
	// New skill is the + in the phone's top bar.
	usePageActions(() => (phone ? newOnBar : null), { phone: true });

	type Whose = 'yours' | 'virtues';
	let whose = $state<Whose>('yours');
	let query = $state('');
	let newSheetOpen = $state(false);
	/** The skill a run or a switch is waiting on. */
	let busy = $state<string | null>(null);
	let err = $state<string | null>(null);

	function load() {
		return Promise.all([skillsStore.load(), menu.load()]);
	}

	$effect(() => {
		void load();
	});

	// What `/` types to start each one, from the menu in a chat.
	const slashName = $derived(new Map(menu.items.flatMap((s) => (s.skill_id ? [[s.skill_id, s.name] as const] : []))));

	/** Turned off, for one that has something to run. */
	const isOff = (a: Skill) => !a.enabled && !isPlainSite(a);

	function matches(a: Skill): boolean {
		const q = query.trim().toLowerCase();
		if (!q) return true;
		return [a.name, a.description ?? '', slashName.get(a.id) ?? ''].some((text) => text.toLowerCase().includes(q));
	}

	// Yours: the ones that need you first (the store's order), then the ones
	// that are on. A site that only shows something has nothing to turn off,
	// so it counts as on.
	const yours = $derived([...skillsStore.mine].sort((a, b) => Number(isOff(a)) - Number(isOff(b))));
	const shipped = $derived(skillsStore.shipped);
	const shown = $derived((whose === 'yours' ? yours : shipped).filter(matches));
	// One of yours that needs you, with the button that fixes it.
	const fixes = $derived(yours.flatMap((a) => {
		const action = actionOf(a);
		const trouble = problemOf(a);
		return action && trouble ? [{ a, action, trouble }] : [];
	}));

	const options = $derived([
		{ value: 'yours' as const, label: 'Yours', count: yours.length },
		{ value: 'virtues' as const, label: 'Virtues', count: shipped.length },
	]);

	/** The line under one of yours: what it needs, that it is off, or when it runs and how the last run went. */
	function yoursLine(a: Skill): string {
		const trouble = problemOf(a);
		if (trouble) return `Needs you - ${trouble}`;
		if (isOff(a)) return 'Off';
		if (a.kind === 'site') {
			const ran = a.last_run?.status === 'success' ? a.last_run.started_at : null;
			return ran ? `Refreshed ${whenInWords(ran)}` : `Made ${whenInWords(a.created_at)}`;
		}
		if (startsItself(a) || a.last_run) return skillLine(a);
		const slash = slashName.get(a.id);
		return slash ? `/${slash} in a chat` : 'Runs when you ask';
	}

	/** The line under one that came with your server: off, what `/` starts it by, or when it runs. */
	function shippedLine(a: Skill): string {
		const trouble = problemOf(a);
		if (trouble) return `Needs you - ${trouble}`;
		if (neverRuns(a)) return 'Your server reads it';
		if (!a.enabled) return 'Off';
		const slash = slashName.get(a.id);
		if (slash) return `/${slash}`;
		return startsItself(a) ? describeTriggers(a) : 'Your assistant picks it up';
	}

	function chatOf(a: Skill): string | null {
		const id = a.config?.chat_id;
		return typeof id === 'string' && id ? id : null;
	}

	function open(a: Skill) {
		windowShellStore.open(pageOf(a), { label: a.name, focusExisting: true });
	}

	function openConversation(a: Skill) {
		const chat = chatOf(a);
		if (!chat) return;
		windowShellStore.openBeside(`/chat/${chat}`, { label: a.name, icon: 'atlas:skills' });
	}

	function act(a: Skill, action: SkillAction) {
		if (action.kind === 'fix') windowShellStore.open(action.href, { focusExisting: true });
		else void run(a);
	}

	async function run(a: Skill) {
		busy = a.id;
		err = null;
		try {
			await runSkill(a.id);
			await skillsStore.load();
		} catch (e) {
			err = `${a.name} didn't start: ${e instanceof Error ? e.message : String(e)}. Try again.`;
		} finally {
			busy = null;
		}
	}

	async function setEnabled(a: Skill, on: boolean) {
		if (!on && !(await mayTurnOff(a, slashName.get(a.id)))) return;
		busy = a.id;
		err = null;
		try {
			await patchSkill(a.id, { enabled: on });
			// The menu in a chat drops a skill that is off.
			await load();
		} catch (e) {
			err = `Your server didn't save that: ${e instanceof Error ? e.message : String(e)}. Try again.`;
		} finally {
			busy = null;
		}
	}

	function cardMenu(a: Skill, e: MouseEvent) {
		e.preventDefault();
		const items: ContextMenuItem[] = [
			{ id: 'open', label: `Open ${KIND_WORD[a.kind].toLowerCase()}`, icon: 'atlas:skills', action: () => open(a) },
		];
		if (chatOf(a)) {
			items.push({ id: 'chat', label: 'Open conversation', icon: 'mynaui:message', action: () => openConversation(a) });
		}
		if (canRun(a)) {
			items.push({ id: 'run', label: 'Run now', icon: 'mynaui:play', action: () => void run(a) });
		}
		contextMenu.show({ x: e.clientX, y: e.clientY }, items);
	}

	const failed = $derived(!!skillsStore.error && skillsStore.list.length === 0);
</script>

<Page title="Skills" maxWidth="full">
	<div class="top" class:phone>
		<PillTabs value={whose} {options} label="Whose skills" stretch={phone} onchange={(next) => (whose = next)} />
		{#if !phone}
			<div class="search"><SearchField bind:value={query} placeholder="Search skills" size="sm" /></div>
		{/if}
	</div>

	{#if err}
		<p class="error-msg" role="alert">{err}</p>
	{/if}

	{#if failed}
		<LoadError message="Your server couldn’t send your skills." onretry={() => void load()} />
	{:else if !skillsStore.loaded}
		<p class="quiet">Asking your server about your skills…</p>
	{:else}
		{#if whose === 'yours' && fixes.length}
			<ul class="fixes" role="list">
				{#each fixes as { a, action, trouble } (a.id)}
					<li>
						<span class="fix-words">{a.name} needs you. {sentence(trouble)}</span>
						<Button variant="primary" disabled={action.kind === 'run' && busy === a.id} onclick={() => act(a, action)}>
							{action.kind === 'run' && busy === a.id ? 'Starting…' : action.label}
						</Button>
					</li>
				{/each}
			</ul>
		{/if}

		<div class="grid" class:phone>
			{#if whose === 'yours' && !query.trim() && !phone}
				<button type="button" class="new" onclick={() => (newSheetOpen = true)}>
					<span class="plus" aria-hidden="true"><Icon icon="mynaui:plus" width="20" /></span>
					<span class="new-name">New skill</span>
					<span class="new-line">Ask for something to run, look at or keep track of</span>
				</button>
			{/if}
			{#each shown as a (a.id)}
				{#if whose === 'yours'}
					<SkillCard skill={a} line={yoursLine(a)} needs={!!problemOf(a)} compact={phone} onopen={() => open(a)} onmenu={(e) => cardMenu(a, e)} />
				{:else}
					<SkillCard skill={a} line={shippedLine(a)} needs={!!problemOf(a)} compact={phone} onopen={() => open(a)} onmenu={(e) => cardMenu(a, e)}>
						{#snippet end()}
							{#if !neverRuns(a)}
								<Switch small checked={a.enabled} label={`Use ${a.name}`} disabled={busy === a.id} onchange={(on) => void setEnabled(a, on)} />
							{/if}
						{/snippet}
					</SkillCard>
				{/if}
			{/each}
		</div>

		{#if shown.length === 0 && query.trim()}
			<p class="quiet">No skill here matches “{query.trim()}”.</p>
		{/if}

		{#if whose === 'virtues'}
			<button type="button" class="more" onclick={() => openSettingsPage(SERVER_TASKS_ROUTE, DEFAULT_ASSISTANT_NAME)}>
				<span class="more-name">Server tasks</span>
				<span class="more-line">Account syncs, backups and search, which your server runs on its own</span>
				<Icon icon="mynaui:chevron-right" width="15" />
			</button>
		{/if}
	{/if}
</Page>

<NewSkillSheet open={newSheetOpen} onClose={() => (newSheetOpen = false)} />

{#snippet newOnBar()}
	<IconButton icon="mynaui:plus" label="New skill" size="touch" onclick={() => (newSheetOpen = true)} />
{/snippet}

<style>
	.top {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		margin-bottom: 24px;
	}
	.top.phone {
		margin-bottom: 16px;
	}
	.top.phone > :global(*) {
		flex: 1;
	}
	.search {
		display: flex;
		width: 240px;
		max-width: 100%;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(232px, 1fr));
		column-gap: 16px;
		row-gap: 28px;
		align-items: start;
	}
	/* One column of cards of words. */
	.grid.phone {
		grid-template-columns: minmax(0, 1fr);
		row-gap: 12px;
	}
	/* One of yours that needs you, with the button that fixes it. */
	.fixes {
		list-style: none;
		margin: 0 0 24px;
		padding: 0;
	}
	.fixes li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		padding: 12px 0;
		border-bottom: 1px solid var(--color-border);
	}
	.fix-words {
		min-width: 0;
		font-size: var(--text-label);
		line-height: 1.45;
		color: var(--color-foreground);
	}
	/* The same shape as a skill's card, so it reads as the next place in the grid. */
	.new {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}
	.plus {
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: 8 / 5;
		margin-bottom: 4px;
		border: 1px dashed var(--color-border-strong);
		border-radius: var(--radius-lg);
		color: var(--color-foreground-subtle);
		transition:
			transform var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}
	.new:hover .plus {
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.new:active .plus {
		transform: scale(0.985);
	}
	.new-name {
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.new-line {
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}
	.more {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-height: 48px;
		margin-top: 32px;
		padding: 8px 0;
		border: 0;
		border-top: 1px solid var(--color-border);
		background: none;
		font: inherit;
		color: var(--color-foreground-muted);
		text-align: left;
		cursor: pointer;
	}
	.more-name {
		font-size: var(--text-label);
		color: var(--color-foreground);
	}
	.more-line {
		font-size: var(--text-small);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.quiet {
		margin: 24px 0 0;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
	}
	.error-msg {
		margin: 0 0 16px;
		font-size: var(--text-label);
		color: var(--color-error);
	}
	@media (prefers-reduced-motion: reduce) {
		.new:active .plus {
			transform: none;
		}
	}
</style>
