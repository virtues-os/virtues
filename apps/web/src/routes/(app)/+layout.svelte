<script lang="ts">
	import { KEYED_PINS, openPin } from "$lib/pins/pinView";
	import "../../app.css";
	import { Toaster, toast } from "svelte-sonner";
	import "$lib/icons"; // Pre-load all icons
	import { UnifiedSidebar } from "$lib/components/sidebar";
	import { SplitContainer } from "$lib/components/tabs";
	import WindowHeader from "$lib/components/tabs/WindowHeader.svelte";
	import TabStrip from "$lib/components/tabs/TabStrip.svelte";
	import { tabList } from "$lib/tabs/tabList.svelte";
	import { closeStripTab, openNewTab, openWebFromClick } from "$lib/tabs/opening";
	import MobileShell from "$lib/components/mobile/MobileShell.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { ContextMenuProvider } from "$lib/components/contextMenu";
	import { listenForWebLinks } from "$lib/utils/webLinks";
	import { voice } from "$lib/voice/voice.svelte";
	import SearchModal from "$lib/components/sidebar/SearchModal.svelte";
	import { search } from "$lib/stores/search.svelte";
	import DialogHost from "$lib/components/DialogHost.svelte";
	import { newTaskDialog } from "$lib/stores/newTask.svelte";
	import { newProjectDialog } from "$lib/stores/newProject.svelte";
	import { feedbackDialog } from "$lib/stores/feedback.svelte";
	import TooltipLayer from "$lib/components/TooltipLayer.svelte";
	import { FloatingContent } from "$lib/floating";
	import { linkEditor } from "$lib/stores/linkEditor.svelte";
	import { iconPickerStore } from "$lib/stores/iconPicker.svelte";
	import { chatSessions } from "$lib/stores/chatSessions.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { chatInstances } from "$lib/stores/chatInstances.svelte";
	import { isTemporaryRoute } from "$lib/components/chat/state/chatRoute";
	import { identityOf } from "$lib/refs/identity.svelte";
	import { pinsStore } from "$lib/stores/pins.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import { installRevalidate } from "$lib/stores/revalidate";
	import { subscriptionStore } from "$lib/stores/subscription.svelte";
	import { setupStateStore } from "$lib/stores/setupState.svelte";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import { appOpening } from "$lib/stores/appOpening";
	import { MAIN_HEADER_PX, sidebarState } from "$lib/stores/sidebarState.svelte";
	import { pageDisplay } from "$lib/stores/pageDisplay.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import { startProjectTime } from "$lib/projects/timeTracker.svelte";
	import { onMount, onDestroy, untrack } from "svelte";
	import { markStartup } from "$lib/perf/startup";
	import { createAIContext } from "@ai-sdk/svelte";
	import { initTheme } from "$lib/utils/theme";
	import { goto } from "$app/navigation";
	import { page } from "$app/stores";
	import type { Snippet } from "svelte";

	import { installClientHeader, setShellAppVersion } from "$lib/build";
	import {
		otaCheckNow,
		bundleUpdateReady,
		shellIdentity,
		canDictate,
		canOpenInspector,
		openInspector,
		onOpenRoute,
	} from "$lib/tauri/bridge";
	import { beginDictation, endDictation, dictationListening } from "$lib/tauri/dictation";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";
	import { canWebPages } from "$lib/tauri/webPages";
	import { webPageId, webPages } from "$lib/stores/webPages.svelte";
	import { modifierHint } from "$lib/stores/modifierHint.svelte";
	import { prefetchConverter } from "$lib/document/converter";
	import { nothingToLose as reloadLosesNothing } from "$lib/tauri/quietReload";
	import { reloadApp } from "$lib/reload";

	// @ts-ignore — Vite compile-time constant (see vite.config.ts + app.d.ts)
	const BUILD_COMMIT: string = __BUILD_COMMIT__;

	// Stamp X-Virtues-Client on box requests so this browser's build shows up on
	// the Devices page (update-manifold Phase 1). Idempotent, SSR-safe.
	installClientHeader();

	// Then enrich it with the native shell's own release (`app=1.0.23`) once
	// the bridge answers. The bundle identity above mirrors the box for a
	// paired desktop, so without this field the Devices page cannot say which
	// APP a device runs — the confusion the version audit traced. Resolves to
	// null in a plain browser; header simply stays app-less there.
	void shellIdentity().then((s) => {
		if (s?.appVersion) setShellAppVersion(s.appVersion);
	});

	// A place that takes a drag claims it by cancelling its own dragover and
	// choosing its own dropEffect. Everywhere else the cursor says no: this
	// listener runs last, and for an unclaimed drag it sets `none`, which the
	// browser treats as a refused drop, so a file let go outside every zone is
	// not opened in the window. The root layout swallows a stray `drop` as a
	// second guard. Hoisted to component scope so onDestroy can remove it.
	/**
	 * Where ⌘D dictates when nothing is focused: the active tab's own text
	 * (a page's editor or a chat's message box), else the visible chat field.
	 * A kept tab's fields are hidden and can't take focus, so they are skipped.
	 */
	function dictationField(): HTMLElement | null {
		const visible = (el: HTMLElement | null) => (el?.checkVisibility() ? el : null);
		const id = windowShellStore.focusedTab?.id;
		const slot = id ? document.querySelector<HTMLElement>(`.tab-slot[data-tab-id="${CSS.escape(id)}"]`) : null;
		const inTab =
			slot &&
			(visible(slot.querySelector<HTMLElement>('#chat-input [contenteditable="true"]')) ??
				visible(slot.querySelector<HTMLElement>('.ProseMirror[contenteditable="true"]')));
		if (inTab) return inTab;
		return (
			[...document.querySelectorAll<HTMLElement>('#chat-input [contenteditable="true"]')].find((el) => visible(el)) ?? null
		);
	}

	function refuseUnclaimedDrag(e: DragEvent) {
		if (e.defaultPrevented) return;
		e.preventDefault();
		if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
	}

	// Foreground OTA check — hoisted to component scope so onDestroy can remove
	// it. `onMount` is async here, so a returned cleanup would never run.
	function checkForNewUi() {
		if (!document.hidden) {
			void otaCheckNow();
			return;
		}
		// Hidden: if the shell has staged a newer UI since this page loaded,
		// reload now, while nobody is looking, and the next time the app is
		// shown it is the new one. One rule on the phone and the Mac (a Mac is
		// almost never relaunched; closing its window only hides it). Only in
		// the app itself: Setup and the recovery screens hold state a reload
		// would lose, like an open Bluetooth link. agents/record/local-ui.md.
		void bundleUpdateReady().then((ready) => {
			if (ready && document.hidden && nothingToLose()) reloadApp();
		});
	}

	/**
	 * Would a reload now cost anything that isn't saved? The staged UI waits
	 * for the next time the app is hidden with nothing at stake
	 * (`quietReload.ts` says what counts, a page's file on its way among it).
	 */
	function nothingToLose(): boolean {
		const tabs = windowShellStore.getAllTabs();
		return reloadLosesNothing({
			temporaryChat: tabs.some((t) => isTemporaryRoute(t.route)),
			replying: chatInstances.debug().some((c) => c.status === "streaming" || c.status === "submitted"),
			talking: voice.state.phase !== "idle" && voice.state.phase !== "ended",
			focused: document.activeElement,
		});
	}

	// Get session expiry from page data
	// Note: children is intentionally not rendered - this app uses a custom tab-based routing system
	const { data, children }: { data: any; children: Snippet } = $props();
	let sessionExpiryTimer: ReturnType<typeof setInterval> | null = null;
	let warningShown = false;

	// Create AI context for synchronized state across Chat instances
	createAIContext();

	// Track initialization state
	let initialized = $state(false);

	/**
	 * Tabs on top: while the sidebar is hidden with the tabs style, the main
	 * view's items are the strip's tabs (TabStrip). Never on the phone.
	 */
	const tabsShown = $derived(initialized && sidebarState.tabsShown && !mobileLayout.isMobile);
	$effect(() => {
		const on = tabsShown;
		// Only the mode drives this; the window state it moves doesn't.
		if (initialized) untrack(() => windowShellStore.setTabsMode(on));
	});
	/** The strip comes down as the sidebar goes, but is simply there when the window opens. */
	let stripMotion = $state(false);

	// Whether the New task, New project or Feedback dialog has opened yet: each loads
	// on its first open (see the markup below).
	let taskDialogUsed = $state(false);
	let projectDialogUsed = $state(false);
	$effect(() => {
		if (newTaskDialog.isOpen) taskDialogUsed = true;
	});
	$effect(() => {
		if (newProjectDialog.isOpen) projectDialogUsed = true;
	});
	let feedbackDialogUsed = $state(false);
	$effect(() => {
		if (feedbackDialog.isOpen) feedbackDialogUsed = true;
	});

	// THE APP OPENING (2026-09-23). Armed by Setup's close just before
	// it hands a new owner into the app; read once, on this first render, so
	// the class is there from the first frame. The ∴ at the left of the header
	// beats — premise, premise, therefore, the same figure the cold open drew
	// — and the panel and the pane settle in. Every other mount opens plainly.
	let opening = $state(appOpening.consume());
	$effect(() => {
		if (!opening) return;
		const t = setTimeout(() => (opening = false), 3000);
		return () => clearTimeout(t);
	});


	// Full-screen focus mode: hide all app chrome (sidebar, tab bars, frame)
	// by toggling a body class that app.css keys off. Driven by the same
	// pageDisplay.focusMode that the editor's dim/typewriter mode uses.
	$effect(() => {
		document.body.classList.toggle("focus-mode", pageDisplay.focusMode);
		return () => document.body.classList.remove("focus-mode");
	});

	// A link to the web opens in the Browser tab or the default browser, in
	// the app on a computer (`webLinks.ts`).
	onMount(() => listenForWebLinks(openWebFromClick));

	// One toast at a time: a new toast replaces the one on screen, so a quick
	// run through the Inbox never leaves a pile behind. Sonner keeps the
	// newest first. `useSonner()` would need the Toaster's context, which only
	// its descendants get, and this layout renders the Toaster itself.
	$effect(() => {
		for (const t of toast.getActiveToasts().slice(1)) toast.dismiss(t.id);
	});
	// The Mac's morning card opens yesterday's page here (src-tauri/src/morning_card.rs).
	onMount(() => {
		let stop: (() => void) | undefined;
		let gone = false;
		void onOpenRoute((route) => windowShellStore.open(route, { focusExisting: true })).then((unlisten) => {
			if (gone) unlisten();
			else stop = unlisten;
		});
		return () => {
			gone = true;
			stop?.();
		};
	});
	// "Hey Virtues" is the iPhone app's, so its listener loads after the first paint.
	onMount(() => {
		let stop: (() => void) | undefined;
		let gone = false;
		void import("$lib/voice/wake").then(({ listenForWake }) => {
			if (!gone) stop = listenForWake();
		});
		return () => {
			gone = true;
			stop?.();
		};
	});

	// Time spent on a project's tabs, for its week (`lib/projects/timeTracker`).
	onMount(() => startProjectTime());

	// Glass catches the light where the pointer is: the glass under it keeps
	// the pointer's place in --lq-x and --lq-y, which its glint is drawn at
	// (`.lq`, app.css). One listener for the whole window.
	//
	// Only glass that draws a glint (a button), and at most once a frame:
	// measuring the glass on every pointer event, right after the last write,
	// forced a style and layout pass per event over the blurred shell. The
	// box is read inside the frame, before the write, so a frame lays out at
	// most once.
	onMount(() => {
		const GLINTS = ':is(button, [role="button"]).lq';
		let glass: HTMLElement | null = null;
		let x = 0;
		let y = 0;
		let frame = 0;
		const draw = () => {
			frame = 0;
			if (!glass?.isConnected) return;
			const box = glass.getBoundingClientRect();
			glass.style.setProperty("--lq-x", `${Math.round(x - box.left)}px`);
			glass.style.setProperty("--lq-y", `${Math.round(y - box.top)}px`);
		};
		const follow = (e: PointerEvent) => {
			glass = (e.target as Element | null)?.closest?.<HTMLElement>(GLINTS) ?? null;
			if (!glass) return;
			x = e.clientX;
			y = e.clientY;
			frame ||= requestAnimationFrame(draw);
		};
		document.addEventListener("pointermove", follow, { passive: true });
		return () => {
			document.removeEventListener("pointermove", follow);
			cancelAnimationFrame(frame);
		};
	});

	// Load chat sessions, workspaces, and initialize theme on mount
	onMount(async () => {
		markStartup("shell-mounted");
		// Boot-ok (confirming this bundle rendered) lives in the ROOT layout,
		// so Setup and the recovery screens confirm too.

		// Ask the shell to look for newer UI whenever we come back to the
		// foreground. The shell also checks at launch, but this app is not
		// relaunched often — the mic session keeps it alive for days — so
		// without this a phone could sit on a stale bundle indefinitely. The
		// check is cheap when there is nothing new (one small GET) and never
		// swaps the bundle underneath the running page; anything it applies
		// takes effect at the next page load, which `checkForNewUi` triggers
		// while the app is hidden. Registers the COMPONENT-SCOPE
		// function above — an identical inner copy used to shadow it here, so
		// onDestroy removed a function that was never registered and the
		// listener leaked per layout mount (audit, minor).
		document.addEventListener("visibilitychange", checkForNewUi);

		document.addEventListener("dragover", refuseUnclaimedDrag);

		// Load global data, and reload it whenever the app comes back into view.
		chatSessions.load();
		pinsStore.load();
		projectStore.load();
		installRevalidate();
		initTheme();
		// The page editor's markdown converter, fetched while the app is idle
		// so a block page rarely waits on it (lib/document/converter.ts).
		prefetchConverter();

		// Initialize workspace store (loads workspaces, tree, and tabs)
		await windowShellStore.init();

		// Handle deep link from URL (e.g., /pages/page_abc123 or /wiki/rome)
		// Note: searchParams.get() already decodes the value, no need for decodeURIComponent
		const urlPath = $page.url.pathname;
		const rightParam = $page.url.searchParams.get("right");
		// Preserve route-level params (e.g. ?page=N for the PDF viewer) —
		// only ?right= belongs to the shell itself.
		const routeParams = new URLSearchParams($page.url.searchParams);
		routeParams.delete("right");
		const routeWithParams =
			routeParams.size > 0 ? `${urlPath}?${routeParams}` : urlPath;
		windowShellStore.handleDeepLink(routeWithParams, rightParam);

		// Enable URL sync for future navigation
		windowShellStore.initUrlSync();

		// Mark as initialized
		initialized = true;
		requestAnimationFrame(() => (stripMotion = true));
		markStartup("shell-ready");

		// Window-level shortcuts. These live here rather than in the sidebar
		// because they're about panes and tabs, and the sidebar isn't mounted on
		// the phone shell.
		//
		// ⌘1-⌘7 open your pins in the sidebar, top to bottom. Holding ⌘
		// shows each pin's number there.
		// Tab cycling takes ⌘⇧[ / ⌘⇧], the browser convention: the side tabs,
		// or in tabs on top the strip's tabs unless you are in the side pane.
		const stepTabs = (direction: 1 | -1) => {
			if (windowShellStore.tabsOn && windowShellStore.focus !== "side") windowShellStore.cycleMainTab(direction);
			else windowShellStore.cycleSideTab(direction);
		};
		// In tabs on top the strip takes a browser's keys; a binding with
		// `when` wins over the sidebar's meaning of the same key.
		const tabsOn = () => windowShellStore.tabsOn;
		shortcuts.register(
			...Array.from({ length: 8 }, (_, i) => ({
				id: `tab.select-${i + 1}`,
				keys: `mod+${i + 1}`,
				label: `Tab ${i + 1}`,
				group: "Tabs",
				when: tabsOn,
				run: () => windowShellStore.selectTabAt(i + 1),
			})),
			{ id: "tab.select-last", keys: "mod+9", label: "Last tab", group: "Tabs", when: tabsOn, run: () => windowShellStore.selectTabAt(9) },
			{ id: "tab.close", keys: "mod+w", label: "Close tab", group: "Tabs", when: tabsOn, run: () => closeStripTab() },
			{ id: "tab.new", keys: "mod+t", label: "New tab", group: "Tabs", when: tabsOn, run: () => openNewTab() },
			{
				id: "tab.list",
				keys: "mod+shift+a",
				label: "Every tab",
				group: "Tabs",
				when: tabsOn,
				run: () => (tabList.open = !tabList.open),
			},
			// Ctrl-Tab is `ctrl+tab` on an Apple keyboard and `mod+tab`
			// elsewhere, where Ctrl is the accelerator. Each chord matches
			// only on its own keyboards.
			...(["ctrl", "mod"] as const).flatMap((key) => [
				{ id: `tab.strip-next-${key}`, keys: `${key}+tab`, label: "Next tab", group: "Tabs", when: tabsOn, run: () => windowShellStore.cycleMainTab(1) },
				{ id: `tab.strip-previous-${key}`, keys: `${key}+shift+tab`, label: "Previous tab", group: "Tabs", when: tabsOn, run: () => windowShellStore.cycleMainTab(-1) },
			]),
		);
		shortcuts.register(
			...Array.from({ length: KEYED_PINS }, (_, i) => ({
				id: `pin.open-${i + 1}`,
				keys: `mod+${i + 1}`,
				label: `Open pin ${i + 1}`,
				group: "Window",
				run: () => {
					const pin = pinsStore.pins[i];
					if (pin) openPin(pin);
				},
			})),
			{
				id: "tab.next",
				keys: "mod+shift+]",
				label: "Next tab",
				group: "Window",
				run: () => stepTabs(1),
			},
			{
				id: "tab.previous",
				keys: "mod+shift+[",
				label: "Previous tab",
				group: "Window",
				run: () => stepTabs(-1),
			},
			// The side pane's toggle at the main header's end: a closed
			// pane opens again on its tabs, and an empty one on a new chat.
			{
				id: "side.toggle",
				keys: "mod+\\",
				label: "Show or hide the side pane",
				group: "Window",
				run: () => windowShellStore.toggleSidePane(),
			},
		);

		// ⌥⇧⌘I opens Web Inspector in the Mac app, release builds included,
		// so a slow page can be recorded where it is slow.
		// ⌘T opens a new web page in the Mac app (stores/webPages), and ⌘Y one
		// that shows your history, as every new web page does.
		void canWebPages().then((yes) => {
			if (!yes) return;
			webPages.available = true;
			webPages.start();
			shortcuts.register({
				id: "web.new",
				keys: "mod+t",
				label: "New web page",
				group: "Window",
				run: () => void webPages.openNew(),
			});
			shortcuts.register({
				id: "web.history",
				keys: "mod+y",
				label: "Show history",
				group: "Window",
				run: () => void webPages.openNew(),
			});
		});

		void canOpenInspector().then((yes) => {
			if (!yes) return;
			shortcuts.register({
				id: "dev.inspector",
				keys: "mod+alt+shift+i",
				label: "Open Web Inspector",
				group: "Window",
				run: () => void openInspector(),
			});
		});

		// ⌘D starts the Mac's dictation in the focused field. With nothing
		// focused it starts in the active tab's own field: a page's text or a
		// chat's message box, else the chat field. On a web page with no field
		// focused, ⌘D keeps a piece of the page instead. A second ⌘D stops it. It
		// binds only in a shell that can dictate, so a browser keeps ⌘D for
		// its own bookmark key.
		void canDictate().then((yes) => {
			if (!yes) return;
			shortcuts.register({
				id: "dictation.start",
				keys: "mod+d",
				label: "Dictate",
				group: "Chat",
				run: () => {
					if (dictationListening()) {
						endDictation();
						return;
					}
					const active = document.activeElement as HTMLElement | null;
					const typing =
						active?.isContentEditable ||
						active?.tagName === "TEXTAREA" ||
						active?.tagName === "INPUT";
					// On a web page with nothing typed into, ⌘D keeps a piece
					// of it instead (WebPageView, stores/webKeep).
					const web = webPages.get(webPageId(windowShellStore.focusedTab?.route ?? ""));
					if (!typing && web?.url) return;
					if (!typing) {
						// A page's editor takes focus through Tiptap, so its caret
						// goes back where it was instead of the page's start.
						const field = dictationField();
						const editor = (field as { editor?: { commands: { focus: () => boolean } } } | null)?.editor;
						if (editor) editor.commands.focus();
						else field?.focus();
					}
					beginDictation();
				},
			});
		});

		// Hold-⌘ reveals the per-tab ⌘N badges.
		modifierHint.start();

		// Start polling for subscription status
		subscriptionStore.start();

		// Start polling for setup/onboarding state (next-wins checklist,
		// remote-access flip toast). Stops itself once everything is done.
		setupStateStore.start();
		// Getting started's derived state: the sidebar card, the lock, the
		// room. Polls while anything is open, stops itself at graduation.
		gettingStarted.start();

		// Post-update toast: show once per session if the server was updated
		if (typeof sessionStorage !== "undefined") {
			const lastSeenCommit = sessionStorage.getItem(
				"virtues_last_commit",
			);
			if (
				BUILD_COMMIT !== "dev" &&
				lastSeenCommit &&
				lastSeenCommit !== BUILD_COMMIT
			) {
				toast.info("Virtues has been updated", {
					description: BUILD_COMMIT.slice(0, 7),
					duration: 8000,
					action: {
						label: "Details",
						onClick: () =>
							// Software, not the old catch-all Box — this toast is
							// about a version having changed, and that page is now
							// the one place that says which versions are in play.
							windowShellStore.open("/virtues/software", {
								label: "Settings",
							}),
					},
				});
			}
			sessionStorage.setItem("virtues_last_commit", BUILD_COMMIT);
		}

		// NOTE: home_timezone (the box's location) is server-sourced and NOT
		// browser-tracked — see agents/record/timezone-model.md. The browser's zone is sent
		// per-request via ?tz= for the live "today" view (getDaySources), so there
		// is no profile write-through here.

		// Set up session expiry warning
		if (data?.sessionExpires) {
			const checkSessionExpiry = () => {
				const expires = new Date(data.sessionExpires).getTime();
				const now = Date.now();
				const timeLeft = expires - now;
				const oneHour = 60 * 60 * 1000;

				// Show warning when less than 1 hour remaining
				if (timeLeft > 0 && timeLeft < oneHour && !warningShown) {
					warningShown = true;
					const minutesLeft = Math.round(timeLeft / 60000);
					toast.warning(`Session expires in ${minutesLeft} minutes`, {
						description:
							"Your session ends soon. Save your work.",
						duration: 30000,
					});
				}

				// If session has expired, redirect to login
				if (timeLeft <= 0) {
					toast.error("Session expired", {
						description: "Please log in again.",
					});
					goto("/pair");
				}
			};

			// Check immediately and then every 5 minutes
			checkSessionExpiry();
			sessionExpiryTimer = setInterval(checkSessionExpiry, 5 * 60 * 1000);
		}
	});

	onDestroy(() => {
		document.removeEventListener("visibilitychange", checkForNewUi);
		document.removeEventListener("dragover", refuseUnclaimedDrag);
		if (sessionExpiryTimer) {
			clearInterval(sessionExpiryTimer);
		}
		windowShellStore.destroyUrlSync();
		subscriptionStore.stop();
		setupStateStore.stop();
		gettingStarted.stop();

		// (workspace switching keyboard shortcuts removed — single workspace now)
	});

	// Remote-access flip toast: the verdict flipped to reachable mid-session.
	// Session-only by design (no persistence) — the flag is consumed so it
	// fires exactly once per flip; first-load is suppressed by the store.
	$effect(() => {
		if (setupStateStore.remoteAccessFlipped) {
			setupStateStore.remoteAccessFlipped = false;
			toast.success("Your server is now reachable from anywhere", {
				description: setupStateStore.remoteAccess?.detail,
			});
		}
	});

	// No subscription toasts here. There is no trial — the countdown and
	// "trial has ended" toasts that lived here fired on statuses the box never
	// emits, and their copy sold a product that does not exist. The offer is
	// made where it is honest: the metered 402 itself names the door
	// (virtues_api::client::payment_required_message), and Settings → Billing
	// carries the standing.

	// The window's title is the active tab's thing, by its name now
	// (refs/identity): the browser tab, the history menu and the OS window
	// switcher all read it, and it said nothing at all before.
	const windowTitle = $derived.by(() => {
		const tab = windowShellStore.focusedTab;
		if (!tab) return "Virtues";
		return `${identityOf(tab.route, { title: tab.label }).title} · Virtues`;
	});
