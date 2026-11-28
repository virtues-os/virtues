<script lang="ts">
	import { usePageWidth } from '$lib/stores/pageWidth.svelte';
	import Button from '$lib/components/Button.svelte';
	import Switch from '$lib/components/settings/Switch.svelte';
	import Markdown from '$lib/components/Markdown.svelte';
	import Card from '$lib/components/Card.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import ShareSheet from '$lib/components/applets/ShareSheet.svelte';
	import AppletInfo from '$lib/components/applets/AppletInfo.svelte';
	import DeleteAppletModal from '$lib/components/applets/DeleteAppletModal.svelte';
	import AppletSettings from '$lib/components/applets/AppletSettings.svelte';
	import RunHistory from '$lib/components/applets/RunHistory.svelte';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { contextMenu, type ContextMenuItem } from '$lib/stores/contextMenu.svelte';
	import type { Tab } from '$lib/tabs/types';
	import {
		getApplet,
		getAppletLog,
		getAppletPages,
		getPage,
		type AppletPage,
		runApplet,
		messageApplet,
		markAppletSeen,
		patchApplet,
		type Applet,
		type AppletLogEntry
	} from '$lib/api/client';
	import { appletGlyph, describeTriggers, failureReason, relativeTime, runFix, runLine } from '$lib/applets/palette';
	import { formatMicrosPrecise } from '$lib/utils/currency';
	import SiteSwitch from '$lib/components/applets/SiteSwitch.svelte';
	import FaceFrame from '$lib/components/applets/FaceFrame.svelte';
	import { readAddress } from '$lib/applets/routes';
	import { homeOf, isPlainSite, optionsOf, pageOf } from '$lib/applets/kind';
	import { isLate, problemOf, sentence } from '$lib/applets/standing';
	import AtlasIcon from '$lib/components/sidebar/AtlasIcon.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { sourcesStore } from '$lib/stores/sources.svelte';
	import { appletsStore } from '$lib/stores/applets.svelte';
	import { attention } from '$lib/stores/attention.svelte';
	import { explainRunError } from '$lib/sources/run-errors';
	import { usePageActions, usePageStatus } from '$lib/stores/paneActions.svelte';
	import { SLOTS } from '$lib/stores/modelSlots.svelte';
	import { pagesStore } from '$lib/stores/pages.svelte';
	import { inNewTab } from '$lib/utils/newActions';
	import { appletBlockText } from '$lib/document/applet';
	import { toast } from 'svelte-sonner';

	/**
	 * An applet's home opens on its results: its newest page with every page
	 * beside it, its dashboard live, or what its last runs did. The frame
	 * around them is the same for every applet: name, schedule and where the
	 * work goes, the switch, Conversation, Info and More.
	 *
	 * Options (`/options`) holds Run history and Technical details, each
	 * opening in place. `?panel=history` and `?panel=details` open Options with
	 * that one open, which is where links to its run history land.
	 */
	let { tab }: { tab: Tab; active: boolean } = $props();

	// On the desktop the applet's name is in the tab's action toolbar and its
	// controls sit at the toolbar's end; the phone keeps both in the header.
	const toolbar = usePageActions(() => headActions);

	// An applet with a prompt runs it on a model slot (applet_runner.rs),
	// and the toolbar names which. A code applet gets no mark: some call a
	// model themselves (transcription, the day summary), and the applet
	// record does not say which.
	usePageStatus(() => {
		if (!action?.agent) return null;
		const asked = typeof action.config?.model_slot === 'string' ? action.config.model_slot : 'lite';
		const slot = SLOTS.find((s) => s.key === (asked === 'chat' ? 'standard' : asked)) ?? SLOTS.find((s) => s.key === 'lite');
		const name = slot ? `${slot.mark[0].toUpperCase()}${slot.mark.slice(1)} model` : 'Background model';
		return {
			label: name,
			tip: `Its prompt runs on your ${name.toLowerCase()}, with what it was written to read.`,
		};
	});

	let action = $state<Applet | null>(null);
	const address = $derived(readAddress(tab.route));
	// An address that shows only a name can mean one you made or one that
	// came with the server. Once one of them has loaded, it is the applet.
	const loaded = $derived(action && (action.id === address?.id || action.id === address?.otherId) ? action : null);
	const appletId = $derived(loaded?.id ?? address?.id ?? null);
	// A tab can move to another applet's address without being rebuilt. The
	// one it showed is dropped at once, so the page says it is loading, or
	// that it failed, and never draws the earlier applet under the new address.
	$effect(() => {
		if (action && !loaded) {
			// Everything the page held for the earlier applet goes with it, or
			// the new one would show the earlier one's runs, pages and failure
			// until its own arrive.
			action = null;
			log = [];
			pages = [];
			selectedId = null;
			pageContent = null;
			draft = '';
			busy = false;
			err = null;
			sharing = false;
			deleting = false;
			stopPolling();
		}
	});
	const asked = $derived(address?.open ?? null);
	// A server task is one page: when it runs, how its runs went, and its
	// technical details. A second side would list the same runs again.
	const onePage = $derived(action?.kind === 'server_task');
	// A site that only shows something has nothing to run, so no switch and
	// no Options side in its toolbar. Its More menu still reaches Options.
	const plain = $derived(action ? isPlainSite(action) : false);
	const inInfo = $derived(address?.side === 'options' || onePage);

	function showInfo(open: boolean) {
		if (!loaded) return;
		windowShellStore.retarget(tab.id, open ? optionsOf(loaded) : pageOf(loaded), loaded.name);
	}

	// A tab saved under an earlier address keeps working, and takes today's.
	// Once the applet has loaded, the address also starts with the word for
	// what it is: a site that came with the server opens under /site.
	$effect(() => {
		if (!address) return;
		// A task of the assistant's that repeats shows in Tasks. This page is
		// only its options, so its own address opens the task: a pin or a
		// link from before it had a task still lands on it.
		if (loaded && address.side === 'home' && homeOf(loaded) !== pageOf(loaded)) {
			windowShellStore.retarget(tab.id, homeOf(loaded), loaded.name);
			return;
		}
		const now = !loaded ? address.route : address.side === 'options' ? optionsOf(loaded, address.open ?? undefined) : pageOf(loaded);
		if (tab.route !== now) windowShellStore.updateTab(tab.id, { route: now });
	});

	let historyOpen = $state(false);
	let technicalOpen = $state(false);
	$effect(() => {
		if (asked === 'history') historyOpen = true;
		if (asked === 'details') technicalOpen = true;
	});

	let log = $state<AppletLogEntry[]>([]);
	let loading = $state(false);
	let busy = $state(false);
	let err = $state<string | null>(null);
	let sharing = $state(false);
	let deleting = $state(false);


	// The pages its runs wrote, newest first, and the one open.
	let pages = $state<AppletPage[]>([]);
	let selectedId = $state<string | null>(null);
	let pageContent = $state<string | null>(null);
	const selectedPage = $derived(pages.find((p) => p.page_id === selectedId) ?? pages[0] ?? null);
	$effect(() => {
		const id = selectedPage?.page_id;
		if (!id) return;
		pageContent = null;
		getPage(id)
			.then((p) => {
				if (selectedPage?.page_id === id) pageContent = p.content;
			})
			.catch(() => {
				if (selectedPage?.page_id === id) pageContent = '';
			});
	});

	// Where its work goes, by the same rule as the icon and the table's Goes
	// to, so the three can't disagree.
	const made = $derived.by((): 'pages' | 'dashboard' | 'chat' | null => {
		const glyph = action ? appletGlyph(action) : null;
		if (glyph === 'pages') return 'pages';
		if (glyph === 'dashboard') return 'dashboard';
		if (glyph === 'chats') return 'chat';
		return null;
	});

	function openPage(id: string) {
		windowShellStore.openTabFromRoute(`/page/${id}`, { focusExisting: true });
	}

	/** "Today at 7:00", "Yesterday at 7:00", "Mon 5 Oct at 7:00". */
	function when(iso: string): string {
		const d = new Date(iso);
		const time = d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
		return `${dayLabel(iso)} at ${time}`;
	}

	function dayLabel(iso: string): string {
		const d = new Date(iso);
		const today = new Date();
		const yesterday = new Date(today);
		yesterday.setDate(today.getDate() - 1);
		if (d.toDateString() === today.toDateString()) return 'Today';
		if (d.toDateString() === yesterday.toDateString()) return 'Yesterday';
		return d.toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short' });
	}


	// The ids the address can mean, as one string, so that an address which
	// only changes its spelling does not start a second load.
	const askedIds = $derived(address ? [address.id, address.otherId].filter(Boolean).join(' ') : '');
	$effect(() => {
		if (!askedIds || loaded) return;
		void load(askedIds.split(' '));
	});

	/** The applet an address names. The list says which id exists; without it, each is asked for in turn. */
	async function firstFound(ids: string[]): Promise<Applet> {
		const known = ids.find((id) => appletsStore.list.some((a) => a.id === id));
		let last: unknown = new Error('Your server has nothing at this address.');
		for (const id of known ? [known] : ids) {
			try {
				return await getApplet(id);
			} catch (e) {
				last = e;
			}
		}
		throw last;
	}

	// Each load is numbered, and only the newest may change the page: an
	// earlier one that answers late, or fails late, is for an applet the tab
	// has moved away from, or is older news.
	let loadSeq = 0;
	async function load(ids: string[]) {
		// The poll after a run can ask for an applet the tab no longer shows.
		const here = readAddress(tab.route);
		if (here && !ids.some((i) => i === here.id || i === here.otherId)) return;
		const seq = ++loadSeq;
		const current = () => seq === loadSeq;
		loading = true;
		err = null;
		try {
			// The applet loads on its own. Its log and its pages are weaker
			// requests: one of them failing must not blank the page.
			const a = await firstFound(ids);
			if (!current()) return;
			const id = a.id;
			action = a;
			windowShellStore.updateTab(tab.id, { label: a.name });
			// Opening the page is reading what it made, so its "new" Inbox
			// item goes. A failed write only leaves the item up.
			void markAppletSeen(id)
				.then(() => attention.refresh())
				.catch(() => {});
			const [l, p] = await Promise.allSettled([getAppletLog(id), getAppletPages(id)]);
			if (!current()) return;
			log = l.status === 'fulfilled' ? l.value : [];
			pages = p.status === 'fulfilled' ? p.value : [];
		} catch (e) {
			if (current()) err = e instanceof Error ? e.message : String(e);
		} finally {
			if (current()) loading = false;
		}
	}


	const chatId = $derived.by(() => {
		const id = action?.config?.chat_id;
		return typeof id === 'string' && id ? id : null;
	});

	function openConversation() {
		if (!chatId || !action) return;
		windowShellStore.openAside({
			type: 'chat',
			label: action.name,
			route: `/chat/${chatId}`,
			icon: 'atlas:applets'
		});
	}

	// "Run now" fires `trigger = "manual"`, which the runner refuses unless the
	// applet lists it, so it's offered only where it can work.
	const canRunNow = $derived(
		Boolean(action?.triggers?.includes('manual')) && Boolean(action?.enabled) && !action?.archived_at
	);

	/** Whether the More menu has anything in it; a system site with no face and no manual run has nothing. */
	const hasMore = $derived(
		!!action && (canRunNow || (plain && !inInfo) || action.has_face || action.owner !== 'system')
	);

	// The collector's current self-report, for pinning a failed run's bare
	// "Permission denied" to a named macOS permission (sources/run-errors.ts).
	$effect(() => {
		if (action?.device_id) void sourcesStore.load();
	});
	const collectorDenied = $derived(
		action?.device_id
			? (sourcesStore.connections.find((c) => c.id === action?.device_id)?.denied ?? [])
			: []
	);

	// A run is detached: the POST returns as soon as the row exists and the
	// agent keeps going. Poll while anything is running, and stop the moment
	// nothing is. Bounded so a wedged run can't leave a timer chain going.
	const POLL_MS = 1500;
	const POLL_MAX = 40; // ~60s, past which a run is not "just finishing"
	let pollTimer: ReturnType<typeof setTimeout> | null = null;
	let pollsLeft = 0;

	function stopPolling() {
		if (pollTimer) clearTimeout(pollTimer);
		pollTimer = null;
		pollsLeft = 0;
	}

	function pollSoon() {
		if (pollTimer) clearTimeout(pollTimer);
		if (pollsLeft <= 0) return;
		pollTimer = setTimeout(async () => {
			pollsLeft -= 1;
			const id = action?.id;
			if (!id) return;
			const fresh = await getAppletLog(id).catch(() => log);
			// The tab moved to another applet while this was asked.
			if (action?.id !== id) return;
			log = fresh;
			if (log.some((e) => e.status === 'running')) {
				pollSoon();
			} else {
				stopPolling();
				// The run may have finished the applet, or spent something.
				await load([id]);
			}
		}, POLL_MS);
	}

	function watchForResult() {
		pollsLeft = POLL_MAX;
		pollSoon();
	}

	// Leaving the page, or switching applets, must not leave a chain running.
	$effect(() => {
		void appletId;
		return stopPolling;
	});

	// The switch is the one thing every applet's page offers, so it sits in
	// the header rather than in a card below the work.
	let saving = $state(false);
	async function setEnabled(enabled: boolean) {
		if (!action) return;
		saving = true;
		err = null;
		try {
			// Turning a finished applet on clears `archived_at` on the server:
			// there is no "on and finished" state.
			action = await patchApplet(action.id, { enabled });
			void appletsStore.load();
		} catch (e) {
			err = e instanceof Error ? e.message : String(e);
		} finally {
			saving = false;
		}
	}

	async function runNow() {
		if (!action) return;
		busy = true;
		err = null;
		try {
			await runApplet(action.id);
			log = await getAppletLog(action.id).catch(() => log);
			watchForResult();
		} catch (e) {
			err = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
		}
	}

	// The message wake: a composer on the home, so "I had eggs" goes to the
	// applet and "make it weekly" goes to its prompt, and the two can't be
	// confused.
	let draft = $state('');
	let sending = $state(false);
	const canMessage = $derived(Boolean(action?.triggers?.includes('message')) && !action?.archived_at);
	// Messaging an applet that's off reaches `prepare_run`, which reports it
	// as not found, so the composer waits for the switch.
	const canSend = $derived(canMessage && Boolean(action?.enabled));

	async function send() {
		const text = draft.trim();
		if (!action || !text) return;
		sending = true;
		err = null;
		try {
			await messageApplet(action.id, text);
			draft = '';
			log = await getAppletLog(action.id).catch(() => log);
			watchForResult();
		} catch (e) {
			err = e instanceof Error ? e.message : String(e);
		} finally {
			sending = false;
		}
	}

	// The newest run that said something, for the home's body when the applet
	// has no face. The log is newest first.
	const lastEntry = $derived(log[0] ?? null);
	const failedNow = $derived(lastEntry?.status === 'error' ? lastEntry : null);
	const failure = $derived(failedNow?.error ? explainRunError(failedNow.error, collectorDenied) : null);

	// A run more than an hour late, by the rule every list uses.
	const overdue = $derived(action ? isLate(action) : false);

	// What went wrong, said once, where the missing result would be. It has
	// no final period: the sentence above a site adds one, the row doesn't.
	const problem = $derived(Boolean(failedNow || overdue));
	const problemText = $derived(
		failedNow
			? failure
				? `${failure.title}. ${failure.remedy}`.replace(/\.$/, '')
				: failedNow.error
					? failureReason(failedNow.error)
					: 'The run failed'
			: overdue && action
				? (problemOf(action) ?? "Hasn't run yet")
				: null
	);
	const missedWhen = $derived(failedNow?.last_at ?? (overdue ? (action?.next_due_at ?? null) : null));
	// Reconnect when the sign-in lapsed; otherwise another try is the fix.
	const fix = $derived(failedNow ? runFix(failedNow.error ?? null) : null);
	function openFix() {
		if (fix) windowShellStore.openTabFromRoute(fix.href, { focusExisting: true });
	}

	/** "Tuesday, 6 October". */
	function longDay(iso: string): string {
		return new Date(iso).toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' });
	}

	// A list of what its runs produced: a conversation applet's results, or
	// for one that makes nothing to show, what each run did. The failure the
	// row above names isn't repeated.
	const results = $derived(
		made === 'chat'
			? log.filter((e) => e.status === 'success' && e.summary).slice(0, 8)
			: log.filter((e) => e !== failedNow).slice(0, 7)
	);

	const nextRunText = $derived.by(() => {
		if (!action || action.archived_at) return 'Finished';
		if (!action.enabled) return 'Off';
		if (!action.next_due_at) return describeTriggers(action);
		return relativeTime(action.next_due_at);
	});
	// The week's cost comes with the applet list, not with one applet.
	const costText = $derived.by(() => {
		if (!appletsStore.loaded) return '…';
		const m = appletsStore.list.find((a) => a.id === action?.id)?.spend_week_micros;
		// null means the server couldn't read it, which is not the same as free.
		if (m === null || m === undefined) return "Couldn't read it";
		if (m === 0) return 'Nothing this week';
		if (m < 100) return 'Under a cent this week';
		return `${formatMicrosPrecise(m)} this week`;
	});

	const status = $derived.by(() => {
		if (!action) return '';
		if (action.archived_at) return `Finished ${new Date(action.archived_at).toLocaleDateString()}`;
		// Off keeps its schedule in view: it's what turning it back on brings back.
		if (!action.enabled) return `Off · ${describeTriggers(action)}`;
		return describeTriggers(action);
	});

	// A new page that starts with this site, opened in a tab beside this one.
	// A page that already exists takes a site from its own Site block.
	let addingToPage = false;
	async function addToNewPage() {
		if (!action || addingToPage) return;
		addingToPage = true;
		try {
			const page = await pagesStore.createNewPage(action.name, undefined, appletBlockText(action.id));
			inNewTab()(`/page/${page.id}`, page.title);
		} catch {
			toast.error("Your server couldn't make the page", { description: 'Nothing changed. Try again' });
		} finally {
			addingToPage = false;
		}
	}

	function openMore(e: MouseEvent) {
		if (!action) return;
		const a = action;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const items: ContextMenuItem[] = [];
		if (canRunNow) {
			items.push({ id: 'run', label: 'Run now', icon: 'mynaui:play', action: () => void runNow() });
		}
		if (plain && !inInfo) {
			items.push({ id: 'options', label: 'Options', icon: 'mynaui:cog', action: () => showInfo(true) });
		}
		if (a.has_face) {
			items.push({
				id: 'add-to-page',
				label: 'Add to a new page',
				icon: 'atlas:pages',
				action: () => void addToNewPage()
			});
			items.push({
				id: 'share',
				label: 'Share',
				icon: 'mynaui:share',
				action: () => {
					sharing = true;
				}
			});
		}
		if (a.owner !== 'system') {
			items.push({
				id: 'delete',
				label: 'Delete',
				icon: 'mynaui:trash',
				variant: 'destructive',
				dividerBefore: items.length > 0,
				action: () => {
					deleting = true;
				}
			});
		}
		contextMenu.show({ x: rect.left, y: rect.bottom + 4 }, items);
	}

	const width = usePageWidth(() => 'medium');
