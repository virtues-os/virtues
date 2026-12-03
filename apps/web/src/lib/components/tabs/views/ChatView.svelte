<script lang="ts" module>
	import type MarkdownView from "$lib/components/Markdown.svelte";

	/**
	 * The reply renderer (streamdown, and the marked it brings) loads beside
	 * the chat rather than with the app's first paint. The home page shows no
	 * reply, and a reopened chat waits a round trip for its transcript, by
	 * which time this file has arrived from the device's cache. Kept here, so
	 * a second chat view draws it at once. A failed load from a replaced
	 * build reloads the page (hooks.client.ts, `vite:preloadError`).
	 */
	let markdownView: typeof MarkdownView | null = null;
	const markdownLoad = import("$lib/components/Markdown.svelte").then((m) => (markdownView = m.default));
</script>

<script lang="ts">
	import type { Tab } from "$lib/tabs/types";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import { notifyTrashed, routeIfOpen } from "$lib/utils/toasts";
	import { toast } from "svelte-sonner";
	import Background from "$lib/components/Background.svelte";
	import { background } from "$lib/stores/background.svelte";
	import ChatInput from "$lib/components/ChatInput.svelte";
	import MediaLightbox from "$lib/components/MediaLightbox.svelte";
	import ShareSheet from "$lib/components/skills/ShareSheet.svelte";
	import { getInitializationPromise } from "$lib/stores/models.svelte";
	import StoppedNotice from "$lib/components/StoppedNotice.svelte";
	import Icon from "$lib/components/Icon.svelte";

	// ── the controller ─────────────────────────────────────────────────────
	// This view is markup plus thin bindings; the state it renders lives in
	// $lib/components/chat/state, one module per responsibility. Each says at
	// its head what it owns.
	import {
		generateHex16,
		extractConversationId,
		isContextViewRoute,
		isNewChat,
		isTemporaryRoute,
	} from "$lib/components/chat/state/chatRoute";
	import {
		type MessageMeta,
		toUiMessage as toUiMessageWith,
		deduplicateMessages,
		isSettledLine,
		introductionsRecorded,
		eyebrowsFor,
		railTurnsCache,
		type RailTurn,
		splitTurn,
		stopReason,
		turnMovedPast,
	} from "$lib/components/chat/state/transcript";
	import { AttachmentsController } from "$lib/components/chat/state/attachments.svelte";
	import { ModelChoiceController } from "$lib/components/chat/state/modelChoice.svelte";
	import { loadModelChoices, modelMenuItems } from "$lib/components/chat/modelMenu";
	import { homeShown } from "$lib/stores/homeShown.svelte";
	import { OpeningRevealController } from "$lib/components/chat/state/openingReveal.svelte";
	import { ToolSideEffects, isFullReplace } from "$lib/components/chat/state/toolSideEffects";
	import { showBuiltSite } from "$lib/skills/sites.svelte";
	import { toolErrorDetail, toolErrorSummary } from "$lib/components/chat/state/toolError";
	import { observeComposerReserve } from "$lib/components/chat/state/composerReserve";
	import { holdReadingPosition } from "$lib/components/chat/state/holdReadingPosition";
	import { readDraft, writeDraft, NEW_CHAT_DRAFT_ID } from "$lib/components/chat/state/drafts";

	// ── the narrative interview ────────────────────────────────────────────
	// The one chat that is not a chat. Its substance — the id, the authored
	// opening, the close detection, the resident bot — lives in
	// $lib/components/chat/interview; this view keeps only the branches.
	import {
		INTERVIEW_CHAT_ID,
		INTERVIEW_OPENING_ID,
		applyInterviewOpening,
		findWriteItUpOutput,
	} from "$lib/components/chat/interview/interview";
	import Composing from "$lib/components/chat/Composing.svelte";
	import Rail, { topOfElement } from "$lib/components/Rail.svelte";
	import RestingMark from "$lib/components/chat/RestingMark.svelte";
	import HomeHero from "$lib/components/chat/home/HomeHero.svelte";
	import HomeQuickNav from "$lib/components/chat/home/HomeQuickNav.svelte";
	import HomeTiles from "$lib/components/chat/home/HomeTiles.svelte";
	import { takeIntro } from "$lib/components/chat/home/homeIntro";
	import HomeNotes from "$lib/components/chat/home/HomeNotes.svelte";
	import { MENTION_DROP_ATTR, MENTION_DROP_EVENT } from "$lib/stores/dndManager.svelte";
	// Getting started — the room after the founder's letter. Same shape as
	// the interview: the id decides everything, the top of the room is
	// synthetic and rebuilt from derived state, the cards do the work.
	import {
		GS_INTERVIEW_OPENING_ID,
		SKIP_COMMAND,
		isGettingStartedChat,
		applyInterviewOpening as applyRoomInterviewOpening,
	} from "$lib/components/chat/getting-started/getting-started";
	import RoomControls from "$lib/components/chat/getting-started/RoomControls.svelte";
	import GettingStartedDoor from "$lib/components/chat/getting-started/GettingStartedDoor.svelte";
	import RoomCover from "$lib/components/chat/getting-started/RoomCover.svelte";
	import StepEyebrow from "$lib/components/chat/getting-started/StepEyebrow.svelte";
	import IntroductionsRecorded from "$lib/components/chat/getting-started/IntroductionsRecorded.svelte";
	import GraduatedDoors from "$lib/components/chat/getting-started/GraduatedDoors.svelte";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import ChapterLifelineLive from "$lib/components/chat/interview/ChapterLifelineLive.svelte";
	import { buildCitationContextFromParts } from "$lib/citations";
	import UserMessage from "$lib/components/UserMessage.svelte";
	import ThinkingBlock from "$lib/components/ThinkingBlock.svelte";
	import { toolStatus } from "$lib/components/chat/state/toolPresentation";
	import { TurnPhaseController } from "$lib/components/chat/state/turnPhase.svelte";
	import TurnFigures from "$lib/components/chat/TurnFigures.svelte";
	import SubagentPanel from "$lib/components/SubagentPanel.svelte";
	import { onMount, onDestroy, tick, untrack } from "svelte";
	import { saveScroll, savedScroll } from "$lib/tabs/scrollMemory";
	import { SvelteSet } from "svelte/reactivity";
	import { goto } from "$app/navigation";
	import { fade, fly } from "$lib/utils/transitions";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { lightUp } from "$lib/utils/lit";
	import { cubicInOut } from "svelte/easing";
	import { chatSessions } from "$lib/stores/chatSessions.svelte";
	import { chatActivity } from "$lib/stores/chatActivity.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { projectStore } from "$lib/stores/project.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import { fileIntoProject, projectChipMenuItems, projectMenuItems, targetForTab } from "$lib/utils/projectActions";
	import { chatInstances } from "$lib/stores/chatInstances.svelte";
	import { pendingPrompt } from "$lib/stores/pendingPrompt.svelte";
	import {
		deleteChat,
		getChat,
		getAssistantProfile,
		setChatTitle,
		declineProjectSuggestion,
		cancelChat,
	} from "$lib/api/client";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import type { Chat } from "@ai-sdk/svelte";
	// Active page editing imports
	import { editAllowListStore } from "$lib/stores/editAllowList.svelte";
	import {
		activePageContext,
		bindPage,
		grantEditPermission,
		openCreatedPage,
	} from "$lib/components/chat/state/pageBinding";
	import PageBindingInline from "$lib/components/chat/PageBindingInline.svelte";
	import ChapterLifeline from "$lib/components/chat/interview/ChapterLifeline.svelte";
	import PageEditResult from "$lib/components/chat/PageEditResult.svelte";
	import InterviewClosedCard from "$lib/components/chat/interview/InterviewClosedCard.svelte";
	import { setupStateStore } from "$lib/stores/setupState.svelte";
	import TaskCard from "$lib/components/chat/TaskCard.svelte";
	import ConnectionReceiptCard from "$lib/components/chat/ConnectionReceiptCard.svelte";
	import Show from "$lib/components/chat/show/Show.svelte";
	import SkillProposalCard from '$lib/components/chat/SkillProposalCard.svelte';
	import CompactionCheckpoint from "$lib/components/chat/CompactionCheckpoint.svelte";
	import MessageFile from "$lib/components/chat/MessageFile.svelte";
	import ComposerTray from "$lib/components/chat/ComposerTray.svelte";
	import { ChatError } from "$lib/components/chat";
	import { skills } from "$lib/stores/skillMenu.svelte";
	import { type SkillSummary } from "$lib/api/client";
	import { chatUsage } from "$lib/stores/chatUsage.svelte";
	import { projectCrumb, projectsCrumb } from "$lib/tabs/crumbs";
	import { paneActions } from "$lib/stores/paneActions.svelte";
	import { untitled, renameRef } from "$lib/refs/identity.svelte";
	import ProjectChip from "$lib/components/ProjectChip.svelte";
	import { chatEssay } from "$lib/stores/chatEssay.svelte";
	import EssayTitle, { type CarryFrom } from "$lib/components/chat/EssayTitle.svelte";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";
	import { REVEAL_MESSAGE, type RevealMessageDetail } from "$lib/components/chat/about/InThisChat.svelte";
	import { dropZone, hasFiles } from "$lib/actions/dropZone";

	// The reply renderer, once it has loaded (see the module script above).
	let Markdown = $state.raw(markdownView);
	if (!markdownView) void markdownLoad.then((view) => (Markdown = view), (error) => console.error("[ChatView] reply renderer failed to load", error));

	// Props
	let { tab, active }: { tab: Tab; active: boolean } = $props();

	// Derived: are we showing the context panel?
	const isContextView = $derived(isContextViewRoute(tab.route));

	// svelte-ignore state_referenced_locally
	let isGhost = $state(isTemporaryRoute(tab.route));

	// Capture initial conversationId from tab prop (intentionally captures initial value only)
	// svelte-ignore state_referenced_locally
	const initialConversationId = extractConversationId(tab.route);

	// UI state
	let conversationId = $state(initialConversationId || `chat_${generateHex16()}`);
	let scrollContainer: HTMLDivElement | null = $state(null);
	// The composer is absolutely positioned OVER the scroller, so the transcript
	// has to reserve its height itself — see composerReserve, which the effect
	// below hands the two elements to.
	let composerEl: HTMLDivElement | null = $state(null);
	let enableTransitions = $state(false);
	// A NEW chat has nothing to load. Starting this at a blanket `true` meant
	// the composer painted docked at the bottom for one frame and then jumped
	// to its centered empty-state position once the tab effect flipped it —
	// with transitions still disabled, that jump was the launch flicker. The
	// route is known synchronously, so loading starts true only when there is
	// actually a conversation to fetch. Initial value only, on purpose — the
	// tab-change effect below owns every later transition.
	// svelte-ignore state_referenced_locally
	let isLoading = $state(!isNewChat(tab.route));
	let isAwaitingResponse = $state(false);
	// Track C: messages typed while the assistant is still streaming are queued
	// and sent automatically when the turn finishes (Cursor-style chips above the
	// composer). Local to the view — a tab drag-away mid-queue is an accepted edge.
	let queuedMessages = $state<string[]>([]);

	// Whether a turn is working, and for how long (see state/turnPhase). A
	// stream silent past LET_GO_MS is let go and rejoined: the box's turn
	// outlives the request, so a dead socket is the only thing lost.
	const turnPhase = new TurnPhaseController(
		() => chat,
		() => {
			void chat.stop();
			setTimeout(resumeIfDangling, 500);
		},
	);

	// Track E1: multimodal attachments (see state/attachments).
	const attachments = new AttachmentsController();

	// What the picker shows, what goes on the wire, and the capability gate
	// that judges the staged attachments against it (see state/modelChoice).
	const models = new ModelChoiceController(() => attachments.items);
	loadModelChoices();
	// The composer grows upward as text wraps, and home's headline stays
	// above it by rising the same amount.
	let composerCardHeight = $state(0);

	/**
	 * What a new chat adds to the composer's + menu: the model for this chat,
	 * and whether it is temporary. Both are choices about a chat that has not
	 * started, so a chat with messages adds nothing.
	 */
	function composerMenu(): ContextMenuItem[] {
		// A saved chat can be empty too; only a chat not yet started has these choices.
		if (!isEmpty || inRoom || inInterview || !isNewChat(tab.route)) return [];
		return [
			...(isGhost ? [] : modelMenuItems(models)),
			{
				id: "temporary",
				label: "Temporary chat",
				icon: "mynaui:incognito",
				role: "menuitemcheckbox",
				checked: isGhost,
				action: toggleGhost,
			},
		];
	}

	// Through the same door as the error card's Try again: the turn that
	// failed may still be running on the box, and a bare regenerate would
	// start a second, billed one on top of it.
	function switchToRecommendedAndRetry() {
		models.switchToRecommended();
		void retryLastTurn();
	}

	// Click an in-message image to open it in a shared-element lightbox.
	let lightbox = $state<{ src: string; alt: string; rect: DOMRect } | null>(null);
	function openLightbox(e: MouseEvent, src: string, alt: string) {
		const el = e.currentTarget as HTMLImageElement;
		lightbox = { src, alt, rect: el.getBoundingClientRect() };
	}

	// The route the tab-change effect last handled — a transition detector,
	// not something the markup renders, so a plain variable.
	// svelte-ignore state_referenced_locally
	let previousTabRoute: string = tab.route;
	// The tab's history position at that route. "New chat" on a new chat
	// navigates to the same route; only the history moves.
	// svelte-ignore state_referenced_locally
	let previousHistoryIndex: number = tab.historyIndex;

	// AbortController for cancelling in-flight requests on tab switch
	let tabSwitchAbortController: AbortController | null = null;

	// Keep a map of message metadata (agentId, provider, etc.) for rendering
	let messageMetadata = $state<Map<string, MessageMeta>>(new Map());

	/** The converter, bound to this view's metadata map. */
	function toUiMessage(msg: any) {
		return toUiMessageWith(msg, messageMetadata);
	}

	// The Project (room) this chat lives in — at most one. Its id is sent with
	// each message: the agent's active-project context, and on a chat's first
	// message the server files it there.
	//
	// Read live through `chatSessions.projectOf`. It used to be copied once
	// per conversation, so filing an open chat from a menu or the project
	// page left this view grounding answers in the project it had just left,
	// or in none.
	//
	// An unsent chat has no row and nothing on the server to file, so it
	// carries a draft instead (`projectStore.draftFor`): set by "Ask this
	// project", "New chat here", dropping its tab on a project, or its own
	// menu. The draft goes out with the first message, the server files the
	// chat, and the draft is dropped once the filing comes back, so unfiling
	// the chat later cannot be undone by a leftover.
	const savedProjectId = $derived(chatSessions.projectOf(conversationId));
	// A draft whose project was deleted before the first message is dropped,
	// not sent: the server would file the chat into a project in the trash.
	const draftProjectId = $derived.by(() => {
		const id = projectStore.draftFor(conversationId);
		return id && (!projectStore.loaded || projectStore.byId(id)) ? id : null;
	});
	const chatProjectId = $derived(savedProjectId ?? draftProjectId);

	$effect(() => {
		if (draftProjectId && savedProjectId === draftProjectId) {
			projectStore.setDraft(conversationId, null);
		}
	});

	// A tab showing an unsent chat is fileable by its draft; the store needs to
	// know which chat that is. "Unsent" is the route, not the session list: a
	// new chat sits at `/` until its first message, while an old chat can be
	// missing from the list and still be saved.
	const unsent = $derived(!extractConversationId(tab.route) && !isGhost && !isGettingStartedChat(conversationId));
	$effect(() => {
		projectStore.noteUnsentChat(tab.id, unsent ? conversationId : null);
	});
	$effect(() => {
		const tabId = tab.id;
		return () => projectStore.noteUnsentChat(tabId, null);
	});

	// A temporary chat is never written to the box, so it cannot be filed;
	// turning one on drops the draft rather than grounding a chat nobody keeps.
	$effect(() => {
		if (isGhost && draftProjectId) projectStore.setDraft(conversationId, null);
	});

	// The project, when there is one, is said at the top of the chat: its
	// brief and items shape every answer here, and without this the only way
	// to know was to go looking. It is a door back to the project, not a
	// picker; filing happens from "Move to project".
	const chatProject = $derived(chatProjectId ? projectStore.byId(chatProjectId) : undefined);

	// A project your server suggests for a chat in none. The title call picks
	// it; filing the chat anywhere or saying no ends it.
	let suggestedProjectId = $state<string | null>(null);
	const suggestedProject = $derived(
		!chatProject && suggestedProjectId ? projectStore.byId(suggestedProjectId) : undefined,
	);

	async function acceptSuggestion() {
		if (!suggestedProject) return;
		const project = suggestedProject;
		suggestedProjectId = null;
		await fileIntoProject(project, `/chat/${conversationId}`);
	}

	async function declineSuggestion() {
		const id = conversationId;
		suggestedProjectId = null;
		try {
			await declineProjectSuggestion(id);
		} catch (e) {
			console.error("[ChatView] declining the project suggestion failed:", e);
		}
	}

	// A chat filed in a project is a page under it: the toolbar's name opens
	// Projects / the project / this chat. The tab already says the chat's own
	// name, so the path stops at the project.
	$effect(() => {
		if (!chatProject || isGhost || mobileLayout.isMobile || inRoom) return;
		return paneActions.setCrumbs(tab.id, {
			glyph: "projects",
			crumbs: [projectsCrumb(), projectCrumb(chatProject.id, chatProject.name || untitled("project"))],
			withoutPage: true,
		});
	});

	/** The project's own menu, from the chip: right-click here, a tap on the phone's bar. */
	/** The essay layout's "Add to project": the project list from the chat menu's filing item. */
	/** The project open in another pane, which is the likeliest home for this chat. */
	const projectBeside = $derived.by(() => {
		for (const pane of windowShellStore.panes) {
			const open = pane.tabs.find((t) => t.id === pane.activeTabId);
			const id = open && open.id !== tab.id ? open.route.match(/^\/project\/([^/?#]+)/)?.[1] : undefined;
			if (id) return projectStore.byId(id);
		}
		return undefined;
	});
	function openAddToProject(e: MouseEvent) {
		const target = targetForTab(tab);
		const items = projectMenuItems(target, { recommended: suggestedProject ?? projectBeside })[0]?.submenu ?? [];
		if (!items.length) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: rect.left, y: rect.bottom }, items, {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement: "bottom-start",
		});
	}

	function showProjectChipMenu(e: MouseEvent) {
		e.preventDefault();
		const target = targetForTab(tab);
		if (!chatProject || !target) return;
		const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
		contextMenu.show({ x: rect.left, y: rect.bottom }, projectChipMenuItems(chatProject, target), {
			anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
			placement: "bottom-start",
		});
	}

	/**
	 * Handle permission allow for AI edit.
	 * Adds permission then regenerates the AI's last response (which had permission_needed).
	 * regenerate() removes that assistant message and re-requests — no duplicate user messages.
	 */
	async function handlePermissionAllow(entityId: string, entityType: string, title: string) {
		// Await ensures the backend has the permission before the retry.
		await grantEditPermission(entityId, entityType, title);

		// Regenerate = remove last assistant message + re-request
		if (chat.status === 'ready') {
			try {
				await chat.regenerate();
			} catch (error) {
				console.error('[ChatView] Failed to regenerate after permission grant:', error);
			}
		}
	}

	// The tool results that reach outside the transcript (see
	// state/toolSideEffects for why each seeds before it acts).
	const tools = new ToolSideEffects();

	// The tool results that act outside the transcript: auto-open a page
	// create_page made or a site skill setup made, and run the presence
	// animation for an edit_page. Only
	// for calls made during this session, not when reopening old chats — so
	// nothing runs during the initial load (see state/toolSideEffects).
	$effect(() => {
		if (!chat?.messages || isLoading) return;
		for (const site of tools.collectNewSites(chat.messages)) {
			showBuiltSite(site.skillId, site.name);
		}
		for (const page of tools.collectNewPages(chat.messages)) {
			openCreatedPage(page.pageId, page.title);
		}
		tools.animateNewEdits(chat.messages);
	});

	// (The interview's write_it_up auto-open lives in chatInstances.onData —
	// the backend sends a transient data-narrative-document part, because tool
	// parts land in the messages array mutably where no effect observes them.)

	// A turn in this chat has been saved: tell the context view (another
	// tab) to read its usage again.
	function turnWritten() {
		if (conversationId) chatUsage.turnWritten(conversationId);
	}

	/**
	 * Fetch a conversation's stored transcript and put it on screen. Every load
	 * path goes through here — mount, a route change, and the re-reads below —
	 * so they agree about the shape of a turn (see state/transcript). Returns
	 * false when `signal` aborted it before anything was written. Throws on a
	 * failed fetch: what a failure means is each caller's call.
	 */
	async function loadTranscript(id: string, signal?: AbortSignal): Promise<boolean> {
		const data = await getChat<{
			messages?: any[];
			conversation?: { project_id?: string | null; suggested_project_id?: string | null };
		}>(id, signal);
		if (signal?.aborted) return false;
		// A reply still arriving on this instance is newer than the stored
		// transcript, whose reply row is written only when the turn ends. That
		// happens when a tab is reopened mid-reply: chatInstances kept the
		// stream alive while it was gone, and overwriting here would drop the
		// half-written answer.
		if (chat.status === "submitted" || chat.status === "streaming") return true;
		// An older chat is not in the session list; its own detail says where
		// it is filed. A box older than the field leaves it undefined.
		if (data.conversation && data.conversation.project_id !== undefined) {
			chatSessions.noteProject(id, data.conversation.project_id ?? null);
		}
		suggestedProjectId = data.conversation?.suggested_project_id ?? null;
		// A reload of the chat on screen keeps what the reader had drawn.
		const drawnBefore = undrawnFor === id ? uniqueMessages.length - undrawn : 0;
		chat.messages = deduplicateMessages(data.messages || []).map(
			toUiMessage,
		) as unknown as typeof chat.messages;
		// Rooms and the interview open at their start, so they are drawn whole.
		const whole = inRoom || id === INTERVIEW_CHAT_ID;
		undrawnCount = whole ? 0 : Math.max(0, chat.messages.length - Math.max(DRAWN_AT_FIRST, drawnBefore));
		undrawnFor = id;
		drawnAt = performance.now();
		return true;
	}

	/** Re-read the stored transcript. Used after a compaction, and after the
	 *  getting-started room speaks (its lines are appended server-side, so
	 *  the chat has to be re-read to show them). */
	async function reloadMessages() {
		if (!conversationId) return;
		try {
			await loadTranscript(conversationId);
			// Re-reading drops the interview's opening, which is shown rather
			// than stored; put it back where it belongs.
			applyRoomInterviewOpening(chat, conversationId, gettingStarted.state);
		} catch {
			// Non-critical refresh — leave the current messages in place on failure.
		}
	}

	// A chat that opens with your message last and no reply may be a turn the
	// box is still running (VIR-323): a turn outlives its request now, so ask
	// for its live stream. The SDK replays what was said and follows the rest;
	// a 204 means nothing is running and the load stands as it is. Never for a
	// ghost: its transcript lives in this tab and nowhere the box could resume.
	// When the last rejoin was attempted, so the several triggers that legitimately
	// fire together on a load do not each open a reader on the same turn.
	//
	// An "in flight" boolean was not enough, and the network log said so: three
	// requests 3ms apart, because a 204 settles fast enough that the `finally`
	// clears the flag before the next caller looks at it. Against a dead turn
	// that is only waste; against a LIVE one it is three readers on one stream,
	// which is the thing the guard exists to prevent. A short floor covers both
	// the overlapping case and the rapid-succession one.
	let lastRejoinAt = 0;
	const REJOIN_FLOOR_MS = 1500;

	function resumeIfDangling() {
		if (isGhost) return;
		// "ready" OR "error": the case this exists for — a Wi-Fi handover, a
		// phone that slept — ends the SDK's fetch with a TypeError, and the
		// SDK sets status to error. Gated on ready alone, the rejoin never
		// fired for the drop it was built to survive, and the error card's
		// Try again started a second turn on top of the one still running.
		if (chat.status !== "ready" && chat.status !== "error") return;
		const last = chat.messages[chat.messages.length - 1];
		if (!last) return;
		// The floor is spent only by an attempt that goes out. A phone wakes
		// while the dead socket still reads "streaming"; stamped before the
		// gate, that wake used the floor up and the rejoin it was for never ran.
		const now = Date.now();
		if (now - lastRejoinAt < REJOIN_FLOOR_MS) return;
		lastRejoinAt = now;

		// No "is the last message a user message?" gate any more. It used to be
		// here, and it meant the rejoin only ever fired for a turn that had not
		// produced a single token: the moment the assistant started streaming,
		// an assistant message existed and the door shut. A phone that slept, a
		// lift, a Wi-Fi handover — all threw away a turn the box was still
		// running and still paying for, and offered a Retry that bills a second
		// one. That is the whole case this exists for.
		//
		// We cannot tell "unfinished" from the client with any confidence, and
		// we do not have to: the box is authoritative and answers 204 when no
		// turn is live, so an unnecessary ask is one cheap GET.
		void chat
			.resumeStream()
			.catch((e: unknown) => {
				console.warn("[ChatView] could not rejoin the running turn:", e);
			})
			.finally(() => {
				// Nothing was running, and the last thing said was ours. The
				// turn died with the box — see `danglingTurn`.
				markDanglingIfUnanswered();
			});
	}

	// A turn the box started and never finished, with nothing left to rejoin.
	//
	// The assistant row is only written once the loop completes, so a box that
	// dies mid-turn (crash, power, upgrade) leaves the person's message sitting
	// there with no reply and NO marker — indistinguishable from a message that
	// was never sent. Reload asks to rejoin, gets 204, and used to leave it
	// looking like nothing had happened.
	let danglingTurn = $state(false);

	function markDanglingIfUnanswered() {
		if (isGhost) {
			danglingTurn = false;
			return;
		}
		const last = chat.messages[chat.messages.length - 1];
		danglingTurn =
			chat.status === "ready" && !!last && last.role === "user" && !isAwaitingResponse;
	}

	/**
	 * The error card's Try again. In order:
	 *
	 * 1. Rejoin — the box may still be writing the reply (a turn outlives the
	 *    request), in which case a new request is a second turn and a second
	 *    charge. `resumeStream` settles at once on a 204 and only after the
	 *    stream ends on a 200, so "still pending after the status moved" is
	 *    the attached case.
	 * 2. Re-read — the turn may have FINISHED while the wire was down; the
	 *    reply is then on disk, and regenerating would delete it. If a reply
	 *    now follows the last question, show it and clear the card.
	 * 3. Only then regenerate. The box, for its part, refuses to start a turn
	 *    while one is live and answers a regenerate for an unsaved question
	 *    by answering it as new — this is the client doing its half.
	 */
	async function retryLastTurn() {
		danglingTurn = false;
		if (!isGhost) {
			// The box refused this send because a turn was still running
			// (turn_in_progress). The message the person just typed was
			// never saved and sits at the end of the transcript; rejoining
			// would stream the OLD reply under it and lose it on reload.
			// Back to the composer it goes, and the rejoin picks up the reply
			// that was already being written.
			if (/turn_in_progress/.test(chat.error?.message ?? "")) {
				const last = chat.messages[chat.messages.length - 1];
				if (last && last.role === "user") {
					const text = messageText(last).trim();
					if (text && !input.trim()) input = text;
					chat.messages = chat.messages.slice(0, -1);
				}
			}
			const settled = { done: false };
			const resume = chat
				.resumeStream()
				.catch((e: unknown) => {
					console.warn("[ChatView] could not rejoin the running turn:", e);
				})
				.finally(() => {
					settled.done = true;
				});
			// Give the GET time to answer. Attached = the SDK moved the status
			// (submitted/streaming) and the promise is still pending.
			const started = Date.now();
			while (!settled.done && Date.now() - started < 8000) {
				if (chat.status === "submitted" || chat.status === "streaming") return;
				await new Promise((r) => setTimeout(r, 50));
			}
			if (chat.status === "submitted" || chat.status === "streaming") return;
			// Still pending after 8s: a slow link, not a 204. Regenerating now
			// could race a rejoin that lands a moment later; leave the card
			// and let the person press again.
			if (!settled.done) return;

			await reloadMessages();
			const last = chat.messages[chat.messages.length - 1];
			if (last && last.role === "assistant") {
				chat.clearError();
				return;
			}
		}
		void chat.regenerate();
	}

	// Chat instance - fetched from shared store to survive remounts
	let chat = $state<Chat>(null!);
	let currentChatConversationId = $state<string | null>(null);
	/** This view is showing the getting-started room. */
	const inRoom = $derived(isGettingStartedChat(currentChatConversationId));
	// The interview's chrome (no thinking block, the resident companion)
	// applies in the old standalone room and in the getting-started room
	// while the interview is underway there.
	// Setup and the interview are both rooms where the machine's workings are
	// not the subject: no thinking block, no tool names.
	const inInterview = $derived(
		currentChatConversationId === INTERVIEW_CHAT_ID || inRoom,
	);

	// Get or create chat instance for the current conversationId
	function ensureChatInstance() {
		if (currentChatConversationId !== conversationId) {
			// Release old instance if we had one
			if (currentChatConversationId) {
				chatInstances.release(currentChatConversationId);
				// A skill belongs to the chat it was picked in. Admin above
				// all must not follow the view into the next conversation.
				composerSkill = null;
				turnSkill = null;
			}
			// Get or create new instance with model, space, active page, and agent mode getters
			chat = chatInstances.getOrCreate({
				conversationId,
				getModel: () => models.idForWire(),
				// Sent with each message so the agent gets the active-space
				// context block and the server keeps the binding fresh.
				getProjectId: () => chatProjectId,
				getActivePageContext: activePageContext,
				getAgentMode: () => turnSkill ?? 'chat',
				getChatMode: () => chatMode,
				getTemporary: () => isGhost,
			});
			// The draft this conversation left behind, if the composer is empty.
			if (!isGhost && !input) {
				const draft = readDraft(draftId);
				if (draft) input = draft;
			}
			currentChatConversationId = conversationId;
		}
	}

	// Swap the chat instance when the conversation changes, and on first
	// render. `conversationId` is the only dependency on purpose: the rest of
	// what ensureChatInstance reads (the draft, `input`, the instance id it
	// writes) is part of the swap, not a reason to run it again.
	$effect(() => {
		conversationId;
		untrack(ensureChatInstance);
	});

	// A route change is an event, not something derived: the handler below
	// resets and loads, and nothing it reads should re-run it. Only the route
	// and the tab's position in its history.
	$effect(() => {
		const route = tab.route;
		const historyIndex = tab.historyIndex;
		untrack(() => onRouteChange(route, historyIndex));
	});

	/** The tab navigated in place: switch this view to the route's conversation. */
	function onRouteChange(route: string, historyIndex: number) {
		// Navigating to a new chat from a new chat — "New chat" while a
		// temporary chat is open, which never leaves /chat — is a fresh
		// conversation even though the route string did not change.
		const renavigatedToNew = route === previousTabRoute && isNewChat(route) && historyIndex !== previousHistoryIndex;
		const leftIndex = previousHistoryIndex;
		previousHistoryIndex = historyIndex;
		if (route === previousTabRoute && !renavigatedToNew) return;
		const routeConversationId = extractConversationId(route);

		// Not a switch: the first message was sent and the tab's route moved
		// from "new" to the persisted id of the same conversation. Keep it all.
		if (isNewChat(previousTabRoute) && routeConversationId === conversationId) {
			previousTabRoute = route;
			return;
		}

		// Leaving a place in this tab's history: remember where you were, for Back.
		rememberScroll(previousTabRoute, leftIndex);

		// Cancel any in-flight load from the previous conversation.
		tabSwitchAbortController?.abort();
		tabSwitchAbortController = new AbortController();
		const signal = tabSwitchAbortController.signal;

		previousTabRoute = route;

		// A new chat gets a fresh id; an existing one keeps the route's.
		const newConversationId = routeConversationId || `chat_${generateHex16()}`;
		conversationId = newConversationId;

		// Reset chat state.
		//
		// Order matters: this runs before the instance effect swaps `chat`, so
		// `chat.messages = []` below lands on the instance being left, and the
		// load further down, which awaits first, writes into the new one.
		//
		// EVERYTHING that belongs to ONE conversation resets here. The list
		// was incomplete and each omission was its own bug, because
		// navigation is in-place — `TabContent` keys on `tab.id`, so this
		// component is NOT remounted and anything left behind silently
		// becomes the next conversation's state:
		//
		//  - `isGhost` leaking meant a saved chat inherited "temporary" and
		//    every turn in it went out with `temporary: true`, was never
		//    stored, and was gone on reload — while the toggle that would
		//    undo it is disabled on a non-empty chat. Silent data loss.
		//  - `queuedMessages` leaking sent chat A's follow-up into chat B.
		//  - `input` leaking overwrote B's saved draft with A's text, since
		//    `draftId` is derived from the route and the debounced writer
		//    fires after the switch.
		//  - staged refs pointed into torn-down DOM; staged attachments
		//    rode along on the first send in the new chat.
		//
		// Before adding state to this component, ask whether it belongs to
		// the conversation or to the view. If the conversation: reset here.
		// (Bound pages are not reset: binding belongs to the chat session.)
		chat.messages = [];
		messageMetadata = new Map();
		liveReplies.clear();
		titleDone = false;
		titleRetried = false;
		suggestedProjectId = null;
		isAwaitingResponse = false;
		turnPhase.reset();
		isGhost = isTemporaryRoute(route);
		danglingTurn = false;
		queuedMessages = [];
		input = "";
		attachments.items = [];
		attachments.dragActive = false;
		// A model picked for a new chat is for that chat alone.
		models.backToDefault();
		// Reset page create tracking (for auto-open)
		tools.reset();

		if (!routeConversationId || isNewChat(route)) {
			// New chat - set chatId so permissions can sync when granted
			editAllowListStore.setChatId(newConversationId, isGhost);
			isLoading = false;
			return;
		}

		isLoading = true;
		void loadRouteConversation(routeConversationId, signal);
	}

	/** Load the conversation a route change switched to, unless another switch overtakes it. */
	async function loadRouteConversation(id: string, signal: AbortSignal) {
		try {
			if (!(await loadTranscript(id, signal))) return;
			resumeIfDangling();
			applyInterviewOpening(chat, id);
			applyRoomInterviewOpening(chat, id, gettingStarted.state);
			// The picker is deliberately left alone on a tab switch: a chat is
			// not pinned to the model that last answered it, so it holds the
			// person's pick across chats, and an unpicked picker keeps showing
			// the slot default.
			await editAllowListStore.init(id);
		} catch (error) {
			// Aborts are expected: the tab switched again mid-load.
			if (error instanceof Error && error.name === "AbortError") return;
			console.error("[ChatView] Error loading conversation on tab change:", error);
		} finally {
			if (!signal.aborted) {
				isLoading = false;
				// Scroll to bottom after loading existing chat — but the
				// getting-started room opens on its cover.
				setTimeout(() => {
					if (!restoreScroll() && !openAtStart()) openAtNewest();
				}, 10);
			}
		}
	}

	// Rejoin a running turn when the connection or the screen comes back.
	//
	// Mount was the ONLY trigger before, which covers a reload and a tab switch
	// and nothing else — so a view that stayed mounted through a Wi-Fi handover
	// or a locked phone never reconnected, even though the box holds a turn for
	// five minutes precisely so it can be rejoined (live_turn.rs UNATTENDED_CAP).
	// The backend was already doing its half.
	$effect(() => {
		if (!active) return;
		const onBack = () => {
			if (document.visibilityState === "visible") resumeIfDangling();
		};
		window.addEventListener("online", onBack);
		document.addEventListener("visibilitychange", onBack);
		return () => {
			window.removeEventListener("online", onBack);
			document.removeEventListener("visibilitychange", onBack);
		};
	});

	// And when the wire drops while the screen is on. A failed fetch is a
	// TypeError; any other error is the box refusing (turn_in_progress, a
	// wallet), where rejoining would stream an old reply under a message the
	// box never saved — that one waits for the error card's Try again.
	$effect(() => {
		if (!active || chat.status !== "error") return;
		if (chat.error instanceof TypeError) resumeIfDangling();
	});

	// The sidebar's spinner and dot (chatActivity). This view reports its own
	// turn the moment it starts, ahead of the box's list; when the view lets
	// go (another chat, unmount) the box's list takes over, since the turn
	// keeps running there.
	let reportedRunning: string | null = null;
	function reportRunning(id: string | null) {
		if (reportedRunning && reportedRunning !== id) chatActivity.setLocalRunning(reportedRunning, false);
		if (id && reportedRunning !== id) chatActivity.setLocalRunning(id, true);
		reportedRunning = id;
	}
	$effect(() => {
		const running = !isGhost && turnPhase.working;
		const id = conversationId;
		untrack(() => reportRunning(running ? id : null));
	});
	onDestroy(() => reportRunning(null));
	// The tab moved on to something that is not a chat (a page, a person).
	onDestroy(() => rememberScroll(previousTabRoute, previousHistoryIndex));

	// Seen: this chat is on screen, loaded, and not mid-reply. Re-runs when a
	// reply finishes, so an answer watched as it arrived is never unread.
	let pageVisible = $state(typeof document === "undefined" || !document.hidden);
	$effect(() => {
		const onVis = () => (pageVisible = !document.hidden);
		document.addEventListener("visibilitychange", onVis);
		return () => document.removeEventListener("visibilitychange", onVis);
	});
	$effect(() => {
		if (!active || !pageVisible || isGhost || isLoading || isNewChat(tab.route)) return;
		if (turnPhase.working) return;
		const id = conversationId;
		untrack(() => chatActivity.markSeen(id));
	});

	// Load conversation data on mount
	onMount(() => {
		// (The project list used to be fetched here for the breadcrumb's name
		// and accent. The app layout already loads it, and nothing in this view
		// renders a project's name any more.)

		// Claim any prompt handed off from Home / ⌘K / "Ask this project"
		// (consume-once, synchronously — so only this freshly-opened chat sends it).
		const initialPrompt = pendingPrompt.take();
		// If the ask came from a project, bind this new chat to it before the
		// first message so the create path files it + grounds retrieval there.
		const seededProject = pendingPrompt.takeProject();
		if (seededProject) {
			projectStore.setDraft(conversationId, seededProject);
		}
		(async () => {
			// The profile's model pin needs no model list, so it is asked for
			// while the models load rather than after: a round trip saved, and
			// at launch it shares the request the theme and background make
			// (the client shares a GET already in flight).
			let profileDefaultModelId: string | undefined;

			const profilePromise = (async () => {
				try {
					const profile = await getAssistantProfile<{
						standard_model_id?: string;
						/** The same pin, from a box older than the Standard rename. */
						chat_model_id?: string;
					}>();
					profileDefaultModelId =
						profile.standard_model_id ?? profile.chat_model_id;
				} catch (error) {
					console.error("Failed to load assistant profile:", error);
				}
			})();

			// Models must load before the conversation (other code depends on
			// the model list).
			await getInitializationPromise();

			const tabConversationId = extractConversationId(tab.route);

			const conversationPromise = tabConversationId ? (async () => {
				try {
					await loadTranscript(tabConversationId);
					resumeIfDangling();
				} catch (error) {
					console.error("[ChatView] Error loading conversation:", error);
				}
			})() : null;

			await Promise.all([profilePromise, conversationPromise]);

			// After the load, not inside it: a failed fetch must still leave
			// the interview speaking rather than showing a blank room.
			applyInterviewOpening(chat, tabConversationId);
			applyRoomInterviewOpening(chat, tabConversationId, gettingStarted.state);

			// What the picker SHOWS, for every chat old or new: the owner's
			// standing preference, else the Virtues default. Deliberately not
			// the model that last answered this conversation — a chat is not
			// pinned to the model it opened with, so showing the last one
			// would name a model the next turn may not use.
			models.prefillDisplay(profileDefaultModelId);

			// Stage 3: Post-load tasks (depend on conversation being loaded)
			if (tabConversationId) {
				await editAllowListStore.init(tabConversationId);
			} else {
				editAllowListStore.setChatId(conversationId, isGhost);
			}

			isLoading = false;
			setTimeout(() => {
				if (!restoreScroll() && !openAtStart()) openAtNewest();
				enableTransitions = true;
			}, 50);

			// Auto-send the handed-off prompt on a brand-new chat. handleChatSubmit
			// queues internally if the instance isn't "ready" yet, so this is safe.
			if (initialPrompt && isNewChat(tab.route)) {
				handleChatSubmit(initialPrompt);
			}
		})();

		return () => {
			if (refreshDataTimeout) clearTimeout(refreshDataTimeout);
			tabSwitchAbortController?.abort();
		};
	});

	// An ask that reuses this new chat's tab after it mounted (asking from
	// Home or ⌘K while an empty new chat is on screen) is claimed here. The
	// mount above claims it first when the ask opened this view.
	$effect(() => {
		void pendingPrompt.asks;
		if (!active || isLoading || !isNewChat(tab.route)) return;
		const text = untrack(() => pendingPrompt.take());
		if (!text) return;
		const seeded = untrack(() => pendingPrompt.takeProject());
		if (seeded) untrack(() => projectStore.setDraft(conversationId, seeded));
		untrack(() => handleChatSubmit(text));
	});

	// Release chat instance on destroy
	onDestroy(() => {
		if (currentChatConversationId) {
			chatInstances.release(currentChatConversationId);
		}
	});

	// Deduplicated messages for rendering
	const uniqueMessages = $derived(chat?.messages ? deduplicateMessages(chat.messages) : []);

	/**
	 * Each user message's place among the user messages (its `exchange-N`
	 * anchor), and the last message's id, worked out once per render. Each row
	 * used to count the user messages before it, which is quadratic in the
	 * chat's length, on every streamed token.
	 */
	const exchangeIndexById = $derived.by(() => {
		const index = new Map<string, number>();
		let n = 0;
		for (const m of uniqueMessages) if (m.role === "user") index.set(m.id, n++);
		return index;
	});
	const lastMessageId = $derived(uniqueMessages[uniqueMessages.length - 1]?.id);

	/**
	 * A long chat draws only its latest messages, and earlier ones as you
	 * scroll up to them. Each drawn reply holds about seventy of Svelte's
	 * block records, nearly all from rendering its markdown, so a 300-message
	 * chat held tens of megabytes for messages nobody was looking at. Every
	 * message is still loaded; this is how many of the oldest are not drawn.
	 * Set when a transcript loads; a message that arrives later is always
	 * drawn, so nothing above the reader moves when a turn ends.
	 */
	const DRAWN_AT_FIRST = 60;
	const DRAWN_MORE = 60;
	let undrawnCount = $state(0);
	/** The chat `undrawnCount` was set for: a view reused for another chat draws all of that one. */
	let undrawnFor: string | null = $state(null);
	/** When the transcript was put on screen: the top edge waits out the first scroll to the bottom. */
	let drawnAt = 0;
	const undrawn = $derived(undrawnFor !== null && undrawnFor === conversationId ? undrawnCount : 0);
	const drawnMessages = $derived(undrawn > 0 ? uniqueMessages.slice(undrawn) : uniqueMessages);
	/** The drawn messages' ids. The rail numbers turns across the whole chat, as the rows' `exchange-N` ids do, and lists the drawn ones. */
	const drawnIds = $derived(new Set(drawnMessages.map((m) => m.id)));
	/** Until when the top edge holds off: a reveal scrolls past it, and drawing then would fight that scroll. */
	let edgeQuietUntil = 0;
	/** The top of the transcript, which draws earlier messages when it comes into view. */
	let earlierEdge: HTMLElement | null = $state(null);
	let drawingEarlier = false;

	/**
	 * Draw up to `count` more of the earlier messages, holding the reader where
	 * they are: the first message drawn before stays at the same place on
	 * screen. Corrected for a few frames where the browser does not anchor
	 * scrolling itself (WebKit before `overflow-anchor`), since rows drawn
	 * above would otherwise push the reader down.
	 */
	async function drawEarlier(count = DRAWN_MORE, until?: string) {
		// A reveal waits for a draw already under way; the top edge just
		// skips, since the draw under way moves it out of view anyway.
		for (let i = 0; until && drawingEarlier && i < 30; i++) await new Promise((r) => requestAnimationFrame(r));
		if (undrawn === 0 || drawingEarlier) return;
		const scroller = scrollContainer;
		const firstId = drawnMessages[0]?.id;
		const first = firstId ? scroller?.querySelector<HTMLElement>(`[data-message-id="${CSS.escape(firstId)}"]`) : null;
		// Where the first drawn row sits in the content, which a scroll does
		// not change: holding it there corrects only for what is drawn above
		// it, and never undoes the reader's own scrolling. Only where the
		// browser does not anchor scrolling itself (WebKit): Chromium and
		// Firefox already keep the row in place, and correcting there too
		// moved the reader by everything drawn.
		const anchorsItself = typeof CSS !== "undefined" && CSS.supports("overflow-anchor", "auto");
		const inContent = (el: HTMLElement) =>
			el.getBoundingClientRect().top - scroller!.getBoundingClientRect().top + scroller!.scrollTop;
		let at = first && scroller ? inContent(first) : undefined;
		drawingEarlier = true;
		const target = until ? uniqueMessages.findIndex((m) => m.id === until) : -1;
		undrawnCount = target >= 0 ? Math.max(0, Math.min(undrawn - count, target - 4)) : Math.max(0, undrawn - count);
		await tick();
		if (scroller && first && at !== undefined && !until && !anchorsItself) {
			for (let i = 0; i < 4; i++) {
				const now = inContent(first);
				if (Math.abs(now - at) >= 1) scroller.scrollTop += now - at;
				at = now;
				await new Promise((r) => requestAnimationFrame(r));
			}
		}
		drawingEarlier = false;
	}

	// The top of a long transcript draws the messages before it as it comes
	// into view, a little early, so scrolling up does not stop at an edge.
	$effect(() => {
		const edge = earlierEdge;
		const scroller = scrollContainer;
		if (!edge || !scroller || undrawn === 0) return;
		const seen = new IntersectionObserver(
			(entries) => {
				// Not while the chat is first scrolled to its newest message: the
				// view starts at the top, so the edge is in view for a moment.
				if (performance.now() - drawnAt < 1000 || performance.now() < edgeQuietUntil) return;
				if (entries.some((e) => e.isIntersecting)) void drawEarlier();
			},
			{ root: scroller, rootMargin: "800px 0px 0px 0px" },
		);
		seen.observe(edge);
		return () => seen.disconnect();
	});

	/** How long each stored reply's turn worked, from the span the box
	 *  records with the row (`startedAt`/`endedAt`), for the thinking line of
	 *  a turn this view did not watch. */
	const turnSeconds = $derived.by(() => {
		const out = new Map<string, number>();
		for (const m of uniqueMessages as { id: string; startedAt?: Date; endedAt?: Date }[]) {
			if (!m.startedAt || !m.endedAt) continue;
			const seconds = (m.endedAt.getTime() - m.startedAt.getTime()) / 1000;
			if (seconds >= 0) out.set(m.id, seconds);
		}
		return out;
	});
	/** The interview's opening plate is in this chat — mid-chat here,
	 *  not first as in the old standalone room — so the container must not
	 *  clip paint at its edge. Without this the plate lost both ends. */
	const roomHoldsPlate = $derived(uniqueMessages.some((m) => m.id === GS_INTERVIEW_OPENING_ID));

	// ── the rail ───────────────────────────────────────────────────────────
	// The owner's turns as an index down the left gutter. Not in the two
	// authored rooms: the interview and getting-started are a walk with their
	// own choreography, and a table of contents over a walk is furniture
	// arguing with the floor.
	/** The pane's width, which decides whether there is a gutter to put it in. */
	let pageWidth = $state(0);
	// Read on every streamed token, so it goes through a cache that reads
	// only the message that grew and keeps the same list while nothing shown
	// changed (railTurnsCache). A hidden kept chat draws no rail.
	const railOf = railTurnsCache();
	const NO_TURNS: RailTurn[] = [];
	let railShown: { all: RailTurn[]; drawn: Set<string>; out: RailTurn[] } | null = null;
	const railTurnList = $derived.by(() => {
		if (!active || mobileLayout.isMobile || inRoom || currentChatConversationId === INTERVIEW_CHAT_ID) return NO_TURNS;
		const all = railOf(uniqueMessages);
		if (railShown && railShown.all === all && railShown.drawn === drawnIds) return railShown.out;
		railShown = { all, drawn: drawnIds, out: all.filter((turn) => drawnIds.has(turn.id)) };
		return railShown.out;
	});

	/** The one line per step that carries its number — keyed by message id. */
	const eyebrowFor = $derived(
		eyebrowsFor(uniqueMessages as { id: string; subject?: string }[]),
	);


	function messageText(message: any): string {
		return (message.parts ?? [])
			.filter((p: any) => p.type === "text")
			.map((p: any) => p.text)
			.join("");
	}

	// Local input state
	let input = $state("");
	let inputFocused = $state(false);
	// What is typed after an open `@` in the composer, for the chat sky.
	let mentionQuery = $state<string | null>(null);

	/** Mention something from the chat sky in this chat's composer, the way
	 *  a dropped tab is mentioned (ChatInput takes MENTION_DROP_EVENT). */
	function mentionInComposer(url: string, label: string) {
		composerEl
			?.querySelector(`[${MENTION_DROP_ATTR}]`)
			?.dispatchEvent(new CustomEvent(MENTION_DROP_EVENT, { detail: { url, label, at: null } }));
	}
	// The hidden figure: "∴" or "therefore" sent into an empty chat opens the
	// three-body orbit instead of sending. Loaded only when asked for.
	let threeBodyOpen = $state(false);

	// Draft persistence — see state/drafts for why an unsent chat shares one key.
	const draftId = $derived(extractConversationId(tab.route) ?? NEW_CHAT_DRAFT_ID);
	let draftTimer: ReturnType<typeof setTimeout> | null = null;
	$effect(() => {
		const id = draftId;
		const text = input;
		if (isGhost) return;
		if (draftTimer) clearTimeout(draftTimer);
		draftTimer = setTimeout(() => {
			draftTimer = null;
			writeDraft(id, text);
		}, 250);
	});
	onDestroy(() => {
		// A tab closed inside the debounce window still keeps its draft.
		if (draftTimer) {
			clearTimeout(draftTimer);
			draftTimer = null;
			if (!isGhost) writeDraft(draftId, input);
		}
	});

	// Auto-focus chat input when new chat tab becomes active
	$effect(() => {
		if (!active || !isEmpty || isLoading) return;
		// Small delay to ensure DOM is ready
		const t = setTimeout(() => {
			inputFocused = true;
		}, 50);
		return () => clearTimeout(t);
	});

	// Whether the server has said no automatic title will be written to this
	// chat again. Reset per chat; the server decides from who wrote the
	// title, so asking once after opening an old chat costs a no-op call.
	let titleDone = $state(false);
	let titleRetried = false;
	let refreshDataTimeout: ReturnType<typeof setTimeout> | null = null;

	// The skill chip in the composer, and the skill the last sent message
	// ran as. The chip stays until it is taken off, and each message it rides
	// starts with its `/name`, which runs that turn as the skill. Approving a
	// tool or regenerating answers the same turn, so they keep it.
	let composerSkill = $state<SkillSummary | null>(null);
	let turnSkill = $state<string | null>(null);

	async function skillOf(text: string): Promise<string | null> {
		const m = /^\/([a-z][a-z0-9-]{1,39})(?=\s|$)/.exec(text);
		if (!m) return null;
		if (!skills.loaded) await skills.load();
		return skills.names.has(m[1]) ? m[1] : null;
	}

	// Retrieval scope. 'scoped' (grounded in a project's items only) still
	// exists on the wire and in the retriever — what's gone is the pill above
	// the composer that switched it, which was a permanent piece of chrome for
	// a setting almost nobody moved. Every chat is 'open': the whole graph,
	// with the project up-weighted when there is one. If scoped comes back it
	// belongs somewhere it can be explained, not as a two-state word.
	const chatMode = 'open' as const;

	// Sync selected model with store (only on initial load). Still a prefill,
	// not a choice — record it as one.
	$effect(() => {
		models.adoptStoreSelection();
	});

	// Derived state for layout mode
	// Also gate on isLoading to prevent flashing "new chat" while fetching an existing conversation
	let isEmpty = $derived(uniqueMessages.length === 0 && !isLoading);

	// TODO(2026-11-25): the owner asked to hide the tiles and the notes line on
	// home for now. Show them again by setting this to true, or delete them.
	const SHOW_HOME_WIDGETS: boolean = false;
	/** Home is showing: the day's headline and the composer, on the painting. */
	const showsHome = $derived(isEmpty && !isGhost && !threeBodyOpen && attachments.count === 0);
	// The shell reads this instead of looking for `.home` with `:has()`.
	$effect(() => {
		const id = tab.id;
		homeShown.set(id, active && showsHome);
		return () => homeShown.set(id, false);
	});
	/**
	 * The first home after the app opens comes in piece by piece (`.intro`
	 * below, timings in the styles). The class comes off once the pieces
	 * have landed, so a home shown again later appears the ordinary way.
	 */
	let intro = $state(false);
	$effect(() => {
		if (!showsHome || !takeIntro()) return;
		intro = true;
		const done = setTimeout(() => (intro = false), 1360);
		return () => {
			clearTimeout(done);
			intro = false;
		};
	});
	// The interview's close. Three witnesses, any one suffices: the tool
	// result in this session (the transient data part — see chatInstances),
	// a write_it_up part in the loaded transcript (a reload after the close),
	// or the box saying the document stands (the HTTP path wrote it, or the
	// transcript's tool part didn't survive). Once closed, the composer
	// retires: the drafter runs once, so a message typed here now would reach
	// nothing — the page is where corrections go.
	// The getting-started room re-renders its top whenever the derived
	// state changes (a source lands, the interview closes elsewhere, a skip).
	// `untrack` on the transcript: the rebuild assigns it, and reading it
	// tracked would re-run this effect on its own write.
	$effect(() => {
		const state = gettingStarted.state;
		const convId = currentChatConversationId;
		if (!inRoom) return;
		// Never while a turn is streaming: the transcript is the SDK's to
		// write then. Reading `status` here re-runs this once it settles.
		if (chat.status !== "ready") return;
		untrack(() => applyRoomInterviewOpening(chat, convId, state));
	});
	$effect(() => {
		if (inRoom) gettingStarted.start();
	});

	/** A turn just settled in the room, so ask the box where the walk stands.
	 *
	 *  The server narrates the coda the moment the assistant's turn is on
	 *  disk (see api/chat.rs), but the CLIENT only learns a step moved on the
	 *  store's 30-second poll — so the ending sat unread while the person
	 *  typed their next message over the top of it. Asking on `ready` closes
	 *  that window: the answer moves the walk signature, and the effect below
	 *  re-reads the chat with the new lines in it. */
	let lastTurnStatus: string | null = null;
	$effect(() => {
		const status = chat.status;
		const wasStreaming = lastTurnStatus === "streaming" || lastTurnStatus === "submitted";
		lastTurnStatus = status;
		if (!inRoom) return;
		if (status !== "ready" || !wasStreaming) return;
		untrack(() => void gettingStarted.refresh());
	});

	// The getting-started interview's opening, revealed as a turn arrives
	// (see state/openingReveal).
	const reveal = new OpeningRevealController(() => chat?.messages ?? []);
	$effect(() => {
		if (!gettingStarted.revealOpening) return;
		if (!reveal.hasOpening()) return;
		gettingStarted.revealOpening = false;
		untrack(() => reveal.start());
	});
	onDestroy(() => reveal.stop());

	/** The room speaks server-side, so when its state moves the chat has
	 *  new lines in it. Re-read on any change of the walk — the step
	 *  statuses and the interview's start are the whole of it. */
	let lastWalk: string | null = null;
	$effect(() => {
		const st = gettingStarted.state;
		if (!inRoom || !st) return;
		const walk =
			st.steps.map((x) => `${x.id}:${x.status}`).join("|") + `|${st.interview_started_at ?? ""}`;
		if (lastWalk === null) {
			lastWalk = walk;
			return;
		}
		if (lastWalk === walk) return;
		lastWalk = walk;
		if (chat.status !== "ready") return;
		untrack(() => void reloadMessages());
	});

	const interviewClosedPart = $derived(
		currentChatConversationId === INTERVIEW_CHAT_ID ? findWriteItUpOutput(uniqueMessages) : null,
	);
	const interviewClosed = $derived(
		currentChatConversationId === INTERVIEW_CHAT_ID &&
			(chatInstances.narrativeDocumentPageId !== null ||
				interviewClosedPart !== null ||
				setupStateStore.done("narrative_identity_ready")),
	);
	const interviewDocumentPageId = $derived(
		interviewClosedPart?.document_page_id ?? chatInstances.narrativeDocumentPageId,
	);


	// The chat's title, from the persisted session so it stays in step with the
	// sidebar. It is no longer DRAWN here: a title fixed to the top-left of the
	// pane restated what the tab above it already said, and doubled as a rename
	// affordance nobody looked for. Renaming lives where the name is shown —
	// double-click it in the page bar, right-click the tab, or the sidebar row.
	const chatTitle = $derived(
		chatSessions.sessions.find((s) => s.conversation_id === conversationId)?.title ?? "",
	);
	const chatStartedAt = $derived(
		chatSessions.sessions.find((s) => s.conversation_id === conversationId)?.first_message_at || undefined,
	);
	// The essay title must not repeat this (EssayTitle).
	const firstUserText = $derived.by(() => {
		const first = uniqueMessages.find((m) => m.role === "user");
		return first ? first.parts.filter((p: any) => p.type === "text").map((p: any) => p.text).join("") : "";
	});
	// Home's headline, measured as you send the first message, so the essay
	// title can fly from it. Cleared when the flight ends.
	let carryFrom = $state<CarryFrom | null>(null);
	function measureHomeHeadline() {
		if (!isEmpty || !chatEssay.on || inRoom || inInterview || isGhost) return;
		const h = scrollContainer?.closest(".page-container")?.querySelector<HTMLElement>(".init-hero .headline");
		if (!h) return;
		const r = h.getBoundingClientRect();
		carryFrom = { left: r.left, top: r.top, fontSize: parseFloat(getComputedStyle(h).fontSize) };
	}

	// Adopt the stored title into the tab label.
	//
	// The route registry stamps a new chat tab "Chat" because at parse time the
	// title isn't known — it lives in the session list, which may not have
	// loaded yet. Openers that HAVE a title (the Desk, Home, chat history) pass
	// it along, so this only bites on the paths that don't: a deep link, a
	// restored tab, "open beside". The label then stayed "Chat" forever, which
	// was survivable while the pane also printed the title and is not now.
	//
	// Placeholders only — a label the user has renamed by hand must not be
	// overwritten by the server's copy.
	// Compared lowercased: openers have spelled it both "New chat" and
	// "New Chat", and an exact match left every tab opened the other way
	// wearing the placeholder for good.
	const PLACEHOLDER_LABELS = new Set(["chat", "new chat", "temporary chat"]);
	$effect(() => {
		if (!chatTitle || !tab) return;
		if (!PLACEHOLDER_LABELS.has(tab.label.toLowerCase())) return;
		// Never write a label that is already there. This effect READS
		// `tab.label` and WRITES it, so it is only safe while every write
		// changes the value — and the guard above assumed a saved title is
		// never itself a placeholder. A chat actually titled "New Chat" breaks
		// that assumption: the write lands, `updatePane` hands back a fresh
		// `panes` array, the effect re-runs on the same placeholder and writes
		// again. The result is `effect_update_depth_exceeded`, which takes the
		// whole window's reactivity down, and it reads as a sidebar bug because
		// WindowTabBar's DnD effect rebuilds on every `panes` change and lands
		// on top of the stack trace.
		if (tab.label === chatTitle) return;
		windowShellStore.updateTab(tab.id, { label: chatTitle });
	});

	// A real, saved chat the user can act on (not the empty new-chat state, not a ghost).
	// Getting started has no menu: it cannot be deleted or renamed, and its
	// header holds one control, the door.
	const canManageChat = $derived(!isEmpty && !isGhost && !inRoom);
	// The menu shows on every chat, a temporary one included: it is the one
	// fixed control in the corner, and on an empty chat it holds the choices
	// that only make sense before the first message — the project, and
	// whether the chat is kept at all.
	const showChatMenu = $derived(!inRoom);

	// The Share modal (api::publications): the conversation's words, read-only.
	let sharing = $state(false);

	async function deleteThisChat() {
		// Read before the delete: the title comes off the session row that is
		// about to go, and Undo has to put back the tab this closes.
		const name = chatTitle;
		const reopen = routeIfOpen(`/chat/${conversationId}`);
		try {
			windowShellStore.closeTabsByRoute(`/chat/${conversationId}`);
			await deleteChat(conversationId);
			chatSessions.remove(conversationId);
			windowShellStore.invalidateViewCache("chat");
			notifyTrashed({ kind: "chat", id: conversationId, name, reopen });
		} catch (e) {
			console.error("[ChatView] Failed to delete chat:", e);
			toast.error(`Your server couldn't delete "${name}"`, {
				description: "It's still here. Try again",
			});
		}
	}

	// On the desktop the chat's menu is a view action: its ⋮ sits at the end
	// of the page's action toolbar, where every view's actions go, rather
	// than in the corner of the conversation beside its first message.
	$effect(() => {
		if (!showChatMenu || mobileLayout.isMobile) return paneActions.set(tab.id, []);
		return paneActions.set(tab.id, [
			{ id: "chat-options", label: "Chat options", icon: "mynaui:dots-vertical", run: openChatMenu },
		]);
	});

	// The About page asks the chat to show where something appears.
	$effect(() => {
		if (!active || isContextView) return;
		const onReveal = (e: Event) => {
			const { chatId, messageId } = (e as CustomEvent<RevealMessageDetail>).detail;
			if (chatId === conversationId && revealMessage(messageId)) e.preventDefault();
		};
		window.addEventListener(REVEAL_MESSAGE, onReveal);
		return () => window.removeEventListener(REVEAL_MESSAGE, onReveal);
	});

	/** Scroll a message into view and tint it briefly. False when it is not on screen. */
	function revealMessage(messageId: string): boolean {
		const find = () => scrollContainer?.querySelector<HTMLElement>(`[data-message-id="${CSS.escape(messageId)}"]`);
		// Loaded but not drawn yet: draw back to it, then show it once. If it
		// is still not there, nothing more is tried.
		if (undrawn > 0 && uniqueMessages.slice(0, undrawn).some((m) => m.id === messageId)) {
			edgeQuietUntil = performance.now() + 1500;
			void drawEarlier(0, messageId).then(() => {
				const drawn = find();
				if (drawn) showRevealed(drawn);
			});
			return true;
		}
		const el = find();
		if (!el) return false;
		edgeQuietUntil = performance.now() + 1500;
		showRevealed(el);
		return true;
	}

	function showRevealed(el: HTMLElement) {
		// Under reduced motion the jump is instant; the wash stays, since it
		// says which message you came for.
		el.scrollIntoView({ block: "start", behavior: reducedMotion() ? "auto" : "smooth" });
		lightUp(el);
	}

	function openChatMenu(e?: MouseEvent) {
		const button = e?.currentTarget as HTMLElement | null | undefined;
		const rect = button?.getBoundingClientRect() ?? new DOMRect(window.innerWidth - 48, 8, 28, 28);
		const items: ContextMenuItem[] = [];
		// Offered only while it can still be true: a turn that has been sent
		// cannot be taken back out of storage.
		// On the phone, home's background is changed from here; the desktop has
		// its corner button.
		if (isEmpty && !isGhost && mobileLayout.isMobile) {
			items.push({
				id: "background",
				label: "Change background",
				icon: "mynaui:image",
				action: () => {
					mobileLayout.backgroundOpen = true;
				},
			});
		}
		if (isEmpty) {
			items.push({
				id: "temporary",
				label: "Temporary chat",
				icon: "mynaui:incognito",
				checked: isGhost,
				dividerAfter: true,
				action: toggleGhost,
			});
		}
		// Filed by url once saved, by draft until then; the same menu either
		// way. A temporary chat has nowhere to be filed.
		if (!isGhost) {
			items.push(...projectMenuItems(targetForTab(tab)).map((i) => ({ ...i, dividerBefore: false })));
		}
		if (canManageChat && conversationId) {
			items.push({
				id: "share",
				label: "Share chat…",
				description: "A read-only link to the conversation",
				icon: "mynaui:share",
				action: () => {
					sharing = true;
				},
			});
		}
		items.push({
			id: "essay",
			label: "Essay layout",
			description: "Replies set like a written page",
			icon: "mynaui:book-open",
			checked: chatEssay.on,
			action: () => chatEssay.toggle(),
		});
		if (canManageChat) {
			items.push({
				id: "delete",
				label: "Delete chat",
				icon: "mynaui:trash",
				variant: "destructive",
				dividerBefore: true,
				action: deleteThisChat,
			});
		}
		contextMenu.show(
			{ x: rect.right, y: rect.bottom },
			items,
			{
				anchor: { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
				placement: "bottom-end",
			},
		);
	}

	// Generate title after first assistant response
	async function generateTitle() {
		if (titleDone || chat.messages.length < 2) return;
		// The interview keeps the name it was seeded with. Its transcript is
		// the most private text on the box, and a generated title puts a
		// summary of it in the sidebar — this chat had renamed itself after
		// the person's own childhood. The server refuses this too (the id
		// decides, never the client); this only saves the round trip.
		if (conversationId === INTERVIEW_CHAT_ID || isGettingStartedChat(conversationId)) {
			titleDone = true;
			return;
		}

		try {
			const data = await setChatTitle<{
				title?: string;
				done?: boolean;
				suggested_project_id?: string | null;
			}>({
				chatId: conversationId,
				messages: chat.messages.map((m) => ({
					role: m.role,
					content: m.parts.find((p) => p.type === "text")?.text || "",
				})),
			});

			// The server answers every ask with the title it has, generated or
			// kept, and `done` once it will never write another. A server that
			// predates `done` generated on every ask, so its answer stops us.
			titleDone = data.done ?? true;
			if (data.suggested_project_id) suggestedProjectId = data.suggested_project_id;
			if (data.title) {
				windowShellStore.updateTab(tab.id, { label: data.title });
				// Optimistically seed the shared session store so the header
				// breadcrumb (and any store-bound surface) updates immediately,
				// without waiting on the server-persist → refetch round-trip.
				chatSessions.applyTitle(conversationId, data.title);
			}
		} catch (error) {
			// Non-critical, but a chat left with its first message as its name
			// stays that way, since the next ask only comes with the next send.
			// One retry, for this chat only.
			if (!titleRetried) {
				titleRetried = true;
				const id = conversationId;
				setTimeout(() => {
					if (conversationId === id) void generateTitle();
				}, 4000);
			}
		}
	}

	$effect(() => {
		const composer = composerEl;
		const scroller = scrollContainer;
		if (!composer || !scroller) return;
		return observeComposerReserve(composer, scroller);
	});

	/**
	 * Replies this view watched arrive. Their words keep fading in after the
	 * stream ends rather than being rebuilt as plain text (see Markdown's
	 * `animate`); a reply loaded from history never fades.
	 */
	const liveReplies = new SvelteSet<string>();
	$effect(() => {
		if (chat?.status !== "streaming") return;
		const last = chat.messages[chat.messages.length - 1];
		if (last?.role === "assistant") untrack(() => liveReplies.add(last.id));
	});

	// The end of a turn changes heights above a reader scrolled into it, and
	// WebKit does not anchor scroll. `.pre` so the reading line is measured
	// before the DOM takes the change.
	let releaseHold: (() => void) | null = null;
	let wasRunning = false;
	$effect.pre(() => {
		const running = chat?.status === "streaming" || chat?.status === "submitted";
		if (wasRunning && !running && scrollContainer) {
			releaseHold?.();
			releaseHold = holdReadingPosition(scrollContainer);
		}
		wasRunning = running;
	});
	onDestroy(() => releaseHold?.());

	/**
	 * Where a room opens. A chat opens at its newest message; the
	 * getting-started room opens at the TOP, on the cover — the painting is
	 * the first thing in it and the first thing anyone should see, and on a
	 * short window the walk's own length was starting it half scrolled off.
	 * Only on load: once the person is in the conversation, new turns pull
	 * the view down as they do anywhere else.
	 */
	/** Save the scroll of the place this view is leaving in the tab's history. */
	function rememberScroll(route: string, historyIndex: number) {
		if (scrollContainer && route) saveScroll(tab.id, historyIndex, route, scrollContainer.scrollTop);
	}

	/** Back or Forward to a place seen before: open where you were. */
	function restoreScroll(): boolean {
		const top = savedScroll(tab.id, tab.historyIndex, tab.route);
		const scroller = scrollContainer;
		if (top === undefined || !scroller) return false;
		// The place was saved against the chat as it was drawn then; draw it
		// whole so the same offset lands on the same words.
		if (undrawn > 0) {
			undrawnCount = 0;
			void tick().then(() => scroller.scrollTo({ top, behavior: "instant" }));
			return true;
		}
		scroller.scrollTo({ top, behavior: "instant" });
		return true;
	}

	function openAtStart(behavior: ScrollBehavior = "instant") {
		if (inRoom) {
			scrollContainer?.scrollTo({ top: 0, behavior });
			return true;
		}
		return false;
	}

	/**
	 * Whether the reader has scrolled up out of the newest turn. Drives the
	 * jump-to-latest button above the composer; the threshold is generous so
	 * the last line's own padding does not count as "away".
	 */
	let awayFromEnd = $state(false);
	$effect(() => {
		const scroller = scrollContainer;
		if (!scroller) return;
		const measure = () => {
			awayFromEnd = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight > 240;
		};
		measure();
		// The transcript growing, and the scroller itself resizing (a phone's
		// keyboard, a rotation), both move the end without a scroll event.
		const content = new ResizeObserver(measure);
		content.observe(scroller);
		if (scroller.firstElementChild) content.observe(scroller.firstElementChild);
		scroller.addEventListener("scroll", measure, { passive: true });
		return () => {
			content.disconnect();
			scroller.removeEventListener("scroll", measure);
		};
	});

	/**
	 * Open on the newest message and stay there while the first rows draw.
	 * Rows can grow just after the first frame (highlighted code, images,
	 * fonts), and WebKit does not hold the bottom when they do, so the end
	 * can slide below the fold. For about a third of a second, or until the
	 * reader scrolls, wheels, touches or types, it is put back at the bottom.
	 */
	function openAtNewest() {
		const scroller = scrollContainer;
		if (!scroller) return;
		scrollToBottom("instant");
		let moved = false;
		const stop = () => (moved = true);
		const events = ["wheel", "touchstart", "keydown", "pointerdown"] as const;
		for (const e of events) scroller.addEventListener(e, stop, { passive: true, once: true });
		let frames = 0;
		const hold = () => {
			if (moved || ++frames > 20) {
				for (const e of events) scroller.removeEventListener(e, stop);
				return;
			}
			if (scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight > 2) scroller.scrollTop = scroller.scrollHeight;
			requestAnimationFrame(hold);
		};
		requestAnimationFrame(hold);
	}

	function scrollToBottom(behavior: ScrollBehavior = "smooth") {
		if (scrollContainer) {
			scrollContainer.scrollTo({
				top: scrollContainer.scrollHeight,
				behavior: reducedMotion() ? "auto" : behavior
			});
		}
	}

	// A send scrolls once more when its message is on screen. The scroll at
	// Enter runs before the SDK appends the message, and a smooth scroll
	// keeps the target it started with: it stopped at the old end, and the
	// message landed just below it, out of view.
	let followSend = false;
	$effect(() => {
		const last = chat?.messages[chat.messages.length - 1];
		if (!followSend || last?.role !== "user") return;
		followSend = false;
		void tick().then(() => scrollToBottom("smooth"));
	});

	async function handleChatStop() {
		// Stop the client-side stream
		chat.stop();

		// And drop anything waiting behind it. Stop is the one gesture that has
		// to mean "nothing more": the queue used to survive it and then drain
		// the instant the drain effect saw `ready` again, so stopping a turn
		// with three follow-ups queued sent all three. The SDK's `stop()`
		// resolves rather than throwing, so `handleChatSubmit`'s `finally`
		// clears `isAwaitingResponse` and the effect fires immediately.
		//
		// Handed back to the composer rather than discarded when there is just
		// one, since a queued line is something the person typed and has not
		// seen sent. More than one cannot go in a single-line composer, so they
		// are dropped — the chips are gone from the screen either way.
		if (queuedMessages.length === 1 && !input.trim()) {
			input = queuedMessages[0];
		}
		queuedMessages = [];

		// Mark the in-flight assistant message as user-stopped so the "Stopped"
		// notice shows immediately (reload reads the persisted subject='cancelled').
		// Only the reply being written: stopped before it existed, the last
		// assistant message is the PREVIOUS turn's, which was not stopped.
		const tail = uniqueMessages[uniqueMessages.length - 1];
		const stoppedId = tail?.role === "assistant" ? tail.id : undefined;
		if (stoppedId) {
			const existing = messageMetadata.get(stoppedId) ?? {};
			messageMetadata.set(stoppedId, { ...existing, stopped: true });
			// $state(Map) doesn't track .set() — reassign so the chip re-renders live.
			messageMetadata = new Map(messageMetadata);
		}

		// Also notify the backend to cancel the agent loop
		try {
			await cancelChat(conversationId);
		} catch (e) {
			console.error('[ChatView] Failed to cancel chat:', e);
		}
		// The box saves the stopped turn once its loop has wound down, after
		// this returns. Read usage once it has, and once more for a slow one.
		setTimeout(turnWritten, 1500);
		setTimeout(turnWritten, 5000);
	}

	/** Move a new chat's tab from "/chat" to its own id. The route is what a
	 *  reload reopens, so it moves the moment the box has the turn: a reload
	 *  mid-reply then rejoins the turn instead of opening a blank chat while
	 *  the reply finishes unseen. A temporary chat keeps its route; the box
	 *  has nothing to reopen. */
	async function promoteNewChatRoute() {
		if (isGhost || !isNewChat(tab.route)) return;
		const newRoute = `/chat/${conversationId}`;
		// Set first, so `onRouteChange` reads the move as this conversation
		// getting its id rather than a switch that resets the view.
		previousTabRoute = newRoute;
		windowShellStore.updateTab(tab.id, { route: newRoute });
		// The draft key moves with the route; a debounced write of the cleared
		// composer to the old key would be dropped and the sent text would come
		// back in the next new chat.
		writeDraft(NEW_CHAT_DRAFT_ID, "");
		await editAllowListStore.markChatCreated();
		windowShellStore.invalidateViewCache("chat");
	}

	// The box has stored the chat and the user's message before its first
	// byte (`store_user_turn` runs ahead of the stream), so "streaming" is the
	// earliest moment the new route is sure to reopen something.
	$effect(() => {
		if (chat.status !== "streaming") return;
		untrack(() => void promoteNewChatRoute());
	});

	async function handleChatSubmit(value: string) {
		let messageToSend = value.trim();
		if (messageToSend) measureHomeHeadline();

		// The one slash command, and it does exactly what the door does: leave.
		// It used to also skip connect_ai, which was the key out of a locked
		// app; nothing is locked now, so the room keeps its place and you come
		// back to it from the sidebar. Deterministic and client-side; the model
		// never sees it. Any other slash text sends.
		if (messageToSend === SKIP_COMMAND) {
			input = "";
			void goto("/chat");
			return;
		}

		if (isEmpty && /^(∴|therefore)$/i.test(messageToSend)) {
			input = "";
			threeBodyOpen = true;
			return;
		}

		// Track E1: block sending if an attachment isn't supported by the active
		// model — the capability banner prompts a switch instead.
		if (models.capabilityIssue) return;

		if (!messageToSend && attachments.count === 0) return;

		turnSkill = await skillOf(messageToSend);

		// After an error the SDK sits in "error" until something clears it,
		// and nothing did: Send greyed out, Enter queued the text into a chip
		// that never drained, the draft gone. The next message IS the
		// recovery — clear the card and send it.
		if (chat.status === "error") chat.clearError();

		if (chat.status !== "ready" || turnPhase.working) {
			// Queue text; attachments stay staged and ride along when the drain
			// effect re-sends this once the current turn finishes.
			queuedMessages = [...queuedMessages, messageToSend];
			input = "";
			// The queued chip is the message for now; Enter still brings the
			// reader down to it.
			scrollToBottom("smooth");
			return;
		}
		input = "";

		// Capture + clear attachments as AI SDK file parts. The snapshot is what
		// goes back in the tray if this send never reaches the box (see the catch):
		// `items` is replaced wholesale on every change, so the reference is stable.
		const stagedBeforeSend = attachments.items;
		const files = attachments.takeAsFileParts();
		// Everything after sendMessage resolves — the title, the session refresh —
		// is inside the same try. Without this flag a throw from any of THOSE
		// would put an already-sent message back in the composer and its files
		// back in the tray, next to the copies sitting in the transcript.
		let handedOff = false;

		// A new turn answers the dangling one, whatever it was.
		danglingTurn = false;

		// New turn → clear any leftover Deep Research panel from the previous turn.
		chatInstances.clearSubagents(conversationId);

		// The turn is working from here, before the network round-trip.
		isAwaitingResponse = true;
		turnPhase.beginSend();
		await tick(); // Flush DOM so the indicator renders before the network call

		// Auto-scroll to bottom on submit, and again once the message lands.
		followSend = true;
		scrollToBottom("smooth");

		try {
			// Sync permissions to backend BEFORE sending (so AI tool calls have them during streaming)
			// add_permission endpoint handles chat creation via INSERT OR IGNORE INTO chats.
			// Ghost chats are never created server-side, so skip this.
			if (!isGhost && isNewChat(tab.route) && editAllowListStore.hasItems) {
				await editAllowListStore.markChatCreated();
			}

			// No `text` key when nothing was typed: the SDK appends a text part
			// for any non-null text, and an EMPTY text block is a 400 from
			// Anthropic that then rode in this chat's history forever (every
			// later Claude turn failed; Grok did not care). An attachment on
			// its own is a complete message — no filler words on the person's
			// behalf.
			await chat.sendMessage(
				files.length > 0
					? messageToSend
						? { text: messageToSend, files }
						: { files }
					: { text: messageToSend },
			);

			handedOff = true;

			if (chat.messages.length >= 2 && !isGhost && !titleDone) {
				await generateTitle();
				await chatSessions.refresh();
			}

			if (refreshDataTimeout) {
				clearTimeout(refreshDataTimeout as any);
			}
			refreshDataTimeout = setTimeout(() => {
				turnWritten();
				refreshDataTimeout = null;
			}, 2000);
		} catch (error) {
			console.error("[handleChatSubmit] Error:", error);
			// Nothing was sent, so nothing should have been consumed. Both the
			// text and the files were already cleared on the optimistic path;
			// hand them back rather than leaving the person to retype and
			// re-drag. A staged ref comes back inside the text, since it was
			// serialized into it before the send — flattened, but not lost.
			//
			// Narrow on purpose. A transport failure does NOT land here —
			// measured: the SDK keeps it, the message is already in
			// `chat.messages` with its file parts, and ChatError offers "Try
			// again". What reaches this catch is a throw BEFORE sendMessage
			// resolves, the permissions sync above being the one in the path
			// today, where nothing entered the transcript to retry from.
			if (!handedOff) {
				input = messageToSend;
				attachments.restore(stagedBeforeSend);
			}
		} finally {
			// A send that failed before its message was added leaves no
			// scroll waiting for the next one.
			followSend = false;
			isAwaitingResponse = false;
			turnPhase.endSend();
		}
	}

	/**
	 * A reply button from a `show` or `offer_skill` call: its words go as the owner's next
	 * message. Not through the composer, whose draft and staged files are the
	 * person's and stay where they are.
	 */
	async function sendChoice(text: string): Promise<boolean> {
		// The same recovery the composer makes: the next message clears an error.
		if (chat.status === "error") chat.clearError();
		if (chat.status !== "ready" || turnPhase.working) return false;
		// An `offer_skill` button sends `/name …`, which runs the turn as
		// that skill, as typing it would.
		turnSkill = await skillOf(text);
		danglingTurn = false;
		chatInstances.clearSubagents(conversationId);
		isAwaitingResponse = true;
		turnPhase.beginSend();
		await tick();
		followSend = true;
		scrollToBottom("smooth");
		try {
			await chat.sendMessage({ text });
			setTimeout(turnWritten, 2000);
			return true;
		} catch (error) {
			console.error("[sendChoice] Error:", error);
			return false;
		} finally {
			// A send that failed before its message was added leaves no
			// scroll waiting for the next one.
			followSend = false;
			isAwaitingResponse = false;
			turnPhase.endSend();
		}
	}

	// Track C: drain the queue when the assistant goes idle.
	$effect(() => {
		if (
			chat.status === "ready" &&
			queuedMessages.length > 0 &&
			!isAwaitingResponse
		) {
			const [next, ...rest] = queuedMessages;
			queuedMessages = rest;
			handleChatSubmit(next);
		}
	});

	function removeQueued(index: number) {
		queuedMessages = queuedMessages.filter((_, i) => i !== index);
	}

	// Flip the current (empty) chat into a temporary/ghost chat, or back. Only
	// allowed before the first message — we can't retroactively un-persist a turn.
	function toggleGhost() {
		if (!isEmpty) return;
		isGhost = !isGhost;
		// A temporary chat has no Model row, so it does not keep a pick.
		if (isGhost) models.backToDefault();
		// The allow list has to know: a ghost's grants stay in the box's memory
		// and never become rows.
		if (conversationId) editAllowListStore.setChatId(conversationId, isGhost);
		// The tab says what the chat is, and its route is what a reload or a
		// restored window reopens, so both follow the switch. The route moves
		// first in `previousTabRoute` so the navigation handler reads this as
		// the same conversation, not a switch — a switch would clear the
		// draft being typed. A label the user renamed by hand is left alone.
		const route = isGhost ? "/chat?temporary=1" : "/chat";
		previousTabRoute = route;
		windowShellStore.updateTab(tab.id, {
			route,
			icon: isGhost ? "mynaui:incognito" : "atlas:chats",
			...(PLACEHOLDER_LABELS.has(tab.label.toLowerCase()) && {
				label: isGhost ? "Temporary chat" : untitled("chat"),
			}),
		});
	}

	// Publish this chat's state to the phone shell, whose top-right button is
	// modal: ghost toggle while the chat is empty (compose would be a no-op),
	// compose once a conversation exists. Only the active view speaks; the
	// cleanup keeps a stale claim from surviving a view swap.
	$effect(() => {
		if (!mobileLayout.isMobile || !active) return;
		mobileLayout.setChatChrome({
			empty: isEmpty,
			ghost: isGhost,
			toggleGhost,
			project: isGhost ? null : (chatProject ?? null),
			showProjectMenu: showProjectChipMenu,
			showChatMenu: showChatMenu ? openChatMenu : undefined,
		});
		return () => mobileLayout.setChatChrome(null);
	});
</script>

<!-- The project your server suggests for a chat in none: under the title in
     the essay layout, above the first message otherwise. -->
{#snippet projectSuggestion(name: string)}
	<span class="suggestion-words">Add to <span class="suggestion-name">{name || untitled("project")}</span>?</span>
	<button type="button" class="suggestion-button suggestion-yes" onclick={acceptSuggestion}>Add</button>
	<button type="button" class="suggestion-button" onclick={declineSuggestion}>No</button>
	<button type="button" class="suggestion-button" onclick={openAddToProject}>Other project</button>
{/snippet}

{#if conversationId && canManageChat}
	<ShareSheet
		open={sharing}
		producer={{ kind: "chat", id: conversationId }}
		onClose={() => (sharing = false)}
	/>
{/if}

{#if lightbox}
	<MediaLightbox
		src={lightbox.src}
		alt={lightbox.alt}
		originRect={lightbox.rect}
		onClose={() => (lightbox = null)}
	/>
{/if}

{#if !chat}
	<!-- wait for chat to initialize -->
{:else if isContextView}
	{#await import("$lib/components/chat/ContextViewPanel.svelte") then { default: ContextViewPanel }}
		<ContextViewPanel {conversationId} {active} onCompacted={reloadMessages} />
	{/await}
{:else}
	<div
		class="chat-root"
		role="presentation"
		use:dropZone={{
			accepts: hasFiles,
			onActive: (active) => (attachments.dragActive = active),
			// The composer is a ProseMirror editor inside this root
			// (lib/document/composer.ts), and it attaches files dropped on
			// itself and cancels the drop. The drop still bubbles here, and
			// dropZone skips a drop that was already cancelled, so the files
			// are added once.
			onDrop: (e) => {
				if (e.dataTransfer?.files?.length) attachments.add(Array.from(e.dataTransfer.files));
			},
		}}
	>
		<div class="chat-container">
			<!-- Main chat area -->
			<div class="chat-area" class:ghost={isGhost}>
				<!-- Top-right chrome: the Getting started door, and on the phone the
				     chat's menu. On the desktop the menu is a view action in the
				     page's action toolbar (paneActions), and the chat's project is
				     in its path; the phone has no toolbar. -->
				<div class="chat-topbar-right">
					{#if inRoom}
						<!-- One door. A glyph through the walk, and a word
						     ("Stop for now") once the interview is underway,
						     which is the one beat with no controls of its own.
						     Nothing else lives up here — progress is numbered in
						     the chat, on the axis the eye is already reading
						     along. -->
						<GettingStartedDoor />
					{/if}
				</div>
				<div class="page-container" class:is-empty={isEmpty} class:home={showsHome} class:intro class:essay={chatEssay.on && !inRoom && !inInterview} class:carrying={carryFrom !== null} style:--composer-card-height={isEmpty && composerCardHeight ? `${composerCardHeight}px` : null} bind:clientWidth={pageWidth}>
					<!-- Messages area -->
					<div
						bind:this={scrollContainer}
						class="flex-1 overflow-y-auto chat-layout"
						class:visible={!isEmpty}
					>
						<div
							class="messages-container"
							class:bleeds={uniqueMessages[0]?.id === INTERVIEW_OPENING_ID ||
								roomHoldsPlate ||
								inRoom}
							class:room={inRoom}
						>
							{#if inRoom && uniqueMessages.length > 0}
								<!-- The frontispiece, at the measure of the words.
								     It ran the full width of the pane as an oil
								     painting and made the room read as two products
								     stacked. -->
								<RoomCover />
							{/if}
							{#if chatEssay.on && !inRoom && !inInterview && !isGhost && uniqueMessages.length > 0}
								<!-- The essay layout's head: the chat's name as the page's
								     one title, and a details line under it. -->
								<header class="essay-head">
									{#key conversationId}
										<EssayTitle
											title={chatTitle}
											firstMessage={firstUserText}
											startedAt={chatStartedAt}
											from={carryFrom}
											oncarried={() => (carryFrom = null)}
											onrename={(t) => void renameRef(`/chat/${conversationId}`, t)}
										/>
									{/key}
									<p class="essay-details">
										{#if chatProject}
											<span>Project:</span>
											<ProjectChip
												project={chatProject}
												title={`${chatProject.name}: project options`}
												onclick={showProjectChipMenu}
												oncontextmenu={showProjectChipMenu}
											/>
										{:else if suggestedProject}
											{@render projectSuggestion(suggestedProject.name)}
										{:else}
											<button type="button" class="essay-add-project" onclick={openAddToProject}>
												<Icon icon="mynaui:plus" width="14" />Add to project
											</button>
										{/if}
									</p>
								</header>
							{/if}
							{#if !chatEssay.on && suggestedProject && !inRoom && !inInterview && !isGhost && uniqueMessages.length > 0}
								<p class="suggestion-line">{@render projectSuggestion(suggestedProject.name)}</p>
							{/if}
							{#if undrawn > 0}
								<div class="earlier-edge" bind:this={earlierEdge}>
									<button type="button" class="earlier-button" onclick={() => void drawEarlier()}>
										Show earlier messages
									</button>
								</div>
							{/if}
							{#each drawnMessages as message (message.id)}
								{@const isUserMessage = message.role === "user"}
								{@const exchangeIndex = isUserMessage ? (exchangeIndexById.get(message.id) ?? -1) : -1}
								<div
									class="flex {isUserMessage
										? 'justify-end'
										: 'justify-start'}"
									id={isUserMessage
										? `exchange-${exchangeIndex}`
										: undefined}
								>
									<div
										class="message-wrapper"
										class:bleeds={message.id === INTERVIEW_OPENING_ID || message.id === GS_INTERVIEW_OPENING_ID}
										class:prose--essay={message.role === "assistant" && chatEssay.on && !inRoom && !inInterview}
										class:settled={isSettledLine(message)}
										class:user-has-attachment={isUserMessage &&
											message.parts.some((p: any) => p.type === "file")}
										data-message-id={message.id}
										data-subject={message.subject}
										data-role={message.role}
										data-agent-id={messageMetadata.get(
											message.id,
										)?.agentId || "general"}
									>
										{#if message.role === "checkpoint"}
											<!-- Compaction checkpoint message -->
											{@const checkpointPart = message.parts.find((p: any) => p.type === "checkpoint")}
											{#if checkpointPart}
												<CompactionCheckpoint
													version={(checkpointPart as any).version}
													messagesSummarized={(checkpointPart as any).messagesSummarized || (checkpointPart as any).messages_summarized}
													summary={(checkpointPart as any).summary}
													timestamp={(checkpointPart as any).timestamp}
												/>
											{/if}
										{:else if message.role === "assistant"}
											{@const citationContext =
												buildCitationContextFromParts(
													message.parts,
												)}
											{@const isLastMessage = message.id === lastMessageId}
											{@const isStreaming = turnPhase.working && isLastMessage}
											<!-- Narration, tool calls and reasoning go to the thinking
											     block; the reply starts at bodyFromIndex (see splitTurn). -->
											<!-- A hidden kept chat reads its reply untracked, so a
											     reply streaming behind another tab does not split
											     the turn and re-render its markdown on every token.
											     Shown again, `active` changes and both catch up. -->
											{@const turn = active ? splitTurn(message.parts, isStreaming) : untrack(() => splitTurn(message.parts, isStreaming))}

											{@const subagents =
												isLastMessage
													? chatInstances.getSubagents(
															conversationId,
														)
													: []}
											{#if subagents.length > 0}
												<SubagentPanel {subagents} />
											{/if}

											{#if !inInterview && (turn.hasThinkingContent || (isStreaming && isLastMessage))}
												<!-- Interview room excluded: the companion below is
												     its one indicator, and the model's reasoning
												     about the person must never surface as chrome
												     in the room built on their own account. -->
												<ThinkingBlock
													isThinking={isStreaming}
													startedAt={turnPhase.startedAt}
													stalled={isStreaming && turnPhase.stalled}
													toolCalls={turn.toolParts}
													reasoningContent={turn.reasoning}
													narration={turn.narration}
													browseStep={isStreaming
														? chatInstances.getBrowseStep(conversationId)
														: undefined}
													seconds={turnPhase.secondsFor(message.id) ||
														turnSeconds.get(message.id) ||
														0}
													land={!stopReason(messageMetadata.get(message.id)) &&
														!chat.error}
													agentMode={turnSkill ?? 'chat'}
												/>
											{/if}
											<TurnFigures parts={message.parts} />

											{#if eyebrowFor.has(message.id)}
												<StepEyebrow stepId={eyebrowFor.get(message.id)!} />
											{/if}
											{#each message.parts as part, partIndex (part.type === "text" ? `text-${partIndex}` : (part as any).toolCallId || `part-${partIndex}`)}
												{#if part.type === "text" && part.text.trim() && partIndex >= turn.bodyFromIndex}
													{@const shown = active ? reveal.revealed(message.id, part.text) : untrack(() => reveal.revealed(message.id, part.text))}
													<!-- No `text-base`. Size and leading are `--md-body-*`,
													     which resolve to the same 1rem/1.5 Tailwind was
													     setting - one declaration, so a change to the
													     register reaches chat rather than passing it by. -->
													<div
														class="text-foreground assistant-response"
													>
														{#if Markdown}
															<Markdown
																content={shown.content}
																isStreaming={isStreaming || shown.arriving}
																animate={isStreaming || shown.arriving || liveReplies.has(message.id)}
																citations={citationContext}
																refVariant={chatEssay.on && !inRoom && !inInterview ? "quiet" : "link"}
															/>
														{/if}
														{#if (message.id === INTERVIEW_OPENING_ID && partIndex === 0) || (message.id === GS_INTERVIEW_OPENING_ID && reveal.plateReady)}
															<!-- Right under the heading, wider than the column:
															     one fictional life on one wire, α toward Ω. The
															     table that follows lists the same chapters. -->
															<ChapterLifeline />
														{/if}
													</div>
											{:else if part.type === "file"}
												<MessageFile part={part as any} onOpenImage={openLightbox} />
											{:else if part.type.startsWith("tool-") && (part as any).state === "output-available" && (part as any).output?.permission_needed}
												<!-- Any gated tool (a skill run or delete, sql_write, …) awaiting the user's "I allow" -->
												{@const output = (part as any).output}
												<PageBindingInline
													entityId={output.entity_id}
													entityType={output.entity_type}
													entityTitle={output.entity_title}
													message={output.message}
													permissionMode={true}
													onAllow={handlePermissionAllow}
													onDeny={() => {}}
												/>
											{:else if part.type === "tool-record_introductions"}
												<!-- Nothing here: the receipt goes under the whole
												     turn, not wherever in it the model reached for
												     the tool. See after this loop. -->
											{:else if part.type === "tool-write_it_up" && inRoom && (part as any).state === "output-available" && (part as any).output?.document_page_id}
												<!-- In the getting-started room the interview closes inline
												     and the chat goes on: the two doors, here — and the
												     plate with them. The close ANSWERS THE OPENING, which
												     was a lifeline of a fictional life at the top of the
												     interview; this is the same drawing made of their own
												     chapters, and it only reads as an answer if it sits at
												     the moment of the close. It stood above the composer
												     until 2026-09-16, where it was permanent furniture and
												     every later message pushed in above it. -->
												{@const out = (part as any).output}
												<InterviewClosedCard
													pageId={out.document_page_id}
													chaptersWritten={out.chapters_written ?? 0}
													alreadyExisted={out.document_already_existed ?? false}
													chaptersError={out.chapters_error ?? null}
												/>
												{#if !out.chapters_error}
													<ChapterLifelineLive />
												{/if}
											{:else if part.type === "tool-write_it_up"}
												<!-- Nothing inline: the standing card in place of the composer
												     holds the two doors (it used to render here as well, so the
												     same tiles showed twice), and a REFUSED close (the box's
												     gate saying "not yet") is the interviewer's to relay in
												     prose, never a card. -->
											{:else if part.type === "tool-create_page" && (part as any).state === "output-available"}
												{@const output = (part as any).output}
												{#if output?.page_id}
													<PageEditResult
														type="page_created"
														title={output.title}
														pageId={output.page_id}
														onOpenPage={(id) => {
													// Open the created page WITHOUT creating a split: beside the
													// chat only when already in split view, else a new tab here.
													windowShellStore.openRouteInSplitOrActive(`/page/${id}`);
												}}
														/>
												{/if}
											{:else if part.type === "tool-edit_page" && (part as any).state === "output-available"}
												{@const output = (part as any).output}
												{#if output?.needs_binding}
													<PageBindingInline
														entityId={output.page_id}
														entityTitle={output.page_title}
														message={output.message}
														onBind={bindPage}
													/>
												{:else if output?.edit}
													{@const editPageId = output.edit.page_id}
													{#await import("$lib/components/chat/EditDiffCard.svelte") then { default: EditDiffCard }}
														<EditDiffCard
															status={output.applied ? 'applied' : 'failed'}
															pageId={editPageId}
															find={output.edit.find || ''}
															replace={output.edit.replace || ''}
															isFullReplace={isFullReplace(output.edit)}
															onViewPage={editPageId ? () => {
																// View the edited page WITHOUT creating a split: beside the
																// chat only when already in split view, else a new tab here.
																windowShellStore.openRouteInSplitOrActive(`/page/${editPageId}`);
															} : undefined}
														/>
													{/await}
												{/if}
											{:else if part.type === "tool-skill" && (part as any).input?.action === "setup" && (part as any).state === "output-available"}
											{@const out = (part as any).output}
											{@const madeId = out?.skill_id}
											{#if madeId && out?.status !== "check_failed"}
												<!-- The receipt for a skill the assistant made or
												     changed, with a way to turn it off. -->
												<SkillProposalCard
													skillId={madeId}
													name={out.name}
													description={out.description}
													schedule={out.schedule}
													capabilities={out.capabilities ?? []}
													estimatedCostPerDay={out.estimated_cost_per_day}
													enabled={out.enabled !== false}
													lifecycle={out.lifecycle}
													updated={out.status === "updated"}
													hasView={out.has_view ?? null}
												/>
											{/if}
											{:else if part.type === "tool-show" && (part as any).state !== "output-error"}
												<!-- Drawn in the reply where the model called it. A failed
												     one falls through to the error branch below. -->
												<Show
													part={part as any}
													active={isLastMessage && !isStreaming}
													working={isStreaming}
													onChoose={sendChoice}
													onOpenRows={(ref) => windowShellStore.openRouteBeside(ref, (part as any).output?.title || "Query")}
												/>
											{:else if part.type === "tool-offer_skill" && (part as any).state === "output-available" && (part as any).output?.message}
												<!-- A skill chat suggests: one button, which sends the
												     skill's `/name` and the request as your next message. -->
												{@const offerOut = (part as any).output}
												{#await import("$lib/components/chat/show/ShowChoices.svelte") then { default: ShowChoices }}
													<ShowChoices
														title={offerOut.title}
														context={offerOut.context}
														options={[offerOut.button]}
														active={isLastMessage && !isStreaming}
														onChoose={() => sendChoice(offerOut.message)}
													/>
												{/await}
											{:else if part.type === "tool-code_interpreter"}
												{@const toolPart = part as any}
												{@const status = toolStatus(toolPart, isStreaming)}
												{@const isError = status === "failed" || status === "unfinished"}
												{#await import("$lib/components/chat/CodeInterpreterCard.svelte") then { default: CodeInterpreterCard }}
													<CodeInterpreterCard
														status={status === "running" ? 'running' : isError ? 'error' : 'success'}
														code={toolPart.input?.code || ''}
														output={toolPart.output ?? (isError ? { error: status === "unfinished" ? "This didn't finish." : toolPart.errorText } : undefined)}
													/>
												{/await}
											{:else if part.type === "tool-send_imessage" && ((part as any).state === "output-available" || ((part as any).state === "input-available" && isStreaming))}
												{@const sent = part as any}
												{@const out = sent.state === "output-available" ? sent.output : undefined}
												<!-- The message itself, once the model has written it. A
												     failed send falls through to the error branch below. -->
												{#await import("$lib/components/chat/SentMessageCard.svelte") then { default: SentMessageCard }}
													<SentMessageCard
														outboxId={out?.outbox_id}
														initial={out
															? {
																	state: out.state,
																	recipient: out.to,
																	person_id: out.person_id,
																	handle: out.handle,
																	body: out.text,
																	send_at: out.send_at,
																	attachments: out.attachments ?? [],
																}
															: undefined}
														scheduled={out?.scheduled ?? false}
														to={out?.to ?? sent.input?.to ?? ""}
														text={out?.text ?? sent.input?.text ?? ""}
														onOpenPerson={(id) => windowShellStore.openRouteInSplitOrActive(`/person/${id}`)}
													/>
												{/await}
											{:else if part.type === "tool-delete_data" && (part as any).state === "output-available" && (part as any).output?.awaiting_owner && (part as any).output?.deletion_id}
												{@const out = (part as any).output}
												<!-- A deletion the assistant proposed: what it covers, and
												     the Delete that only you can press. A later call that
												     only checks on one leaves nothing here. Loaded when a
												     reply holds one, so the chat home doesn't carry it
												     before its first paint. -->
												{#await import("$lib/components/chat/DeletionCard.svelte") then { default: DeletionCard }}
													<DeletionCard deletionId={out.deletion_id} summary={out.summary ?? ""} />
												{/await}
											{:else if (part.type === "tool-create_task" || part.type === "tool-update_task") && (part as any).state === "output-available"}
												{@const out = (part as any).output}
												<!-- The tasks themselves, with working checkboxes. A failed
												     call falls through to the error branch below. -->
												<TaskCard
													tasks={out?.tasks ?? (out?.task ? [out.task] : [])}
													verb={part.type === "tool-create_task" ? "added" : "updated"}
												/>
											{:else if part.type === "tool-connection" && (part as any).state === "output-available" && (part as any).output?.receipts?.length}
												<!-- What changed in a connected service, one card per write.
												     Reads leave nothing here; they are in the thinking block. -->
												<ConnectionReceiptCard receipts={(part as any).output.receipts} />
											{:else if part.type === "tool-generate_image"}
												{@const gen = part as any}
												{#if gen.state === "output-available" && gen.output?.url}
													<figure class="generated-image">
														<MessageFile
															part={{
																mediaType: "image/*",
																url: gen.output.url,
																filename: gen.output.prompt || gen.input?.prompt || "Generated image",
															}}
															onOpenImage={openLightbox}
														/>
													</figure>
												{:else if gen.state === "output-error"}
													<div class="tool-error mb-3 text-sm text-error p-3 bg-error-subtle rounded-lg">
														Image generation failed{gen.errorText ? ` — ${gen.errorText}` : ""}.
													</div>
												{:else}
													<div class="generating-image">
														<Icon icon="mynaui:image" width="16" />
														<span>Generating image…</span>
													</div>
												{/if}
												{:else if part.type.startsWith("tool-") && (part as any).state === "output-error" && !inInterview && !turnMovedPast(message.parts, partIndex)}
													{@const errorText = (part as any).errorText as string | undefined}
													{@const errorDetail = toolErrorDetail(errorText)}
													<!-- Only a failure the turn ENDED on: it is what the person
													     got instead of an answer. One the model recovered from
													     is in the thinking block (see turnMovedPast).
													     A live static tool part carries no `toolName` (only its
													     `tool-<name>` type); a reloaded row does. Read the name
													     off the type so the line never says "Error:  failed".
													     The text was written for the model: its first line is
													     the message, and the column list it was handed sits
													     behind a disclosure. -->
													<div
														class="tool-error mb-3 text-sm text-error p-3 bg-error-subtle rounded-lg"
													>
														<span class="font-medium">Your assistant couldn't finish</span>
														{(part as any).toolName ?? part.type.slice("tool-".length)}.
														Ask it to try again, or narrow what you asked for.{#if errorText}
															{toolErrorSummary(errorText)}{/if}
														{#if errorDetail}
															<details class="mt-2">
																<summary class="cursor-pointer text-xs opacity-80">Details</summary>
																<pre class="mt-1 whitespace-pre-wrap font-mono text-xs opacity-90">{errorDetail}</pre>
															</details>
														{/if}
													</div>
												{/if}
											{/each}
											{#if introductionsRecorded(message)}
												<!-- Under the words, always: the model may call the
												     tool before it writes its sentence, and a receipt
												     printed above the sentence it belongs to is what
												     made this read backwards. -->
												<IntroductionsRecorded fields={introductionsRecorded(message)} />
											{/if}
											{#if message.subject === "gs:graduated"}
												<!-- The room's last line names what now exists; these
												     are the way in to each thing it named. Under the
												     sentence, never instead of it. -->
												<GraduatedDoors />
											{/if}
											{@const stop = stopReason(messageMetadata.get(message.id))}
											{#if stop}
												<StoppedNotice reason={stop} />
											{/if}

										{:else}
											{@const fileParts = message.parts.filter((p: any) => p.type === "file")}
											{#if fileParts.length > 0}
												<div class="msg-attachments">
													{#each fileParts as fp, i (i)}
														<MessageFile part={fp as any} compact onOpenImage={openLightbox} />
													{/each}
												</div>
											{/if}
											{@const userText = message.parts
												.filter((p: any) => p.type === "text")
												.map((p: any) => p.text)
												.join("")}
											{#if userText.trim()}
												<UserMessage text={userText} />
											{/if}
										{/if}
									</div>
								</div>
							{/each}


							{#if inRoom}
								<!-- The step's controls, right under what the room
								     just said: pinned above the composer they sat a
								     screen away from it on a short chat. -->
								<RoomControls />
							{/if}
							{#if currentChatConversationId === INTERVIEW_CHAT_ID}
								{#if interviewClosed}
									<!-- The close answers the opening: the same plate, drawn from
									     the chapters the person just named. -->
									<ChapterLifelineLive />
								{/if}
								<!-- One mark, two poses: the ∴ moving while a turn works,
								     the same ∴ holding still while it does not. Always
								     something in the margin, so nothing jumps when the turn
								     starts — and the room is never empty of its occupant. -->
								{#if turnPhase.working}
									<Composing label="Composing a reply" />
								{:else}
									<RestingMark />
								{/if}
							{:else if inInterview}
								{#if reveal.chars || turnPhase.working}
									<Composing label="Composing a reply" />
								{:else}
									<RestingMark />
								{/if}
							{:else if turnPhase.awaitingReply}
								<!-- The turn before its reply exists: from Send until the
								     box's first event, which can be seconds while it
								     compacts. The block inside the reply takes over from
								     the same clock, so the count does not restart. -->
								<div class="flex justify-start">
									<div class="message-wrapper" class:prose--essay={chatEssay.on && !inRoom && !inInterview} data-role="assistant">
										<ThinkingBlock
											isThinking={true}
											startedAt={turnPhase.startedAt}
											stalled={turnPhase.stalled}
											toolCalls={[]}
											agentMode={turnSkill ?? 'chat'}
										/>
									</div>
								</div>
							{/if}

							<!-- A turn the box began and never finished. Not an error —
							     nothing failed on the wire, the box simply stopped
							     existing mid-turn — so it gets the same quiet chip as
							     the other partial endings rather than the error card,
							     plus the one thing the person actually needs, which is
							     a way to ask again without retyping. -->
							{#if danglingTurn && !chat.error}
								<div class="dangling-turn">
									<StoppedNotice reason="no_reply" />
									<button
										type="button"
										class="dangling-retry"
										onclick={() => {
											danglingTurn = false;
											void chat.regenerate();
										}}
									>
										Try again
									</button>
								</div>
							{/if}

							<ChatError
											error={chat.error ?? null}
											onRetry={() => void retryLastTurn()}
											recommendedName={models.recommendedFallback?.displayName}
											onSwitchAndRetry={models.recommendedFallback
												? switchToRecommendedAndRetry
												: undefined}
										/>
						</div>
					</div>

					<!-- The turns index, in the gutter beside the column. Outside the
					     scroller so it holds still while the transcript moves, and only
					     once the pane is wide enough to have a gutter — below that the
					     column takes the whole pane and the rail would sit on the words. -->
					{#if !isEmpty && pageWidth >= 1000}
						<Rail
							items={railTurnList}
							scroller={scrollContainer}
							topOf={(turn, scroller) => topOfElement(scroller, turn.anchor)}
							label="Turns in this chat"
						/>
					{/if}

					{#if isEmpty && threeBodyOpen}
						{#await import("$lib/components/chat/ThreeBody.svelte") then { default: ThreeBody }}
							<ThreeBody onClose={() => (threeBodyOpen = false)} />
						{/await}
					{:else if isEmpty && !isGhost && attachments.count === 0}
						<!-- Home: the day as a headline and the composer, on the painting
						     (the tiles and notes line are hidden, SHOW_HOME_WIDGETS). On a
						     computer the painting is the window's and the pane draws no
						     paper while home shows; the phone has no window behind the
						     page, so home draws it here. It yields to staged
						     attachments, whose chips grow upward from the composer. -->
						{#if mobileLayout.isMobile}
							<div class="home-scene" aria-hidden="true" transition:fade={{ duration: 500 }}>
								<Background position="70% 100%" />
							</div>
						{/if}
						<!-- A site of yours as the background fills the pane behind
						     home and takes clicks wherever home has nothing of its
						     own. It loads once home shows, and again with the theme,
						     which the site reads when it opens. -->
						{#if background.shown.kind === "site"}
							{@const site = background.shown}
							<div class="home-site" transition:fade={{ duration: 500 }}>
								{#await import("$lib/components/skills/FaceFrame.svelte") then { default: FaceFrame }}
									{#key `${site.skillId}:${background.appearance}`}
										<FaceFrame skillId={site.skillId} fill />
									{/key}
								{/await}
							</div>
						{/if}
						<div class="init-hero" out:fade={{ duration: 200 }}>
							<HomeHero />
						</div>
						{#if !mobileLayout.isMobile && !inRoom && !inInterview}
							<div class="home-nav" out:fade={{ duration: 200 }}>
								<HomeQuickNav />
							</div>
						{/if}
						{#if SHOW_HOME_WIDGETS}
							<div class="home-tiles-wrap" out:fade={{ duration: 200 }}>
								<HomeTiles currentChatId={conversationId}>
									{#snippet lead()}
										<HomeNotes />
									{/snippet}
								</HomeTiles>
							</div>
						{/if}
						<!-- Loaded once home shows, so the control and its popover
						     stay out of the chat home's first paint. -->
						{#await import("$lib/components/backgrounds/BackgroundControl.svelte") then { default: BackgroundControl }}
							<BackgroundControl />
						{/await}
					{/if}

					{#if isEmpty && isGhost}
						<div
							class="ghost-hero"
							in:fade={{ duration: 300 }}
							out:fly={{ y: -14, duration: 300, easing: cubicInOut }}
						>
							<Icon icon="mynaui:incognito" width="22" class="ghost-hero-glyph" />
							<h1 class="ghost-hero-title">Temporary chat</h1>
							<p class="ghost-hero-note">This chat isn't saved, and your assistant won't remember it. Closing the tab ends it.</p>
						</div>
					{/if}

					<!-- ChatInput -->
					<div
						bind:this={composerEl}
						class="chat-input-wrapper"
						class:is-empty={isEmpty}
						class:has-messages={!isEmpty}
						class:transitions-enabled={enableTransitions}
						class:focused={inputFocused}
						class:drag-active={attachments.dragActive}
					>
						{#if !isEmpty && awayFromEnd}
							<button
								type="button"
								class="jump-to-end"
								class:working={turnPhase.working}
								onclick={() => scrollToBottom("smooth")}
								aria-label={turnPhase.working ? "Scroll to latest (responding)" : "Scroll to latest"}
								title="Scroll to latest"
								transition:fade={{ duration: 150 }}
							>
								{#if turnPhase.working}
									<span class="jump-dots" aria-hidden="true"><i></i><i></i><i></i></span>
								{:else}
									<Icon icon="mynaui:arrow-down" width="16" />
								{/if}
							</button>
						{/if}
						{#if isGhost && !isEmpty}
							<div class="ghost-caption" in:fade={{ duration: 300 }}>
								<Icon icon="mynaui:incognito" width="12" />
								<span>Temporary chat · not saved</span>
							</div>
						{/if}
						<ComposerTray
							dragActive={attachments.dragActive}
							attachments={attachments.items}
							onRemoveAttachment={(id) => attachments.remove(id)}
							capabilityIssue={models.capabilityIssue}
							onSwitchModel={() => models.switchToCapable()}
							queued={queuedMessages}
							onRemoveQueued={removeQueued}
						/>
						{#if interviewClosed}
							<!-- The interview is over: no composer, the two doors instead. -->
							<InterviewClosedCard
								standing
								pageId={interviewDocumentPageId}
								chaptersWritten={interviewClosedPart?.chapters_written ?? 0}
								alreadyExisted={interviewClosedPart?.document_already_existed ?? false}
								chaptersError={interviewClosedPart?.chapters_error ?? null}
							/>
						{:else if inRoom && !gettingStarted.aiConnected}
							<!-- No model yet. The composer STAYS and says why it
							     cannot be used: the app is no longer closed off, so
							     the thing that genuinely does not work has to
							     explain itself where it is, rather than the whole
							     surface disappearing around it. -->
							<ChatInput
								bind:value={input}
								disabled={true}
								sendDisabled={true}
								maxWidth="max-w-full"
								inline={!isEmpty || !mobileLayout.isMobile}
								placeholder="Connect AI above to write here"
								onSubmit={() => {}}
							/>
						{:else}
						<ChatInput
							allowEmptySubmit={attachments.count > 0}
							onAttach={(f) => attachments.add(f)}
							bind:value={input}
							bind:focused={inputFocused}
							disabled={false}
							sendDisabled={turnPhase.working}
							isStreaming={turnPhase.working}
							maxWidth="max-w-full"
							inline={!isEmpty || !mobileLayout.isMobile}
							centered={isEmpty}
							glass={showsHome}
							placeholder={isGhost ? "Ask anything. This chat isn't saved" : undefined}
							onSubmit={(text) => handleChatSubmit(text)}
							onStop={() => handleChatStop()}
							bind:skill={composerSkill}
							bind:mentionQuery
							bind:cardHeight={composerCardHeight}
							plusItems={composerMenu}
						/>
						{/if}

					</div>
				</div>
			</div>
		</div>
	</div>
{/if}

<style>
	.chat-root {
		height: 100%;
		width: 100%;
		display: flex;
		position: relative;
	}

	.chat-container {
		display: flex;
		height: 100%;
		width: 100%;
		position: relative;
	}

	.chat-area {
		flex: 1;
		height: 100%;
		position: relative;
		overflow: hidden;
	}

	/* `.chat-topbar` and its title/input rules lived here. The pane no longer
	   prints the chat's name at all — the tab above it does, and one name per
	   thing is the rule. `.chat-topbar-right` (context ring, ghost toggle, ⋮)
	   stays; it holds controls, not a label. */

	.chat-topbar-right {
		position: absolute;
		top: 8px;
		right: 12px;
		z-index: 6;
		display: flex;
		align-items: center;
		gap: 6px;
	}



	.chat-topbar-right > :global(*) {
		animation: topbar-pop-in 260ms cubic-bezier(0.34, 1.4, 0.64, 1) backwards;
	}

	@keyframes topbar-pop-in {
		from {
			opacity: 0;
			transform: scale(0.7);
		}
		to {
			opacity: 1;
			transform: scale(1);
		}
	}

	/* A temporary chat is the ordinary page with one thing changed: the
	   composer's outline is dashed. Dashed is the shell's word for "not
	   kept" (what is done is solid, what has not happened is dashed), and it
	   leaves the pill the same weight as every other composer. */
	.chat-area.ghost :global(.chat-input-wrapper) {
		border-style: dashed;
	}

	/* Once the title has gone, the caption over the composer is what still
	   says the conversation is not being kept — seated on the input, where
	   the eye already is, rather than in a corner. */
	.ghost-caption {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 5px;
		padding-bottom: 0.5rem;
		font-size: 0.75rem;
		color: var(--color-foreground-subtle);
	}

	@media (prefers-reduced-motion: reduce) {
		.chat-topbar-right > :global(*) {
			animation: none;
		}
		.chat-input-wrapper.transitions-enabled,
		.chat-layout {
			transition: opacity 0.2s ease;
		}
	}

	.ghost-hero {
		position: absolute;
		left: 0;
		right: 0;
		/* 28px above the composer's card, and rising with it as text wraps. */
		bottom: calc(50% + 5px + var(--composer-card-height, 45px) + var(--home-lift));
		z-index: 2;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.375rem;
		text-align: center;
		padding: 0 1.5rem;
		pointer-events: none;
	}

	.ghost-hero-title {
		font-family: var(--font-serif);
		font-size: 1.75rem;
		font-weight: 400;
		color: var(--color-foreground);
	}

	.ghost-hero :global(.ghost-hero-glyph) {
		color: var(--color-foreground-subtle);
		margin-bottom: 0.25rem;
	}

	.ghost-hero-note {
		font-size: 0.875rem;
		color: var(--color-foreground-subtle);
	}

	/* ── The sky on an empty chat ──
	   Seated above center, so the phone's bottom-docked composer and rising
	   keyboard never crowd it. What it draws is ChatSky's, which takes its own
	   pointer events back for hover. */
	.init-hero {
		position: absolute;
		left: 0;
		right: 0;
		/* 18px above the composer's card, whose foot is 23px under the
		   middle (see .chat-input-wrapper.is-empty). */
		bottom: calc(50% - 5px + var(--composer-card-height, 45px) + var(--home-lift));
		z-index: 2;
		display: flex;
		align-items: center;
		justify-content: center;
		pointer-events: none;
		color: var(--color-foreground);
	}

	/* The row of places, 12px under the composer. */
	.home-nav {
		position: absolute;
		left: 0;
		right: 0;
		top: calc(50% + 36px - var(--home-lift));
		z-index: 2;
		display: flex;
		justify-content: center;
		pointer-events: none;
	}

	/* ── Home ──
	   The headline, the centered composer and the tiles under it, on the
	   painting: the window's on a computer (routes/(app)/+layout.svelte),
	   this one along the bottom of the page on the phone. */
	.home-scene {
		--strip-height: 33%;
		--strip-mask: var(--window-scene-mask);
		position: absolute;
		inset: 0;
		z-index: 0;
		pointer-events: none;
	}

	/* A site of yours as the background: under the headline and tiles
	   (z-index 2) and the composer (10), which pass clicks through their
	   empty space to it. */
	.home-site {
		position: absolute;
		inset: 0;
		z-index: 1;
	}

	/* The intro, about 0.95 s in all: the headline comes in as its letters
	   close up (130 to 600 ms), the composer rises 8 px (510 to 765), then
	   the row with the notes line and the switch, and the tiles 50 ms apart. `translate`
	   rather than `transform`, so it never fights the composer's glide or a
	   tile's hover. With reduced motion nothing here plays. */
	@media (prefers-reduced-motion: no-preference) {
		.page-container.intro .init-hero :global(.headline) {
			animation: intro-headline 470ms var(--ease-premium) 130ms backwards;
		}

		.page-container.intro .chat-input-wrapper.is-empty {
			animation: intro-rise 255ms var(--ease-premium) 510ms backwards;
		}

		.page-container.intro .home-nav {
			animation: intro-rise 220ms var(--ease-premium) 595ms backwards;
		}

		.page-container.intro .home-tiles-wrap :global(.tiles-head) {
			animation: intro-rise 220ms var(--ease-premium) 595ms backwards;
		}

		.page-container.intro .home-tiles-wrap :global(.layout > :not(.cards)),
		.page-container.intro .home-tiles-wrap :global(.cards > :nth-child(1)) {
			animation: intro-rise 290ms var(--ease-premium) 680ms backwards;
		}

		.page-container.intro .home-tiles-wrap :global(.cards > :nth-child(2)) {
			animation: intro-rise 290ms var(--ease-premium) 730ms backwards;
		}

		.page-container.intro .home-tiles-wrap :global(.cards > :nth-child(3)) {
			animation: intro-rise 290ms var(--ease-premium) 780ms backwards;
		}
	}

	@keyframes intro-headline {
		from {
			opacity: 0;
			letter-spacing: 0.12em;
		}
	}

	@keyframes intro-rise {
		from {
			opacity: 0;
			translate: 0 8px;
		}
	}

	.home-tiles-wrap {
		position: absolute;
		left: 0;
		right: 0;
		top: calc(50% + 72px - var(--home-lift));
		z-index: 2;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 18px;
		pointer-events: none;
	}

	/* Home is placed from the middle of the pane: the composer centered on
	   it and the headline above. The group rises by this much to sit a
	   little above the middle. With SHOW_HOME_WIDGETS on, the tiles below
	   need about 104px. */
	.page-container {
		--home-lift: 40px;
		height: 100%;
		position: relative;
	}

	.chat-layout {
		height: 100%;
		/* The plate in the interview's opening measures its bleed against
		   this scroller (cqw), never the viewport. */
		container-type: inline-size;
		opacity: 0;
		pointer-events: none;
		/* Fade + rise in as the composer glides down (matched to the ~400ms glide). */
		transform: translateY(10px);
		transition:
			opacity 0.32s ease,
			transform 0.4s cubic-bezier(0.76, 0, 0.24, 1);
		position: relative;
		z-index: 1;
		/* Keep scroll position stable as streamed content grows above the fold */
		overflow-anchor: auto;
		/* Scrollbar: inherited from the :root rule in app.css. This was the one
		   place in the app that got it right — standard properties, so overlay
		   behaviour survived — and the comment explaining why is now that
		   rule's comment. */
	}

	.chat-layout.visible {
		opacity: 1;
		transform: translateY(0);
		pointer-events: auto;
	}

	/* The reading measure is the TEXT column, 38rem (608px): about 80
	   characters of 16px Avenir a line, and the same column a page's text
	   takes, so switching between a chat and a page leaves the left edge
	   where it was. The 1.5rem side gutter sits outside it, so a narrow pane
	   loses gutter before it loses measure. The composer below matches. */
	.messages-container {
		max-width: calc(var(--reading-measure) + 2 * var(--reading-gutter));
		margin: 0 auto;
		width: 100%;
		padding: 1.5rem var(--reading-gutter) 10rem var(--reading-gutter);
		/* The docked composer's measured height (set by the observer in the
		   script) plus a breath of room, never less than the resting reserve.
		   The composer overlays the scroller rather than pushing it, so this is
		   the only thing keeping a tall draft off the last reply. */
		padding-bottom: max(10rem, calc(var(--composer-height, 0px) + 1.5rem));
		display: flex;
		flex-direction: column;
		gap: 1rem;
		position: relative;
		z-index: 1;
		/* Stop a growing streamed message from reflowing/repainting the whole list.
		   Safe here: the sticky .chat-input-wrapper is a sibling of the scroller,
		   not a descendant, so layout containment doesn't affect it. */
		contain: layout paint;
	}

	/* The interview's opening plate bleeds past the column (see
	   ChapterLifeline.svelte: it sizes itself in cqw of the scroller). Paint
	   containment would clip it at the column's edge, so the room that shows
	   it keeps layout containment only. */
	.messages-container.bleeds {
		contain: layout;
	}

	.chat-input-wrapper {
		position: absolute;
		bottom: 0;
		left: 0;
		right: 0;
		margin: 0 auto;
		width: 100%;
		max-width: calc(var(--reading-measure) + 2 * var(--reading-gutter));
		padding: 0 var(--reading-gutter) 2rem var(--reading-gutter);
		/* The composer's resting inset off the window edge. It sat at 78px,
		   a leftover of "1rem plus the floating tab bar's reserve" kept after
		   the bar went; on a desktop window that read as the composer
		   floating a hand's width above the bottom (Adam, 2026-09-14). The
		   phone override below sets its own. */
		padding-bottom: 1.5rem;
		background-color: var(--color-page);
		box-sizing: border-box;
		z-index: 10;
		/* Docked resting state. The empty state centers itself relative to this same
		   bottom-anchored box (bottom:50% + translateY) so the whole center→dock
		   travel is one interpolatable transition — no snap, no position swap. */
		transform: translateY(0);
		will-change: bottom, transform;
	}

	/* Rides the composer's top edge, so it climbs with a growing draft;
	   centered over the pill. */
	.jump-to-end {
		position: absolute;
		bottom: calc(100% + 0.5rem);
		left: 50%;
		margin-left: -1.125rem;
		display: grid;
		place-items: center;
		width: 2.25rem;
		height: 2.25rem;
		border-radius: var(--radius-full);
		border: 1px solid var(--color-border);
		background: var(--color-surface-elevated);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			color 0.15s ease,
			border-color 0.15s ease,
			translate 0.15s ease;
	}

	/* While a turn is working the arrow becomes the reply's pulse: three
	   dots in a travelling wave, so the reader scrolled up can see the
	   answer is still arriving below. */
	.jump-to-end.working {
		width: 2.75rem;
		height: 2.75rem;
		margin-left: -1.375rem;
	}

	.jump-dots {
		display: flex;
		gap: 0.25rem;
	}

	.jump-dots i {
		width: 0.3125rem;
		height: 0.3125rem;
		border-radius: var(--radius-full);
		background: var(--color-primary);
		opacity: 0.45;
	}

	@media (prefers-reduced-motion: no-preference) {
		.jump-dots i {
			animation: jump-dot-wave 1.2s ease-in-out infinite;
		}
		.jump-dots i:nth-child(2) {
			animation-delay: 0.15s;
		}
		.jump-dots i:nth-child(3) {
			animation-delay: 0.3s;
		}
	}

	@keyframes jump-dot-wave {
		0%,
		60%,
		100% {
			opacity: 0.45;
			transform: translateY(0);
		}
		30% {
			opacity: 1;
			transform: translateY(-2px);
		}
	}

	.jump-to-end:hover {
		color: var(--color-foreground);
		border-color: var(--color-border-strong);
		translate: 0 1px;
	}

	/* Track E1 — in-message media */
	.msg-attachments {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		margin-bottom: 0.5rem;
	}

	/* Track E2 — generated image */
	.generated-image {
		margin: 0.5rem 0;
	}

	.generating-image {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		margin: 0.5rem 0;
		padding: 0.5rem 0.75rem;
		border: 1px solid var(--color-border-subtle);
		border-radius: var(--radius-xl);
		background: var(--color-surface-elevated);
		font-size: 0.8125rem;
		color: var(--color-foreground-muted);
	}

	/* While files are over the chat, the composer box takes a ring in the drop
	   tint and a small lift, because it is where they will land. The ring comes
	   on at hover-in, and ChatInput's own transition takes it off at hover-out.
	   Under reduced motion it changes at once and has no lift. */
	.chat-input-wrapper.drag-active :global(.chat-input-container .chat-input-wrapper) {
		border-color: var(--color-primary);
		/* design-ok: the drop ring is drawn as a spread shadow so it adds no layout, and the lift marks the landing spot. */
		box-shadow:
			0 0 0 3px var(--drop-tint),
			0 10px 28px -14px color-mix(in srgb, var(--color-primary) 50%, transparent);
		transition-duration: var(--motion-hover-in);
	}

	@media (prefers-reduced-motion: reduce) {
		.chat-input-wrapper.drag-active :global(.chat-input-container .chat-input-wrapper) {
			/* design-ok: the same drop ring as above, without the lift. */
			box-shadow: 0 0 0 3px var(--drop-tint);
		}
	}

	.chat-input-wrapper.transitions-enabled {
		/* Deliberate ~600ms ease-in-out glide. The surface mask fades in only near
		   the end (delayed) so it doesn't read as a panel sliding over the messages. */
		transition:
			bottom 0.4s cubic-bezier(0.76, 0, 0.24, 1),
			transform 0.4s cubic-bezier(0.76, 0, 0.24, 1),
			background-color 0.22s ease 0.2s;
	}

	.chat-input-wrapper.is-empty {
		/* The bottom edge is fixed below the middle by half the one-row
		   composer's height (45px) plus the wrapper's own padding under it,
		   so a resting composer is centered. Anything that
		   grows it, the @ and / menus or a second line, opens upward and the
		   message box stays put. Centering on its own height moved the box
		   down by half of whatever opened. The hero and the tiles are placed
		   from the same middle. */
		bottom: calc(50% - 48px + var(--home-lift));
		transform: translateY(0);
		/* Nothing to mask when centered — let the background (incl. ghost field)
		   show through instead of a solid surface block around the composer. */
		background-color: transparent;
		background-image: none;
	}

	/* Phones dock the composer PERMANENTLY — no centered empty state, no
	   center→dock travel to animate, nothing to snap. The input rests on the
	   bottom and the keyboard pushes it up (main's content box shrinks under
	   it via --keyboard-inset). This block sits after the base rules on
	   purpose: it ties them on specificity, and cascade order is what lets it
	   win — an earlier version lived above them and silently lost. */
	/* The phone shell's bar floats over the view (MobileShell), so the
	   transcript starts below it. Home's day headline sits at the top left
	   under that bar, where a saved chat has its title. Home's painting
	   takes the lower part of the screen and fades up into the page, so the
	   headline sits on plain page. It ends a little under the composer,
	   fading out there too, so the town at the painting's foot sits just
	   above the composer and the door bar rests on plain page. */
	@media (max-width: 768px), (pointer: coarse) {
		/* The composer is docked here, so nothing is under it to stand beside. */
		.home-nav {
			display: none;
		}
		/* The painting stays put on the screen when the keyboard opens. The
		   keyboard shrinks main from the bottom (--keyboard-inset) and the
		   door bar leaves, so both terms are added back: the keys cover the
		   painting's foot instead of pushing it up. */
		.home-scene {
			top: auto;
			bottom: calc(var(--shell-dock-height, 0px) + 40px - var(--keyboard-inset, 0px));
			height: calc((100% + var(--keyboard-inset, 0px)) * 0.48);
			-webkit-mask-image: linear-gradient(transparent, #000 40%, #000 88%, transparent);
			mask-image: linear-gradient(transparent, #000 40%, #000 88%, transparent);
		}
		.messages-container {
			padding-top: calc(1.5rem + var(--shell-bar-inset, 0px));
		}
		.init-hero {
			top: calc(var(--shell-bar-inset, 0px) + 20px);
			bottom: auto;
			justify-content: flex-start;
			padding: 0 24px;
		}
	}

	@media (max-width: 768px), (pointer: coarse) {
		/* 16px from the screen edge, the margin the door bar shares. */
		.chat-input-wrapper {
			padding-left: 16px;
			padding-right: 16px;
		}
		.chat-input-wrapper,
		.chat-input-wrapper.is-empty {
			bottom: 0;
			transform: translateY(0);
			/* Above the door bar while it shows (--shell-dock-inset, from
			   MobileShell). The bar leaves with the keyboard up, and then the
			   pill is snug above the keys: the home-indicator gap collapses
			   as the keyboard inset grows. */
			padding-bottom: max(
				var(--shell-dock-inset, 0px),
				calc(1rem + max(env(safe-area-inset-bottom) - var(--keyboard-inset, 0px), 0px))
			);
		}
	}

	.message-wrapper {
		position: relative;
		width: 100%;
		padding: 0.5rem 0;
		min-width: 0;
		overflow-wrap: break-word;
		word-break: break-word;
		/* Isolate each message's layout/paint so a re-render of one (e.g. the
		   streaming tail) can't reflow siblings. */
		contain: layout paint;
	}

	/* No `content-visibility: auto` on rows. WebKit does not hold the reading
	   position when a skipped row takes its real height, so scrolling up a long
	   chat in the apps jumped by a few hundred pixels at every row. The drawn
	   window (DRAWN_AT_FIRST) keeps the rows few instead. */

	/* The top of a long transcript, while earlier messages are not drawn. */
	.earlier-edge {
		display: flex;
		justify-content: center;
		padding: 0.75rem 0 1.25rem;
	}

	.earlier-button {
		font-size: 0.8125rem;
		color: var(--color-foreground-muted);
		padding: 0.25rem 0.75rem;
		border-radius: var(--radius-md);
		transition: color 150ms ease, background-color 150ms ease;
	}

	.earlier-button:hover {
		color: var(--color-foreground);
		background-color: var(--color-surface-overlay);
	}

	.message-wrapper.bleeds {
		contain: layout;
	}

	/* ── The room's rhythm ──
	   The getting-started room is one voice writing down the page, not two
	   people taking turns: its lines are separate assistant messages only
	   because the server appends them one at a time. At the default turn
	   spacing they drift 3rem apart (a paragraph's trailing margin, the
	   wrapper's padding twice, and the list's gap, none of which collapse
	   through `contain`) while the paragraphs INSIDE one message sit 1rem
	   apart — so the page reads as pulled apart. Here the gap is the only
	   spacing left, set to the paragraph's own rhythm. A user turn keeps its
	   bubble, which separates itself. */
	.messages-container.room {
		gap: 1rem;
	}
	.messages-container.room .message-wrapper:not([data-role="user"]) {
		padding: 0;
	}
	/* ── The standfirst ──
	   The welcome's opening line is the most important sentence in the
	   product and was set as body copy, indistinguishable from the admin
	   paragraph beneath it. It carries the page's one voice change: the
	   book's serif, a size up, with air under it. Everything else in the
	   room stays body. */
	/* Descendant, not child: Streamdown nests its output one level inside
	   `.markdown`, so `>` never matched. */
	.messages-container.room .message-wrapper[data-subject="gs:welcome"] :global(.markdown p:first-of-type) {
		font-family: var(--md-heading-major-family, var(--font-serif));
		font-size: 1.3125rem;
		line-height: 1.5;
		margin-bottom: 1.25rem;
	}

	/* `.settled` is still set on every line the room speaks about a step that
	   is already done — the hook is kept, the check that hung in the margin is
	   not. It read as a UI artifact stuck onto prose, in a green nothing else
	   in the room uses, and it broke the column's left edge. */

	/* User message card styling — hugs its content (left-aligned). A tinted
	   fill with no outline: the turn reads as yours by its ground alone, and
	   sits lighter beside the answer. */
	.message-wrapper[data-role="user"] {
		background: var(--fill-bg);
		border-radius: var(--radius-xl);
		padding: 8px 14px;
		width: fit-content;
		max-width: 80%;
	}

	/* A user turn with attachments hugs its content (photo + caption) instead of
	   spanning full width with dead space. Text-only user turns are unchanged.
	   Direct class (set in the loop) — robust vs :has()/snippet scoping. */
	.message-wrapper.user-has-attachment {
		width: fit-content;
		max-width: 100%;
	}

	/* Assistant response text - spacing after thinking block */
	.assistant-response {
		padding-top: 4px;
	}

	.dangling-turn {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin-top: 0.25rem;
	}

	.dangling-retry {
		font-size: 0.75rem;
		color: var(--color-primary);
		background: none;
		border: none;
		padding: 0;
		cursor: pointer;
	}

	.dangling-retry:hover {
		text-decoration: underline;
	}



	/* ── Essay layout (the default; stores/chatEssay.svelte.ts) ──
	   The reply is set like the Labs essay pages: the article serif a step
	   up, the chat's name as one title with a details line, and figures,
	   tables and page cards in the card-in-card frame. Your turns keep their
	   bubble, in the serif. Only type and frames change here; the column,
	   rail and composer stay where they are. */
	.page-container.essay {
		--md-body-family: var(--md-article-family);
		--md-body-size: 1.125rem;
		--md-body-lh: 1.65;
	}
	.page-container.essay .essay-head {
		display: grid;
		gap: 0.5rem;
		padding: 2rem 0 1.25rem;
	}
	/* While the essay title flies up from home's headline, the headline
	   itself is gone, so the words are never on screen twice. */
	.page-container.essay.carrying :global(.init-hero) {
		visibility: hidden;
	}
	.page-container.essay .essay-add-project {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		height: 28px;
		margin-left: -8px;
		padding: 0 12px 0 8px;
		border: 0;
		border-radius: var(--radius-lg);
		background: none;
		font: inherit;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium), color var(--motion-hover-out) var(--ease-premium);
	}
	.page-container.essay .essay-add-project:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	/* The project suggestion, in either layout. In the default one it is its
	   own line above the first message; in the essay one it sits in the
	   details line, which sets its size and color. */
	.suggestion-line {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
		margin: 0 0 0.5rem;
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}
	.suggestion-words {
		margin-right: 0.25rem;
	}
	.suggestion-name {
		color: var(--color-foreground);
	}
	.suggestion-button {
		display: inline-flex;
		align-items: center;
		height: 28px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-lg);
		background: none;
		font: inherit;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: background-color var(--motion-hover-out) var(--ease-premium), color var(--motion-hover-out) var(--ease-premium);
	}
	.suggestion-button:hover {
		background: var(--color-surface-overlay);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	.suggestion-yes {
		color: var(--color-foreground);
		background: var(--color-surface-overlay);
	}
	.page-container.essay .essay-details {
		margin: 0;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
		font-size: 0.875rem;
		color: var(--color-foreground-muted);
	}
	/* A reply's bold and its tables are prose.css's, under `.prose--essay`,
	   which the reply's wrapper carries in this layout. */
	/* Your turn reads in the same serif as the reply, in its bubble. */
	.page-container.essay .message-wrapper[data-role="user"] :global(.user-message-content) {
		font-family: var(--font-serif);
		font-size: 1.125rem;
		line-height: 1.45;
	}
	/* The created page card closes the turn, under the answer, so the page
	   is not announced at the top and again in the reply's first line. */
	.page-container.essay .message-wrapper[data-role="assistant"] {
		display: flex;
		flex-direction: column;
		padding-top: 1rem;
	}
	.page-container.essay .message-wrapper[data-role="assistant"] > :global(.page-edit-result) {
		order: 1;
	}
	/* The created and edited page cards take the same card-in-card frame as
	   the figures, with the page's name in the serif. The frame is a hairline
	   and a second hairline 6px out (an outline), since the grammar draws a
	   card with lines, never a shadow. */
	.page-container.essay .message-wrapper[data-role="assistant"] :global(.page-edit-result) {
		background: var(--color-surface);
		border-radius: var(--radius-xl);
		padding: 0.75rem 1rem;
		border: 1px solid var(--color-border-subtle);
		outline: 1px solid var(--color-border-subtle);
		outline-offset: 6px;
		margin: 1.75rem 8px 1.25rem;
	}
	.page-container.essay .message-wrapper[data-role="assistant"] :global(.page-edit-result .result-title) {
		font-family: var(--font-serif);
		font-size: 1.0625rem;
		color: var(--color-foreground);
	}
	.page-container.essay .message-wrapper[data-role="assistant"] :global(.page-edit-result .result-label) {
		color: var(--color-foreground-muted);
	}
	/* Not around a choice card: it draws its own panel, and a frame around
	   it made three nested boxes. */
	.page-container.essay .message-wrapper[data-role="assistant"] :global(> .show:not(.choices)) {
		background: var(--color-surface);
		border-radius: var(--radius-xl);
		padding: 1rem 1.125rem 0.75rem;
		border: 1px solid var(--color-border-subtle);
		outline: 1px solid var(--color-border-subtle);
		outline-offset: 6px;
		margin: 0.75rem 8px 1.25rem;
	}
</style>