</script>

<svelte:head>
	<title>{windowTitle}</title>
</svelte:head>

<!-- Says when Meet yourself is ready, after "Open Virtues now" left its wait.
     Loaded after the first paint, which does not need it. -->
{#await import("$lib/components/setup/meet/MeetReadyNotice.svelte") then notice}
	<notice.default />
{/await}

<!-- The small live view: a voice session follows you to any tab or page.
     Loaded after the first paint, which does not need it. -->
{#await import("$lib/components/voice/MiniLive.svelte") then mini}
	<mini.default />
{/await}

<!-- Bottom-center everywhere, away from the list and the page title where
     the pointer works: a toast under the pointer pauses its timer and never
     leaves. On the phone it rises above the door bar and the field docked
     over it. One toast shows at a time (the effect above), and each has a
     close button. -->
<Toaster
	position="bottom-center"
	offset={{ bottom: "24px" }}
	mobileOffset={{ bottom: "calc(var(--shell-dock-inset, 0px) + 64px)" }}
	closeButton
	visibleToasts={1}
	toastOptions={{
		style: `
			background: var(--surface);
			color: var(--foreground);
			border: 1px solid var(--border);
			font-family: var(--font-sans);
		`,
		class: "themed-toast",
	}}
/>

<!-- Global Context Menu Provider -->
<ContextMenuProvider />
<TooltipLayer />

<!-- Global confirm/prompt dialogs (replaces window.confirm/prompt) -->
<DialogHost />
<!-- The New task and New project dialogs load the first time one opens, so
     neither is in the window's first paint. Each stays mounted after that,
     so it can play its closing animation. -->
{#if taskDialogUsed}
	{#await import("$lib/components/tasks/NewTaskDialog.svelte") then { default: NewTaskDialog }}
		<NewTaskDialog />
	{/await}
{/if}
{#if projectDialogUsed}
	{#await import("$lib/components/projects/NewProjectDialog.svelte") then { default: NewProjectDialog }}
		<NewProjectDialog />
	{/await}
{/if}
{#if feedbackDialogUsed}
	{#await import("$lib/components/feedback/FeedbackDialog.svelte") then { default: FeedbackDialog }}
		<FeedbackDialog />
	{/await}
{/if}

<!-- Ask/search palette. Mounted here rather than inside UnifiedSidebar, which
     is where it used to live: the sidebar doesn't render on the phone shell,
     so the app's only way to find anything didn't exist there. -->
<SearchModal open={search.open} onClose={() => search.hide()} />

<div
	class="app-shell flex flex-col h-screen w-full bg-surface-elevated"
	class:desk={!mobileLayout.isMobile}
	class:mobile-shell={mobileLayout.isMobile}
	class:opening
	style:--main-header-h="{MAIN_HEADER_PX}px"
>
	<!-- The sidebar's first row and the window's top air. The rest of the
	     window's top row is the main header and the side pane's strip, which
	     the cards draw (SplitContainer). -->
	{#if !mobileLayout.isMobile}
		<WindowHeader />
	{/if}

	<div class="flex flex-1 min-h-0 w-full">
	<!-- Desktop sidebar — hidden on the mobile (bottom-tab) shell -->
	{#if !mobileLayout.isMobile}
		<!-- A press in the sidebar acts on the main view, so focus moves there
		     first: what the sidebar opens replaces the main item. -->
		<div class="contents" onpointerdowncapture={() => windowShellStore.setFocus("main")} role="presentation">
			<UnifiedSidebar />
		</div>
	{/if}

	<!-- Main Content -->
	<!-- On the desktop `main` is only the desk: each pane draws its own card
	     (SplitContainer), so one card can divide into two and merge back.
	     On the phone `main` is the page itself. -->
	<main
		class="relative flex-1 flex flex-col z-0 min-w-0 text-foreground overflow-hidden bg-page"
		class:split-desk={!mobileLayout.isMobile}
		class:is-mobile={mobileLayout.isMobile}
	>
		{#if initialized}
			{#if mobileLayout.isMobile}
				<!-- One window, no panes, no tabs — and only the visible view
				     is mounted. -->
				<MobileShell />
			{:else}
				{#if tabsShown}
					<TabStrip animate={stripMotion} />
				{/if}
				<!-- SplitContainer handles both split and mono modes -->
				<SplitContainer />
			{/if}
			<!-- The page Setup opens on is covered once with Welcome home.
			     Loaded after the first paint, which does not need it. -->
			{#await import("$lib/components/setup/meet/WelcomeHome.svelte") then welcome}
				<welcome.default />
			{/await}
		{/if}
	</main>
	</div>
</div>

<!-- The phone's first-run stream setup lived here as its own screen. Setup's
     Connections step asks for this phone's streams now, and This device turns
     on the rest, so a second "Set up Virtues" after Setup asked again with a
     different list (2026-09-27). -->

<!-- Focus mode: floating exit affordance (chrome is hidden via body.focus-mode) -->
{#if pageDisplay.focusMode}
	<button
		class="focus-exit"
		onclick={() => pageDisplay.toggleFocus()}
		title="Exit focus mode (⌘⇧F)"
		aria-label="Exit focus mode"
	>
		<Icon icon="mynaui:minimize" width="18" />
	</button>
{/if}

<!-- Global icon picker.
     A popover, not a modal: the in-page and toolbar pickers have always been
     popovers, and the same panel arriving centred and dimming the document —
     to ask about one 16px glyph — read as a different, heavier feature. It
     hangs off wherever it was summoned from (a right-click point, a button
     rect); with no anchor it falls back to the middle of the window. -->
{#if iconPickerStore.open}
	<!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
	<div class="icon-picker-scrim" onclick={() => iconPickerStore.hide()}></div>
	<FloatingContent
		anchor={iconPickerStore.anchor ?? {
			x: window.innerWidth / 2,
			y: window.innerHeight / 2,
			width: 0,
			height: 0,
		}}
		options={{ placement: "bottom-start", offset: 6, flip: true, shift: true }}
		class="icon-picker-floating"
	>
		{#snippet children()}
			<!-- Loaded when first opened: nothing shows it at first paint. -->
			{#await import("$lib/components/IconPicker.svelte") then { default: IconPicker }}
				<IconPicker
					value={iconPickerStore.currentValue}
					onSelect={(icon) => iconPickerStore.select(icon)}
					close={() => iconPickerStore.hide()}
					color={iconPickerStore.currentColor}
					label={iconPickerStore.label}
					fallback={iconPickerStore.fallback}
					onColorSelect={iconPickerStore.colorEnabled
						? (c) => iconPickerStore.selectColor(c)
						: undefined}
				/>
			{/await}
		{/snippet}
	</FloatingContent>
{/if}

<!-- Global link editor.
     Links render as links now, whether or not the caret is on them, so the raw
     `[label](url)` is never on screen to be corrected in place. This is where a
     label or a URL gets fixed instead. Anchored to the link it was opened from,
     same as the icon picker above. -->
{#if linkEditor.open}
	<!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
	<div class="icon-picker-scrim" onclick={() => linkEditor.hide()}></div>
	<FloatingContent
		anchor={linkEditor.anchor ?? {
			x: window.innerWidth / 2,
			y: window.innerHeight / 2,
			width: 0,
			height: 0,
		}}
		options={{ placement: "bottom-start", offset: 6, flip: true, shift: true }}
		class="icon-picker-floating"
	>
		{#snippet children()}
			<!-- Loaded when first opened: nothing shows it at first paint. -->
			{#await import("$lib/components/pages/LinkEditorPopover.svelte") then { default: LinkEditorPopover }}
				<LinkEditorPopover />
			{/await}
		{/snippet}
	</FloatingContent>
{/if}

<!-- Hidden: SvelteKit children are not rendered - using custom tab-based routing instead -->
{#if false}
	{@render children()}
{/if}

<style>
	/* Named only while the app opens from Setup, so the opening can leave
	   it unanimated (app.css). A named element cuts off what glass inside
	   it can see behind it, and the home cards are glass over the new
	   chat's picture, so the name is never left on. */
	:global(html.app-opening) main {
		view-transition-name: main-content;
	}

	/* ── the app opening ───────────────────────────────────────────────
	   See `opening` in the script. Times are from the first frame of the
	   shell; the view transition is fading it in over the first ~0.6s, so
	   the mark's beat starts while the letter is still going. */
	.app-shell.opening :global(.header-mark .mark-dot.left) {
		animation: opening-premise 560ms ease-out 220ms both;
	}
	.app-shell.opening :global(.header-mark .mark-dot.right) {
		animation: opening-premise 560ms ease-out 360ms both;
	}
	.app-shell.opening :global(.header-mark .mark-dot.apex) {
		animation: opening-conclude 820ms ease-out 500ms both;
	}
	.app-shell.opening :global(.sidebar-column) {
		animation: opening-panel 640ms cubic-bezier(0.2, 0.7, 0.2, 1) 720ms both;
	}
	.app-shell.opening main {
		animation: opening-pane 760ms cubic-bezier(0.2, 0.7, 0.2, 1) 880ms both;
	}

	@keyframes opening-premise {
		0% { transform: scale(0); }
		55% { transform: scale(1.3); }
		100% { transform: scale(1); }
	}
	@keyframes opening-conclude {
		0% { transform: scale(0); }
		45% { transform: scale(1.4); }
		75% { transform: scale(0.94); }
		100% { transform: scale(1); }
	}
	@keyframes opening-panel {
		from {
			opacity: 0;
			transform: translateX(-14px);
		}
	}
	@keyframes opening-pane {
		from {
			opacity: 0;
			transform: translateY(12px) scale(0.99);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.app-shell.opening :global(*),
		.app-shell.opening main {
			animation: none !important;
		}
	}

	/* The pane meets the sidebar edge to edge, so opening and closing the
	   sidebar only moves it: the aside's width animates and the pane has no
	   margin. */
	main:not(.is-mobile) {
		transition:
			border-color var(--motion-state) var(--ease-premium),
			background-color var(--motion-state) var(--ease-premium);
	}

	/* Mobile shell: edge-to-edge (viewport-fit=cover), so the shell itself pads
	   for the status bar / Dynamic Island, and reserves the bottom-tab bar's
	   height so scrollable content ends above it (the bar is position:fixed).
	   The padded zones show the themed shell background instead of the bare
	   native window. */
	/* The bottom reservation is whichever is taller: the tab bar (plus the home
	   indicator), or the keyboard. They are never both owed — the bar hides
	   while the keyboard is up, and the home indicator is behind the keyboard
	   anyway — so `max()` is the whole rule. `--keyboard-inset` is 0 until
	   `stores/keyboard.svelte.ts` measures otherwise, which makes this
	   identical to what it was on every surface without a keyboard.

	   This is also what lifts the composer: the chat input sits in normal flow
	   at the bottom of its view, so shrinking main's content box moves it up
	   with the keyboard. No component needs to know it happened. */
	/* No reservation for the tab bar here, deliberately. The bar is glass, and
	   glass with nothing behind it is just a grey rectangle — reserving the
	   space meant the view stopped exactly where the bar began, so there was
	   never any content underneath to blur, which is the entire effect. The
	   view now runs to the bottom of the screen and its own scroller carries
	   the bottom padding instead (see Page.svelte), so the last row is still
	   reachable but everything above it passes behind the glass on its way up.

	   The keyboard inset stays: that one is not decoration, it is the
	   difference between seeing what you are typing and not. */
	main.is-mobile {
		padding-top: env(safe-area-inset-top);
		/* The inset ANIMATES: stores/keyboard.svelte.ts drives the custom
		   property frame-by-frame on the keyboard's own clock (the native
		   bridge hands it UIKit's duration before the keys move). Deliberately
		   not a CSS transition here — a transition keyed on a var()-derived
		   value simply never ran in testing, the padding sat at its old value
		   for the whole duration. The rAF writes are the transition. */
		padding-bottom: var(--keyboard-inset, 0px);
	}

	/* Pin the whole shell to the viewport on mobile. Without this, iOS lets the
	   WKWebView scroll the *document* — which drags the position:fixed bottom bar
	   and the top tab strip out of view. Fixed + inset:0 takes the shell out of
	   normal flow (height comes from the insets, overriding h-screen's 100vh), so
	   the document has nothing to scroll; only the view's own inner scroller
	   moves. Bars stay put. overflow-x:hidden also kills sideways rubber-banding. */
	/* The desk: the window's ground. The sidebar stands on it with no
	   panel of its own, and the cards are the only raised surfaces. The
	   picture is the main card's, on a new chat only (SplitContainer). Its
	   own stacking context, so nothing in the shell goes under the desk.
	   The phone keeps its own ground. */
	.app-shell.desk {
		position: relative;
		isolation: isolate;
		background-color: var(--desk);
	}

	/* Each pane draws its own paper (SplitContainer), so `main` is only the
	   window they stand on. The panes stand the window's air in from its
	   top, right and bottom edges. */
	main.split-desk {
		background-color: transparent;
		padding: var(--window-air) var(--window-air) var(--window-air) 0;
	}

	.app-shell.mobile-shell {
		position: fixed;
		inset: 0;
		height: auto;
		width: auto;
		overflow: hidden;
		overscroll-behavior: none;
	}

	/* Focus-mode exit button — appears top-right when chrome is hidden. */
	.focus-exit {
		position: fixed;
		top: max(1rem, env(safe-area-inset-top));
		right: max(1rem, env(safe-area-inset-right));
		z-index: var(--z-modal);
		display: flex;
		align-items: center;
		justify-content: center;
		width: 34px;
		height: 34px;
		border: 1px solid var(--color-border-subtle, var(--color-border));
		border-radius: var(--radius-lg);
		background: var(--color-surface);
		color: var(--color-foreground-muted);
		cursor: pointer;
		opacity: 0.4;
		transition:
			opacity 0.18s ease,
			color 0.15s ease,
			background-color 0.15s ease;
	}

	.focus-exit:hover {
		opacity: 1;
		color: var(--color-foreground);
		background: var(--hover-bg);
	}

	/* Invisible, not dim. The picker is a popover — the page behind it stays
	   readable and in context — but a click outside still has to dismiss it,
	   and a transparent full-screen catcher is how that works without every
	   caller wiring up click-outside itself. */
	.icon-picker-scrim {
		position: fixed;
		inset: 0;
		z-index: var(--z-popover, 1000);
		background: transparent;
	}

	/* Chrome only. The picker sizes and scrolls itself (360px, its own
	   max-height, its own overflow) — a second width and a second scroller out
	   here would fight it and produce two scrollbars. */
	:global(.icon-picker-floating) {
		z-index: calc(var(--z-popover, 1000) + 1);
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		box-shadow: 0 12px 32px rgb(0 0 0 / 0.18);
	}
</style>
