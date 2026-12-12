<!--
	SettingsView.svelte

	The one Settings room. Bare /virtues is the landing page
	(settings/SettingsLanding.svelte): search, what needs you, Changed
	lately, and a link to each page. Each section of lib/settings is a page
	(settings/SettingsSection.svelte); the other routes are pages a row
	opens, for what is a list, a chart, a table or a long form.

	  (landing)    /virtues                — search, Changed lately, every page
	  Profile      /virtues/profile        — you: name, birthday, work, home
	  How it talks /virtues/assistant      — its name, its manner, what it never raises
	  Can do       /virtues/assistant/tools — its tools
	  Spending     /virtues/assistant/spending — models, and what tasks may spend
	               /virtues/assistant/spending/models — the model list (?role= picks one)
	               /virtues/assistant/spending/cost   — what AI has cost, and every call
	               /virtues/assistant/spending/provider — your own AI provider
	  Appearance   /virtues/appearance     — theme, reading font, motion
	  Billing      /virtues/billing        — subscription, balance, auto top-up
	  Your data    /virtues/data           — backup, export, keep recordings, deleting
	               /virtues/data/shared    — every link shared through the door
	               /virtues/data/keys      — the named keys skills use
	               /virtues/data/deleted   — every deletion of records, and one (/:id)
	               /virtues/data/streams   — every stream your server keeps, and how full each is
	               /virtues/data/query     — SQL against your own records
	  Your server  /virtues/system         — whether it is all right, what it runs, the machine
	  Updates      /virtues/updates        — new releases, and which ones it takes
	  Backup       /virtues/backup         — the newest backup, the drives, restoring
	  Search       /virtues/search         — whether search answers, what it covers, where it runs
	  Devices      /virtues/devices        — paired devices, reaching from away, Start over
	  This device  /virtues/devices/this   — the device you're using (iOS: its own panel,
	                                         with a page per stream: /virtues/devices/this/audio)
	               /virtues/devices/:id    — another device, as the box knows it
	                                         (an iPhone or Mac forwards to Sources)
	  Server tasks /virtues/server-tasks   — what runs on its own, and how its last runs went
	  Move         /virtues/move           — moving your server to another computer (coming soon)
	  Terminal     /virtues/developer/terminal — a shell on your server, from Your server or ⌘K

	There is no "Sign out": auth is the device's proven iroh key, not a server
	session. The destructive actions are Unpair, on the page of the device it
	removes, and Start over, at the foot of Devices, which unpairs everything.

	Legacy flat/nested routes (/virtues/account, /virtues/connections/*,
	/virtues/box/devices, /virtues/developer/console, …) self-heal on mount.
-->

<script lang="ts">
	import type { Tab } from '$lib/tabs/types';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { isMacOS, isIOS } from '$lib/utils/platform';

	import SettingsLanding from '$lib/components/settings/SettingsLanding.svelte';
	import SettingsSection from '$lib/components/settings/SettingsSection.svelte';
	import ByoPage from '$lib/components/settings/ByoPage.svelte';
	import BackupPage from '$lib/components/settings/BackupPage.svelte';
	import UpdatesPage from '$lib/components/settings/UpdatesPage.svelte';
	import ModelCatalogView from '$lib/components/tabs/views/ModelCatalogView.svelte';
	import BillingView from '$lib/components/tabs/views/BillingView.svelte';
	import SystemInfoView from '$lib/components/tabs/views/SystemInfoView.svelte';
	import DevicesView from '$lib/components/tabs/views/DevicesView.svelte';
	import DeviceView from '$lib/components/tabs/views/DeviceView.svelte';
	import MobileDeviceScreen from '$lib/components/mobile/MobileDeviceScreen.svelte';
	import DeveloperTerminalView from '$lib/components/tabs/views/DeveloperTerminalView.svelte';
	import SharedLinksView from '$lib/components/tabs/views/SharedLinksView.svelte';
	import KeysView from '$lib/components/tabs/views/KeysView.svelte';
	import StreamsView from '$lib/components/tabs/views/StreamsView.svelte';
	import DataDashboard from '$lib/components/settings/DataDashboard.svelte';
	import DeveloperSqlView from '$lib/components/tabs/views/DeveloperSqlView.svelte';
	import ServerTasksPage from '$lib/components/settings/ServerTasksPage.svelte';
	import DeletedRecordsPage from '$lib/components/settings/DeletedRecordsPage.svelte';
	import DeletionPage from '$lib/components/settings/DeletionPage.svelte';
	import SearchPage from '$lib/components/settings/SearchPage.svelte';
	import MovePage from '$lib/components/settings/MovePage.svelte';

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	// Old routes → where each lives now. Rewritten in place, so the tab's
	// history keeps only the current route.
	const LEGACY_ROUTES: Record<string, string> = {
		'/virtues/you': '/virtues/profile',
		'/virtues/account': '/virtues/profile',
		'/virtues/account/assistant': '/virtues/assistant',
		// Memory is retired: Virtues learns you from your record, not from notes.
		'/virtues/assistant/memory': '/virtues/assistant',
		// The model list and the cost page sit under Models and spending.
		'/virtues/models': '/virtues/assistant/spending/models',
		'/virtues/assistant/models': '/virtues/assistant/spending/models',
		'/virtues/billing/cost': '/virtues/assistant/spending/cost',
		// Billing and Usage merged into Plan (2026-08-31): one subject seen from
		// two ends — what you are on, what is left, what drew it down. Both of
		// their own doors redirect too, because they were live sections with
		// bookmarks, not just historical paths.
		'/virtues/usage': '/virtues/assistant/spending/cost',
		'/virtues/account/billing': '/virtues/billing',
		// Your own AI provider is where it runs, so it sits under Models and spending.
		'/virtues/byo-key': '/virtues/assistant/spending/provider',
		'/virtues/billing/byo': '/virtues/assistant/spending/provider',
		'/virtues/billing/plan': '/virtues/billing',
		'/virtues/account/usage': '/virtues/assistant/spending/cost',
		'/virtues/billing/usage': '/virtues/assistant/spending/cost',
		// Telemetry was the cost page under a word for something you send somewhere.
		'/virtues/telemetry': '/virtues/assistant/spending/cost',
		'/virtues/developer/telemetry': '/virtues/assistant/spending/cost',
		// "Plan" named a choice that does not exist — one subscription, one
		// price. Short-lived (2026-08-31 → 09-03), but it was a live row with
		// bookmarks, so its door stays open.
		'/virtues/plan': '/virtues/billing',
		// The 24h readings went back to System (2026-09-03): they are the
		// machine measured, and had no business under a wallet balance.
		'/virtues/system/history': '/virtues/system',
		// Updates holds the versions each part runs; reaching the server from
		// away is on Devices; the machine itself is Your server.
		'/virtues/server': '/virtues/updates',
		'/virtues/network': '/virtues/devices',
		'/virtues/software': '/virtues/updates',
		'/virtues/devices/server': '/virtues/updates',
		'/virtues/box': '/virtues/system',
		'/virtues/box/health': '/virtues/system',
		'/virtues/box/network': '/virtues/devices',
		'/virtues/box/updates': '/virtues/updates',
		'/virtues/version': '/virtues/updates',
		// This Mac is `devices/this`, a device page like any other, and a
		// stable word Sources can link to without knowing a device id.
		'/virtues/box/devices': '/virtues/devices',
		'/virtues/system/devices': '/virtues/devices',
		'/virtues/devices/': '/virtues/devices',
		'/virtues/this-mac': '/virtues/devices/this',
		'/virtues/box/this-mac': '/virtues/devices/this',
		'/virtues/system/this-mac': '/virtues/devices/this',
		'/virtues/terminal': '/virtues/developer/terminal',
		// The auth-activity log is gone. Its old doors land on Devices, which is
		// where the thing it reported on — what is paired, and what you can
		// revoke — actually lives.
		'/virtues/system/activity': '/virtues/devices',
		'/virtues/activity': '/virtues/devices',
		'/virtues/developer/activity': '/virtues/devices',
		// Shared links and Keys open from Your data.
		'/virtues/shared': '/virtues/data/shared',
		'/virtues/keys': '/virtues/data/keys',
		// Streams and SQL open from Your data, as Streams and Query.
		'/virtues/lake': '/virtues/data/streams',
		'/virtues/developer/lake': '/virtues/data/streams',
		'/virtues/developer': '/virtues/data/query',
		'/virtues/developer/sql': '/virtues/data/query',
		'/virtues/developer/console': '/virtues/data/query',
		'/virtues/sql': '/virtues/data/query',
	};

	// Sources left Settings for its own door. `/sources` is a different tab
	// type, so these go through `retarget`, which re-resolves the type and
	// replaces this tab's history slot in place.
	const SOURCES_ALIASES = [
		'/virtues/sources',
		'/virtues/connections/sources',
		'/virtues/connections/tools',
		'/virtues/tools',
	];

	$effect(() => {
		// Settings' old Sources and connection pages all land on Sources.
		if (tab.route === '/virtues/connections' || SOURCES_ALIASES.includes(tab.route)) {
			windowShellStore.retarget(tab.id, '/sources', 'Sources');
			return;
		}
		const next = LEGACY_ROUTES[tab.route];
		// Never write a route that is already there. This effect READS
		// `tab.route` and WRITES it, so it is only safe while every write
		// changes the value — the same shape that took the whole window's
		// reactivity down when a chat titled "New Chat" made ChatView's label
		// effect rewrite its own value forever. A legacy mapping that ever
		// resolved to its own key would do it again; this makes that
		// impossible rather than relying on the table staying acyclic.
		if (next && next !== tab.route) windowShellStore.updateTab(tab.id, { route: next });
	});

	type Section =
		| 'page'
		| 'profile'
		| 'appearance'
		| 'updates'
		| 'data'
		| 'backup'
		| 'assistant'
		| 'billing'
		| 'system'
		| 'search'
		| 'devices'
		| 'server-tasks'
		| 'move'
		| 'developer';

	const SECTIONS = [
		'profile',
		'appearance',
		'updates',
		'data',
		'backup',
		'assistant',
		'billing',
		'system',
		'search',
		'devices',
		'server-tasks',
		'move',
		'developer',
	];

	// (section, sub) are a pure function of the route. `raw` is everything after
	// `/virtues/`; segment 1 = section, segment 2 = sub-section (Assistant, Devices, Developer).
	// The query (`?role=` on the model list) is not part of the path.
	const routePath = $derived(tab.route.split('?')[0]);

	// Every Settings page scrolls in `.content`, so a page opened from far
	// down another one would open far down too. A new path starts at its top,
	// set before the new page draws, so a page that scrolls to a row on
	// arrival (scrollToPendingSetting) still lands on it.
	let content = $state<HTMLElement | null>(null);
	$effect.pre(() => {
		void routePath;
		if (content) content.scrollTop = 0;
	});
	const routeQuery = $derived(tab.route.split('?')[1] ?? '');
	const raw = $derived(routePath.replace(/^\/virtues\/?/, ''));
	const section = $derived<Section>(
		SECTIONS.includes(raw.split('/')[0]) ? (raw.split('/')[0] as Section) : 'page'
	);

	const sub = $derived(raw.split('/')[1] ?? '');
	const subPage = $derived(raw.split('/')[2] ?? '');
	const role = $derived(new URLSearchParams(routeQuery).get('role') ?? undefined);

	// No section list sits beside these pages: the landing links to each,
	// and each page links back to it.
</script>

<div class="settings-view">
	<main class="content" bind:this={content}>
		{#if section === 'page'}
			<SettingsLanding />
		{:else if section === 'profile'}
			<SettingsSection section="you" />
		{:else if section === 'appearance'}
			<SettingsSection section="appearance" />
		{:else if section === 'updates'}
			<UpdatesPage />
		{:else if section === 'data'}
			{#if sub === 'shared'}
				<SharedLinksView />
			{:else if sub === 'keys'}
				<KeysView />
			{:else if sub === 'dashboard'}
				<DataDashboard />
			{:else if sub === 'streams'}
				<StreamsView />
			{:else if sub === 'query'}
				<DeveloperSqlView {tab} {active} />
			{:else if sub === 'deleted'}
				{@const deletionId = raw.split('/')[2]}
				{#if deletionId}
					{#key deletionId}<DeletionPage id={deletionId} />{/key}
				{:else}
					<DeletedRecordsPage />
				{/if}
			{:else}
				<SettingsSection section="data" />
			{/if}
		{:else if section === 'backup'}
			<BackupPage />
		{:else if section === 'assistant'}
			{#if sub === 'tools'}
				<SettingsSection section="tools" />
			{:else if sub === 'spending' && subPage === 'models'}
				<ModelCatalogView {role} />
			{:else if sub === 'spending' && subPage === 'cost'}
				<BillingView />
			{:else if sub === 'spending' && subPage === 'provider'}
				<ByoPage />
			{:else if sub === 'spending'}
				<SettingsSection section="spending" />
			{:else}
				<SettingsSection section="assistant" />
			{/if}
		{:else if section === 'billing'}
			<SettingsSection section="billing" />
		{:else if section === 'system'}
			<SystemInfoView {tab} {active} />
		{:else if section === 'search'}
			<SearchPage />
		{:else if section === 'server-tasks'}
			<ServerTasksPage />
		{:else if section === 'move'}
			<MovePage />
		{:else if section === 'devices'}
			{#if !sub}
				<DevicesView {tab} {active} />
			{:else if sub === 'this' && isIOS}
				<!-- The phone's own page reads plugins only the phone has. iOS
				     first, because an iPad satisfies `isMacOS` too (it reports a
				     desktop platform string; see utils/platform.ts). -->
				<MobileDeviceScreen page={subPage} />
			{:else}
				<!-- ONE page for every other device, including this Mac. It used
				     to be three, split by vantage — what the box knows vs what the
				     device knows — with nothing on screen saying that was the axis,
				     so permissions and versions appeared twice and disagreed for
				     reasons no reader could see. DeviceView states the vantage per
				     section instead, and reads the local daemon when it is
				     standing on the machine it describes. -->
				<DeviceView deviceId={sub} {tab} {active} />
			{/if}
		{:else if section === 'developer' && sub === 'terminal'}
			<!-- Terminal, opened from ⌘K. SQL is Sources · Query; the other
			     developer routes forward there, so they mount nothing here. -->
			<DeveloperTerminalView {tab} {active} />
		{/if}
	</main>
</div>

<style>
	.settings-view {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}

	.content {
		flex: 1;
		overflow-y: auto;
		min-height: 0;
	}
</style>