</script>

{#snippet headActions()}
	{#if action}
		{#if chatId}
			<!-- A word with the icon: a speech bubble alone didn't say you
			     can tell it things or change it there. -->
			<Button variant="ghost" icon="mynaui:message" onclick={openConversation}>Chat</Button>
		{/if}
		{#if !onePage && !plain}
			<SiteSwitch tabId={tab.id} applet={action} showing={inInfo ? 'options' : 'site'} />
		{/if}
		{#if hasMore}
			<IconButton icon="mynaui:dots" label="More" haspopup="menu" onclick={openMore} />
		{/if}
		{#if plain}
			<!-- Nothing runs, so there is nothing to switch. -->
		{:else if action.archived_at}
			<Button variant="secondary" onclick={() => setEnabled(true)} disabled={saving}>
				Turn back on
			</Button>
		{:else}
			<Switch checked={action.enabled} label="Run it" disabled={saving} onchange={(next) => setEnabled(next)} />
		{/if}
	{/if}
{/snippet}

{#snippet fixAction()}
	{#if fix}
		<TextAction inline onclick={openFix}>{fix.label}</TextAction>
	{:else if canRunNow}
		<TextAction inline onclick={runNow} disabled={busy}>{failedNow ? 'Retry' : 'Run now'}</TextAction>
	{/if}
{/snippet}

{#snippet problemRow()}
	<li class="result missing">
		<span class="result-text">
			{#if missedWhen}<span class="result-when">{longDay(missedWhen)}</span>{/if}
			<span class="failed">{problemText}</span>
		</span>
		{#if fix}
			<Button variant="primary" onclick={openFix}>{fix.label}</Button>
		{:else if canRunNow}
			<TextAction onclick={runNow} disabled={busy}>{failedNow ? 'Retry' : 'Run now'}</TextAction>
		{/if}
	</li>
{/snippet}

<div class="applet-home" class:bleed={!!action?.has_face && !inInfo}>
	{#if loading && !action}
		<p class="state">Loading…</p>
	{:else if err && !action}
		<p class="state error-msg">{err}</p>
	{:else if action?.has_face && !inInfo}
		<!-- A site with a view: the view fills the page, and what it needs
		     from you is one sentence above it. -->
		{#if !toolbar.inToolbar}
			<div class="head-actions bar">{@render headActions()}</div>
		{/if}
		{#if problem}
			<p class="needs">
				<span>{sentence(problemText ?? '')}</span>
				{#if fix}
					<Button variant="primary" onclick={openFix}>{fix.label}</Button>
				{:else if canRunNow}
					<TextAction onclick={runNow} disabled={busy}>{failedNow ? 'Retry' : 'Run now'}</TextAction>
				{/if}
			</p>
		{/if}
		{#if err}
			<p class="needs"><span class="error-msg">{err}</span></p>
		{/if}
		<FaceFrame appletId={action.id} height="100%" />
	{:else if action}
		<div style:max-width={width.css} class="measure">
			{#if inInfo}
				<div class="narrow">
					{#if err}
						<p class="error-msg">{err}</p>
					{/if}
					<header class="head sub">
						<!-- The desktop's toolbar holds the Site / Options switch. A
						     phone has no toolbar, and a plain site has no switch, so
						     each gets a way back here. A server task has one page and
						     nothing to go back to. -->
						{#if !onePage && ((!toolbar.inToolbar && !action.has_face) || plain)}
							<button type="button" class="backlink" onclick={() => showInfo(false)}>
								<Icon icon="mynaui:arrow-left" width="14" />
								{action.name}
							</button>
						{:else if !toolbar.inToolbar}
							<div class="head-actions">{@render headActions()}</div>
						{/if}
						{#if !onePage}
							<h1 class="title">Options</h1>
						{:else if !toolbar.inToolbar}
							<h1 class="title">{action.name}</h1>
						{/if}
						{#if action.description}<p class="status">{action.description}</p>{/if}
					</header>
					{#if problem && (fix || canRunNow)}
						<!-- What went wrong, with the fix beside it. The run history
						     row below then names its runs instead of saying it again. -->
						<p class="needs-line">
							<span>{sentence(problemText ?? '')}</span>
							{@render fixAction()}
						</p>
					{/if}
					<Card list>
						<div class="fact"><span>When it runs</span><span class="fact-value">{describeTriggers(action)}</span></div>
						<div class="fact"><span>Next run</span><span class="fact-value">{nextRunText}</span></div>
						<div class="fact"><span>Cost</span><span class="fact-value">{costText}</span></div>
					</Card>
					<AppletInfo
						bind:action
						bind:historyOpen
						bind:technicalOpen
						label={problem && (fix || canRunNow) ? 'Its last runs' : undefined}
					>
						{#snippet history()}
							{#if action}<RunHistory {log} {collectorDenied} />{/if}
						{/snippet}
						{#snippet technical()}
							{#if action}
								<AppletSettings
									bind:action
									onRenamed={(name) => windowShellStore.updateTab(tab.id, { label: name })}
								/>
							{/if}
						{/snippet}
					</AppletInfo>
				</div>
			{:else}
				<header class="head">
					<span class="glyph" aria-hidden="true"><AtlasIcon name={appletGlyph(action)} size={20} bare /></span>
					<div class="title-block">
						{#if !toolbar.inToolbar}<h1 class="title">{action.name}</h1>{/if}
						<p class="status">{status}</p>
					</div>
					<!-- One title block, the icons centred on it, the switch last. -->
					{#if !toolbar.inToolbar}
						<div class="head-actions">{@render headActions()}</div>
					{/if}
				</header>

				{#if err}
					<p class="error-msg">{err}</p>
				{/if}

				<!-- Its results, with All pages beside them for one that writes
				     pages. A failure shows where its result is missing, with the
				     fix that fits. -->
				<div class="body" class:with-side={made === 'pages'}>
					<div class="results">
						{#if made === 'pages'}
							{#if selectedPage}
								<article class="page">
									<h2 class="page-title">{selectedPage.title}</h2>
									<p class="page-by">
										Written by {action.name}, {when(selectedPage.written_at)} ·
										<TextAction inline onclick={() => openPage(selectedPage.page_id)}>Open page</TextAction>
									</p>
									{#if pageContent === null}
										<p class="empty">Loading…</p>
									{:else}
										<div class="page-body"><Markdown content={pageContent} variant="article" /></div>
									{/if}
								</article>
							{:else}
								<p class="empty">No pages yet. Its pages show here after it writes one.</p>
							{/if}
						{:else}
							{#if problem}
								<ul class="result-list" role="list">{@render problemRow()}</ul>
							{/if}
							{#if made === 'dashboard'}
								<p class="empty">No dashboard yet. It's set to make one and hasn't yet.</p>
							{:else if results.length > 0}
								<section>
									<h2 class="list-head">{made === 'chat' ? 'Results' : 'Recent runs'}</h2>
									<ul class="result-list" role="list">
										{#each results as e (e.run_id ?? e.last_at)}
											<li class="result">
												<span class="result-text">
													{#if e.last_at}<span class="result-when">{longDay(e.last_at)}</span>{/if}
													<span class:failed={e.status === 'error'}>{made === 'chat' ? e.summary : runLine(e)}</span>
												</span>
											</li>
										{/each}
									</ul>
								</section>
							{:else if !problem}
								<p class="empty">
									{action.enabled ? 'Nothing yet. Its results show here after it runs.' : "It's off, so it hasn't run yet."}
								</p>
							{/if}
						{/if}
					</div>

					{#if made === 'pages'}
						<nav class="page-list" aria-label={`Pages ${action.name} wrote`}>
							<h2 class="list-head">All pages</h2>
							{#if problem}
								<div class="page-item missing" title={problemText ?? undefined}>
									<span class="page-item-title">{missedWhen ? longDay(missedWhen) : 'Its last run'}</span>
									<span class="page-item-when">
										{failedNow ? "Wasn't written" : "Hasn't run"}{#if fix || canRunNow}{' · '}{@render fixAction()}{/if}
									</span>
								</div>
							{/if}
							{#each pages as p (p.page_id)}
								<button
									type="button"
									class="page-item"
									aria-current={p.page_id === selectedPage?.page_id}
									onclick={() => (selectedId = p.page_id)}
								>
									<span class="page-item-title">{p.title}</span>
									<span class="page-item-when">{when(p.written_at)}</span>
								</button>
							{/each}
						</nav>
					{/if}
				</div>

				{#if canMessage}
					<form
						class="composer"
						onsubmit={(e) => {
							e.preventDefault();
							void send();
						}}
					>
						<input
							type="text"
							bind:value={draft}
							disabled={sending || !canSend}
							placeholder={canSend ? `Tell ${action.name} something…` : 'Turn it on to send it anything'}
						/>
						<Button variant="primary" onclick={send} disabled={sending || !canSend || !draft.trim()}>
							{sending ? 'Sending…' : 'Send'}
						</Button>
					</form>
				{/if}
			{/if}
		</div>
	{/if}
	<!-- Outside the branches above: the More menu opens these from a site's
	     view as well as from its options. -->
	{#if action}
		<DeleteAppletModal {action} bind:open={deleting} onDeleted={() => windowShellStore.closeTab(tab.id)} />
		{#if action.has_face}
			<ShareSheet open={sharing} producer={{ kind: 'applet', id: action.id }} onClose={() => (sharing = false)} />
		{/if}
	{/if}
</div>

<style>
	.applet-home {
		height: 100%;
		overflow-y: auto;
		padding: 40px 48px 64px;
	}
	@container (max-width: 640px) {
		.applet-home {
			padding: 24px 16px 48px;
		}
	}
	/* A site's view fills the pane, so the frame drops its own border. */
	.applet-home.bleed {
		display: flex;
		flex-direction: column;
		padding: 0;
		overflow: hidden;
	}
	.applet-home.bleed :global(iframe.face-frame) {
		flex: 1;
		min-height: 0;
		border: none;
		border-radius: 0;
	}
	.bar {
		justify-content: center;
		padding: 8px 16px;
	}
	.needs-line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		margin: 0;
		font-size: 14px;
		color: var(--color-foreground-muted);
	}
	.needs {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		margin: 0;
		padding: 8px 24px;
		border-bottom: 1px solid var(--color-border);
		font-size: 14px;
	}
	.measure {
		margin: 0 auto;
		display: flex;
		flex-direction: column;
		gap: 24px;
	}
	.state {
		text-align: center;
		color: var(--color-foreground-subtle);
		font-size: 14px;
	}

	.head {
		display: flex;
		align-items: center;
		gap: 16px;
		padding-bottom: 16px;
		border-bottom: 1px solid var(--color-border);
	}
	.glyph {
		width: 40px;
		height: 40px;
		flex: none;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		border-radius: var(--radius-xl);
		background: color-mix(in srgb, var(--color-foreground) 6%, transparent);
		color: var(--color-foreground-muted);
	}
	.title-block {
		flex: 1;
		min-width: 0;
	}
	.title {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--md-h2-size);
		line-height: 1.25;
	}
	.status {
		margin: 4px 0 0;
		font-size: 13px;
		color: var(--color-foreground-muted);
	}
	.head-actions {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
	}
	.head-actions :global(.switch) {
		margin-left: 8px;
	}

	.list-head {
		margin: 0 0 8px;
		font-family: var(--font-sans);
		font-size: 13px;
		font-weight: 500;
		color: var(--color-foreground-muted);
	}

	/* Info: one narrow column, like a sheet laid on the applet. */
	.narrow {
		width: 100%;
		max-width: 640px;
		margin: 0 auto;
		display: flex;
		flex-direction: column;
		gap: 24px;
	}
	.backlink {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		margin-bottom: 16px;
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: 13px;
		color: var(--color-foreground-muted);
		cursor: pointer;
	}
	.backlink:hover {
		color: var(--color-foreground);
	}
	.head.sub {
		flex-direction: column;
		gap: 4px;
		align-items: flex-start;
	}

	/* Results, and beside them All pages. */
	.body.with-side {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 264px;
		gap: 32px;
		align-items: start;
	}
	@container (max-width: 720px) {
		.body.with-side {
			grid-template-columns: 1fr;
		}
	}
	.results {
		display: flex;
		flex-direction: column;
		gap: 24px;
		min-width: 0;
	}

	.fact {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		min-height: 40px;
		padding: 8px 16px;
		font-size: 14px;
	}
	.fact + .fact {
		border-top: 1px solid var(--color-border);
	}
	.fact-value {
		color: var(--color-foreground-muted);
		text-align: right;
	}

	/* A list of results, one line each, failures where they happened. */
	.result-list {
		list-style: none;
		margin: 0;
		padding: 0;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
	}
	.result {
		display: flex;
		align-items: center;
		gap: 16px;
		min-height: 48px;
		padding: 12px 16px;
	}
	.result + .result {
		border-top: 1px solid var(--color-border);
	}
	.result-text {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 14px;
		line-height: 1.5;
	}
	.result-when {
		font-size: 12px;
		color: var(--color-foreground-muted);
	}
	.failed {
		color: var(--color-error);
	}
	.page-title {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 36px;
		line-height: 1.15;
	}
	.page-by {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 8px 0 16px;
		font-size: 13px;
		color: var(--color-foreground-muted);
	}
	.page-body {
		max-width: 40em;
	}
	.page-list {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.page-item {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: 8px 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		text-align: left;
		font: inherit;
		cursor: pointer;
		color: var(--color-foreground);
	}
	.page-item:hover {
		background: color-mix(in srgb, var(--color-foreground) 4%, transparent);
	}
	.page-item[aria-current='true'] {
		background: color-mix(in srgb, var(--color-foreground) 7%, transparent);
	}
	/* A row, so sans; the page's own title above stays serif. */
	.page-item-title {
		font-size: 14px;
	}
	.page-item.missing {
		cursor: default;
	}
	.page-item.missing .page-item-title,
	.page-item.missing .page-item-when {
		color: var(--color-error);
	}
	.page-item-when {
		font-size: 12px;
		color: var(--color-foreground-muted);
	}

	/* What its last runs did, one line each. */
	.empty {
		margin: 0;
		font-size: 15px;
		color: var(--color-foreground-muted);
	}

	.composer {
		display: flex;
		gap: 8px;
	}
	.composer input {
		flex: 1;
		min-width: 0;
		font: inherit;
		font-size: 14px;
		padding: 8px 12px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		color: var(--color-foreground);
	}
	.error-msg {
		margin: 0;
		font-size: 13px;
		color: var(--color-error);
	}
</style>
