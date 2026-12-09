<script lang="ts">
	import { DEFAULT_ASSISTANT_NAME } from '$lib/settings';
	/**
	 * One section of Settings on its own page: on the phone a link back to Settings, the
	 * title, one sentence, then its rows (`lib/settings`, agents/plan/settings
	 * -search-plan.md). Anything that is a list, a chart, a table or a long
	 * form opens a page of its own from a row (LinkRow).
	 *
	 * Arriving from a search result, Edit first or Changed lately, the page
	 * scrolls to that setting's row once (`settings/focus`).
	 */
	import { onMount } from 'svelte';
	import AssistantNameSettings from '$lib/components/AssistantNameSettings.svelte';
	import StyleNotesSettings from '$lib/components/StyleNotesSettings.svelte';
	import VoiceSettings from '$lib/components/VoiceSettings.svelte';
	import RulesSettings from '$lib/components/RulesSettings.svelte';
	import TaskTimeSettings from '$lib/components/TaskTimeSettings.svelte';
	import SuggestionsSettings from '$lib/components/SuggestionsSettings.svelte';
	import InboxRulesSettings from '$lib/components/InboxRulesSettings.svelte';
	import IntroductionSection from './IntroductionSection.svelte';
	import ModelRows from './ModelRows.svelte';
	import SettingsPage from './SettingsPage.svelte';
	import LoadError from './LoadError.svelte';
	import LinkRow from './LinkRow.svelte';
	import YouSettings from './YouSettings.svelte';
	import BillingSettings from './BillingSettings.svelte';
	import AppearanceLab from './AppearanceLab.svelte';
	import CapabilitiesSettings from './CapabilitiesSettings.svelte';
	import DataSettings from './DataSettings.svelte';
	import { getAssistantProfile, getByoKey } from '$lib/api/client';
	import { SECTIONS, findSetting, titleOf, type SectionId } from '$lib/settings';
	import { openSettingsPage } from '$lib/settings/focus';
	import { scrollToPendingSetting } from '$lib/settings/scroll';

	let { section: id }: { section: SectionId } = $props();

	const section = $derived(SECTIONS.find((s) => s.id === id)!);

	// The assistant's name goes into titles and help on every page; its
	// notes only on its own.
	let name = $state(DEFAULT_ASSISTANT_NAME);
	let styleNotes = $state('');
	let assistant = $state<'loading' | 'ready' | 'error'>('loading');

	async function loadAssistant() {
		assistant = 'loading';
		try {
			const p = await getAssistantProfile<{ assistant_name?: string | null; style_notes?: string | null }>();
			name = p.assistant_name?.trim() || DEFAULT_ASSISTANT_NAME;
			styleNotes = p.style_notes ?? '';
			assistant = 'ready';
		} catch {
			assistant = 'error';
		}
	}

	// Where AI runs, on Models and spending's provider row: the host of your
	// own provider, or "Not set". Left out when the read fails, so the row
	// says "Open" and claims nothing.
	let provider = $state<string | undefined>(undefined);
	$effect(() => {
		if (id !== 'spending') return;
		getByoKey<{ configured: boolean; endpoint_url: string | null }>()
			.then((b) => {
				if (!b.configured) provider = 'Not set';
				else {
					try {
						provider = b.endpoint_url ? new URL(b.endpoint_url).host : 'On';
					} catch {
						provider = 'On';
					}
				}
			})
			.catch(() => (provider = undefined));
	});

	// Copy names the assistant mid-sentence and at the start of one, so it
	// takes a capital whatever case the owner typed it in.
	const spoken = $derived(name.charAt(0).toUpperCase() + name.slice(1));
	const title = (settingId: string) => titleOf(findSetting(settingId)?.title ?? settingId, spoken);

	onMount(() => {
		void loadAssistant();
		return scrollToPendingSetting();
	});
</script>

<SettingsPage title={titleOf(section.title, spoken)} lede={titleOf(section.lede, spoken)} assistantName={spoken} width={id === 'appearance' ? 'full' : 'reading'}>
	<div class="rows">
		{#if id === 'you'}
			<YouSettings assistantName={spoken} />
			<div class="block" id="setting-introduction"><IntroductionSection /></div>
		{:else if id === 'assistant'}
			{#if assistant === 'error'}
				<!-- Name and notes would otherwise show defaults the server may
				     not hold, and a save from there would overwrite what it does. -->
				<LoadError message={`Your server couldn't load ${spoken}'s name and notes.`} onretry={loadAssistant} />
			{/if}
			<div class="block" id="setting-assistant-name"><AssistantNameSettings bind:name disabled={assistant !== 'ready'} /></div>
			<div class="block" id="setting-style">
				<StyleNotesSettings bind:notes={styleNotes} assistantName={spoken} disabled={assistant !== 'ready'} />
			</div>
			<div class="block" id="setting-voice"><VoiceSettings /></div>
			<div class="block" id="setting-subjects"><RulesSettings assistantName={spoken} /></div>
			<div class="block" id="setting-task-time"><TaskTimeSettings /></div>
			<div class="block" id="setting-suggestions"><SuggestionsSettings /></div>
			<div class="block" id="setting-inbox-rules"><InboxRulesSettings /></div>
		{:else if id === 'tools'}
			<CapabilitiesSettings assistantName={spoken} />
		{:else if id === 'spending'}
			<!-- Each role's row opens the model list with that role picked. -->
			<div class="block" id="setting-models"><ModelRows assistantName={spoken} /></div>
			<LinkRow id="ai-cost" label={title('ai-cost')} help="This month day by day, what it went to, and every call." href="/virtues/assistant/spending/cost" />
			<div class="block">
				<h2 class="settings-label">Where it runs</h2>
				<LinkRow
					id="byo-ai"
					label={title('byo-ai')}
					help="Send AI calls to a provider and key of your own."
					href="/virtues/assistant/spending/provider"
					value={provider}
				/>
			</div>
			<p class="settings-aside">
				Your subscription and balance are on
				<button type="button" class="settings-link" onclick={() => openSettingsPage('/virtues/billing', spoken)}>Billing</button>.
			</p>
		{:else if id === 'appearance'}
			<AppearanceLab assistantName={spoken} />
		{:else if id === 'billing'}
			<BillingSettings />
			<p class="settings-aside">
				Your own AI provider is on
				<button type="button" class="settings-link" onclick={() => openSettingsPage('/virtues/assistant/spending', spoken)}>Models and spending</button>.
			</p>
		{:else if id === 'data'}
			<DataSettings />
		{/if}
	</div>
</SettingsPage>

<style>
	.rows {
		margin-top: 8px;
	}

	/* A settings block in a row's place: its own heading and controls.
	   Space sets the blocks apart, no rule between them. */
	.block {
		padding: 24px 0 8px;
	}
</style>
