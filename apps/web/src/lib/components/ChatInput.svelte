<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import { motion } from "$lib/stores/motion.svelte";
	import { onDestroy, onMount } from "svelte";
	import { siteAddress } from "$lib/utils/webAddress";
	import { canWebPages } from "$lib/tauri/webPages";
	import { openSite } from "$lib/utils/webLinks";
	import { Spring } from "svelte/motion";
	import { fly } from "$lib/utils/transitions";
	import { quintOut } from "svelte/easing";
	import SkillsPanel from "$lib/components/chat/SkillsPanel.svelte";
	import { getAssistantProfile, type SkillSummary } from "$lib/api/client";
	import type { MentionRow } from "$lib/mentions/menu";
	import { todaySky } from "$lib/components/chat/sky";
	import { DEFAULT_ASSISTANT_NAME } from "$lib/settings";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";
	import { reachability } from "$lib/stores/reachability.svelte";
	import { createComposer, type Composer } from "$lib/document/composer";
	import { markStartup } from "$lib/perf/startup";
	import { outgoingMessage } from "$lib/document/message";
	import { ATTACH_ACCEPT } from "$lib/components/chat/state/attachments.svelte";
	import { COMPOSER_OVERLAY_ATTR } from "$lib/components/chat/state/composerReserve";
	import { contextMenu, type ContextMenuItem } from "$lib/stores/contextMenu.svelte";
	import { canDictate, canDictateOnPhone, startPhoneDictation, stopPhoneDictation } from "$lib/tauri/bridge";
	import { playSound } from "$lib/utils/sounds";
	import { toast } from "svelte-sonner";
	import { beginDictation, endDictation } from "$lib/tauri/dictation";
	import { canDictateInBrowser } from "$lib/dictation/browserSupport";
	import VoiceButton from "$lib/components/voice/VoiceButton.svelte";
	import { canTalk } from "$lib/voice/pick";
	import { inComposition } from "$lib/utils/ime";
	import { dndManager, MENTION_DROP_ATTR, MENTION_DROP_EVENT } from "$lib/stores/dndManager.svelte";
	import { draggedMentionLabel, droppedMention, isMentionDrag } from "$lib/utils/projectActions";
	import { clip } from "$lib/components/chat/state/toolPresentation";

	let {
		value = $bindable(""),
		disabled = false,
		sendDisabled = false,
		allowEmptySubmit = false,
		isStreaming = false,
		maxWidth = "max-w-3xl",
		focused = $bindable(false),
		placeholder: placeholderProp,
		onAttach = undefined as ((files: File[]) => void) | undefined,
		onSubmit = undefined as ((content: string) => void) | undefined,
		onStop = undefined as (() => void) | undefined,
		skill = $bindable(null),
		mentionQuery = $bindable(null),
		inline = false,
		glass = false,
		centered = false,
		cardHeight = $bindable(0),
		plusItems = undefined as (() => ContextMenuItem[]) | undefined,
		voiceChatId = undefined as string | undefined,
	}: {
		value?: string;
		disabled?: boolean;
		sendDisabled?: boolean;
		allowEmptySubmit?: boolean;
		isStreaming?: boolean;
		maxWidth?: string;
		focused?: boolean;
		placeholder?: string;
		onAttach?: (files: File[]) => void;
		onSubmit?: (content: string) => void;
		onStop?: () => void;
		/** The skill the next message runs as, shown as a chip before the
		 *  text. It stays after a send, so a skill that asks questions gets
		 *  the answers, until the person takes it off. */
		skill?: SkillSummary | null;
		/** What is typed after an open `@`, else null. The chat sky lights
		 *  the moments it matches. */
		mentionQuery?: string | null;
		/** One row: the field and the buttons. A computer's composer always
		 *  starts this way; a phone's does once a chat has messages. The
		 *  card goes to two rows as soon as the text wraps. */
		inline?: boolean;
		/** The composer sits on the painting (home), so it is drawn in the
		 *  app's glass and follows the Glass setting. */
		glass?: boolean;
		/** The composer stands mid-page with room under it, so its (+) menu opens below. */
		centered?: boolean;
		/** How tall the composer's card is now, for a page that places things around it. */
		cardHeight?: number;
		/** More rows for the (+) menu, under its own: a new chat's model and its temporary switch. */
		plusItems?: () => ContextMenuItem[];
		/** The chat a voice session here talks in. Without it there is no voice button. */
		voiceChatId?: string;
	} = $props();

	// The `@` list is drawn only once you type `@`, so it is not part of the
	// first paint: it loads when the field first takes the focus.
	let mentionsModule: Promise<typeof import("$lib/components/chat/ComposerMentions.svelte")> | undefined;
	const loadMentions = () => (mentionsModule ??= import("$lib/components/chat/ComposerMentions.svelte"));

	// Whether this app shows web pages (the Mac app), for an address typed
	// into a new chat's box.
	let webPagesShown = $state(false);
	onMount(() => {
		void canWebPages().then((ok) => (webPagesShown = ok));
	});

	let fileInputEl: HTMLInputElement | null = $state(null);
	let photoInputEl: HTMLInputElement | null = $state(null);

	function pickFiles() {
		fileInputEl?.click();
	}

	// Focus leaving the composer closes its menus too, as a click outside a
	// menu does.
	function onShellFocusOut(e: FocusEvent) {
		const shell = e.currentTarget as HTMLElement;
		if (shell.contains(e.relatedTarget as Node | null)) return;
		if (mention !== null) closeContext({ refocus: false });
		if (slash !== null) closeSkills({ refocus: false });
	}

	// (+) turns into a close mark while its menu is open.
	let attachOpen = $state(false);
	let attachWasOpen = false;
	$effect(() => {
		if (!contextMenu.visible) attachOpen = false;
	});

	function openAttach(anchorEl: HTMLElement) {
		if (attachOpen) {
			contextMenu.hide();
			return;
		}
		const r = anchorEl.getBoundingClientRect();
		const more = plusItems?.() ?? [];
		if (more.length) more[0] = { ...more[0], dividerBefore: true };
		contextMenu.show(
			{ x: r.left, y: r.top },
			[
				{ id: "attach", label: "Add files", icon: "mynaui:paperclip", action: pickFiles },
				{ id: "photos", label: "Add photos", icon: "mynaui:image", action: () => photoInputEl?.click() },
				...more,
			],
			{
				anchor: { x: r.left, y: r.top, width: r.width, height: r.height },
				// Under the composer where it sits mid-page; above it once it
				// is docked at the foot of a chat. On a computer (+) is at the
				// composer's right end, so the menu hangs from that end.
				placement: phone ? "top-start" : centered ? "bottom-end" : "top-end",
			},
		);
		attachOpen = true;
	}

	function onFilesPicked(e: Event) {
		const input = e.target as HTMLInputElement;
		if (input.files && input.files.length > 0) {
			onAttach?.(Array.from(input.files));
		}
		input.value = ""; // allow re-picking the same file
	}

	// The composer runs on the block editor's kernel, holding part of the
	// page contract (lib/document/composer.ts). `value` is the message's
	// markdown, as it is sent and as its draft is kept.
	let inputEl: HTMLDivElement;
	let editor: Composer | null = null;
	// Set once the editor exists, so an effect that ran before it did runs
	// again.
	let editorReady = $state(false);
	let isFocused = $state(false);
	let inputIsEmpty = $state(true);
	// The `@` query while the editor's `@` trigger is open, else null.
	let mention = $state<string | null>(null);
	$effect(() => {
		mentionQuery = mention;
	});
	// The `/` query while the skills menu is open, else null.
	let slash = $state<string | null>(null);
	// The tray above the card shows one view at a time.
	type TrayView = "context" | "skills";
	const trayView = $derived<TrayView | null>(
		mention !== null ? "context" : slash !== null ? "skills" : null,
	);
	const trayOpen = $derived(trayView !== null);
	// What the tray draws. While it closes it keeps the last view and query,
	// so the content folds away with it instead of switching first.
	let lastView: TrayView | null = null;
	let lastQuery = "";
	const shownView = $derived.by(() => (lastView = trayView ?? lastView));
	const shownQuery = $derived.by(() => (lastQuery = mention ?? slash ?? lastQuery));
	// Each opening starts the view fresh, so the @ menu comes back with its
	// highlight on the top row, and its entrance plays again.
	let wasOpen = false;
	let opens = 0;
	const viewKey = $derived.by(() => {
		if (trayOpen && !wasOpen) opens++;
		wasOpen = trayOpen;
		return `${shownView}:${opens}`;
	});
	// The tray's height follows its content, so opening, closing and moving
	// between views are all one height transition.
	let trayContentHeight = $state(0);
	const viewIn = $derived({ y: 6, duration: motion.reduced ? 0 : 280, easing: quintOut });
	// Mirror of the editor's markdown, so an external `value` set can be told
	// apart from our own echo of a keystroke.
	let docText = "";

	// One line of 1rem × 1.5 plus the content padding; the cap matches the old
	// composer. The spring animates the mount box between the two.
	const MIN_HEIGHT = 28;
	const MAX_HEIGHT = 200;
	const inputHeight = new Spring(MIN_HEIGHT, { stiffness: 0.18, damping: 0.8 });

	// Only enable scrolling when at max height to prevent scrollbar flash during animation
	const shouldScroll = $derived(inputHeight.current >= MAX_HEIGHT - 1);

	// Can we submit? (has content, or staged refs/attachments allow an empty send)
	const canSubmit = $derived((!inputIsEmpty || allowEmptySubmit || skill !== null) && !sendDisabled);
	// The turn is in flight (content queued/sending) — show the spinner.
	const isBusy = $derived(sendDisabled && (!inputIsEmpty || allowEmptySubmit));

	// Text typed during a running turn is a follow-up for the parent to queue,
	// so the button offers Send while there is a draft and Stop once it is
	// empty. A phone has no Enter to reach the queue, so this is its only door.
	const canQueue = $derived(isStreaming && (!inputIsEmpty || allowEmptySubmit));

	// Which action the single trailing button performs right now.
	const trailingMode = $derived(isStreaming && !canQueue ? "stop" : "send");
	const trailingLabel = $derived(trailingMode === "stop" ? "Stop" : "Send");
	function trailingAction() {
		if (trailingMode === "stop") handleStop();
		else handleSubmit();
	}

	// Sync internal focus state with external bindable prop
	$effect(() => {
		focused = isFocused;
	});

	// Focus input when focused prop is set to true externally
	$effect(() => {
		if (focused && editor && !isFocused) {
			// Don't steal focus if a modal/overlay is open
			const hasModalOpen = document.querySelector('.modal-backdrop, .picker-backdrop, [role="dialog"]');
			if (hasModalOpen) return;

			const active = document.activeElement;
			const isOtherInputFocused = active && (
				active.tagName === 'INPUT' ||
				active.tagName === 'TEXTAREA' ||
				(active as HTMLElement).isContentEditable
			);
			if (!isOtherInputFocused) {
				editor.focus();
			}
		}
	});

	// External `value` set (the host clears it after a send, or prefills it)
	// → replace the document. Our own onChange echo lands here equal to
	// docText and is a no-op.
	$effect(() => {
		if (editor && value !== docText) {
			docText = value;
			editor.setMarkdown(value);
		}
	});

	// Read the prop before the `?.`: while `editor` is still null the call
	// short-circuits, its argument is never read, and the effect would never
	// learn that it depends on it.
	$effect(() => {
		const next = disabled;
		editor?.setDisabled(next);
	});

	// A phone's one-row pill has room for the short form only, which names
	// the assistant you are writing to: the name you gave it, or Virtues.
	let assistantName = $state(DEFAULT_ASSISTANT_NAME);
	onMount(() => {
		if (!mobileLayout.isMobile || placeholderProp) return;
		void getAssistantProfile<{ assistant_name?: string | null }>()
			.then((p) => (assistantName = p.assistant_name?.trim() || DEFAULT_ASSISTANT_NAME))
			.catch(() => {
				// The default name stays in the placeholder.
			});
	});
	// A dictation session in progress, the phone's or a browser tab's.
	let listening = $state(false);

	/**
	 * The listening bars open their room at the start of the line as they
	 * come in, so the caret and the text slide over to make way rather than
	 * jump, and close it as they go. The row's gap is folded in, so nothing
	 * moves before the bars do.
	 */
	function barsRoom(node: HTMLElement) {
		const width = node.offsetWidth;
		const margin = parseFloat(getComputedStyle(node).marginRight) || 0;
		const gap = node.parentElement ? parseFloat(getComputedStyle(node.parentElement).columnGap) || 0 : 0;
		return {
			duration: motion.reduced ? 0 : 240,
			easing: quintOut,
			css: (t: number) =>
				`overflow:hidden;width:${t * width}px;margin-right:${t * (margin + gap) - gap}px;opacity:${t}`,
		};
	}
	// A sidebar row or a window tab dropped on the composer is mentioned at
	// the caret. Rows arrive as an HTML drag, caught before the editor would
	// paste their title as text; tabs arrive from the tab drag
	// (`dndManager`) as MENTION_DROP_EVENT.
	let shellEl: HTMLDivElement | null = $state(null);
	let rowOver = $state(false);
	let rowName = $state<string | null>(null);
	const tabOver = $derived(shellEl !== null && dndManager.mentionTarget === shellEl);
	const mentionOver = $derived(rowOver || tabOver);
	// While something is over the composer, the placeholder names what a drop
	// would mention. A drag from another window carries no name here.
	const dropName = $derived(rowOver ? rowName : tabOver ? (dndManager.carried?.label ?? null) : null);
	const dropHint = $derived(dropName ? `Drop to mention ${clip(dropName, 24)}` : "Drop to mention");

	const placeholder = $derived(
		mentionOver
			? dropHint
			: listening && !mobileLayout.isMobile
				? "Listening"
				: (placeholderProp ?? (mobileLayout.isMobile ? `Message ${assistantName}` : "Ask anything, or type @ to add context")),
	);

	// The placeholder can change after the editor exists: the chat's mode
	// decides it.
	$effect(() => {
		const text = placeholder;
		if (editorReady) editor?.setPlaceholder(text);
	});

	// Set once the text wraps, and kept until the field is empty. Going back
	// to one row while text is in it would narrow the field and wrap it again.
	let wrapped = $state(false);
	$effect(() => {
		if (inputIsEmpty) wrapped = false;
	});
	// A phone always starts on one row.
	const phone = $derived(mobileLayout.isMobile);
	// The phone's empty chat always sits on the painting.
	const onGlass = $derived(glass || (phone && !inline));
	const oneRow = $derived((inline || phone) && !wrapped);
	// How tall one line of the field is, measured while it is empty. The
	// font decides it, so a fixed number misreads a serif's taller line as
	// wrapped text.
	let lineHeight = 0;
	// The field is as tall as its content.
	function setHeight(contentPx: number) {
		if (inputIsEmpty) lineHeight = contentPx;
		// A draft restored into the field was never measured empty, so one
		// line's height is read from the field's own style.
		else if (!lineHeight) lineHeight = oneLinePx();
		if (contentPx > Math.max(MIN_HEIGHT, lineHeight) + 4) wrapped = true;
		inputHeight.target = Math.min(Math.max(contentPx, MIN_HEIGHT), MAX_HEIGHT);
	}

	function oneLinePx(): number {
		const field = inputEl?.querySelector<HTMLElement>(".composer-field");
		if (!field) return 0;
		const style = getComputedStyle(field);
		const line = parseFloat(style.lineHeight);
		return Number.isFinite(line) ? line + parseFloat(style.paddingTop) + parseFloat(style.paddingBottom) : 0;
	}

	function pickContext(row: MentionRow) {
		// Always inline: a message attaches files through the attach path, so
		// a picked file is a ref here like any other.
		editor?.insertRef(row.label, row.url);
		mention = null;
	}

	/** Escape: the menu closes and what was typed after the `@` stays. */
	function closeContext(opts?: { refocus?: boolean }) {
		mention = null;
		editor?.closeRef(opts);
	}

	function pickSkill(picked: SkillSummary) {
		editor?.takeSlash();
		skill = picked;
		slash = null;
	}

	function closeSkills(opts?: { refocus?: boolean }) {
		slash = null;
		editor?.closeSlash(opts);
	}

	// A ref sent with no point, from the chat sky, takes the place of an open
	// `@` and what was typed after it, as a pick from the menu would.
	function mentionDropped(url: string, label: string, at: { x: number; y: number } | null) {
		if (!at && mention !== null) editor?.insertRef(label, url);
		else editor?.insertRefHere(label, url, at ?? undefined);
	}

	function onDragOverCapture(e: DragEvent) {
		if (!isMentionDrag(e)) return;
		e.preventDefault();
		e.stopPropagation();
		if (e.dataTransfer) e.dataTransfer.dropEffect = "link";
		rowName = draggedMentionLabel();
		rowOver = true;
	}

	function onDropCapture(e: DragEvent) {
		rowOver = false;
		const dropped = droppedMention(e);
		if (!dropped) return;
		e.preventDefault();
		e.stopPropagation();
		mentionDropped(dropped.url, dropped.label, { x: e.clientX, y: e.clientY });
	}

	$effect(() => {
		const el = shellEl;
		if (!el) return;
		const onTab = (e: Event) => {
			const { url, label, at } = (
				e as CustomEvent<{ url: string; label: string; at: { x: number; y: number } | null }>
			).detail;
			mentionDropped(url, label, at);
		};
		el.addEventListener(MENTION_DROP_EVENT, onTab);
		return () => el.removeEventListener(MENTION_DROP_EVENT, onTab);
	});

	// The skill chip sits at the start of the first line, and the first
	// paragraph is indented by its width, so the text runs on beside it and
	// wraps under it as it would after an inline token.
	let skillChipWidth = $state(0);

	// Backspace in an empty field takes the skill chip off, as it would
	// delete a character before the caret.
	function onShellKeydown(e: KeyboardEvent) {
		if (e.key === "Backspace" && skill && inputIsEmpty && !trayOpen) {
			e.preventDefault();
			skill = null;
		}
	}

	function handleSubmit() {
		const typed = outgoingMessage(docText);
		// A skill rides as the message's leading `/name`, which ChatView
		// reads to run the turn as it and which the transcript shows.
		const content = skill ? `/${skill.name}${typed ? ` ${typed}` : ""}` : typed;
		if ((!content && !allowEmptySubmit) || disabled) return;

		// A new chat's box goes to a site when all it holds is an address
		// (`virtues.com`), in the Mac app. Anything else is a message.
		const site = centered && !skill ? siteAddress(typed) : null;
		if (site && webPagesShown) {
			void openSite(site, "main");
			docText = "";
			value = "";
			editor?.setMarkdown("");
			inputIsEmpty = true;
			return;
		}

		// Sending ends the dictation that was writing the message.
		endDictation();
		endListening();
		onSubmit?.(content);
		docText = "";
		value = "";
		editor?.setMarkdown("");
		inputIsEmpty = true;
		inputHeight.target = MIN_HEIGHT;
	}

	function handleStop() {
		onStop?.();
	}

	// The Mac app's mic: Apple's dictation, into this field, on a Mac shell
	// new enough to start it. The phone app has its own mic below.
	let showMic = $state(false);
	// A browser tab's mic: the tab records and streams to live transcription
	// (`$lib/dictation/browser`), where the browser can record. It runs as a
	// session, like the phone's.
	let browserMic = $state(false);
	// On a computer the last button is the mic while the field is empty, and
	// becomes send once there is something to send. It is one button, so the
	// two icons trade places in it. A browser's session keeps the button
	// while it listens, as the place to stop it.
	const micLast = $derived(
		!phone &&
			trailingMode === "send" &&
			((browserMic && listening) || ((showMic || browserMic) && inputIsEmpty && !canSubmit && !isBusy)),
	);
	function dictate() {
		editor?.focus();
		if (browserMic) void toggleListening();
		else beginDictation();
	}

	// A session of listening: the phone app's (Apple's speech recognizer,
	// run on the phone) or a browser tab's. The phone's mic sits where send
	// goes while the box is empty, and send takes its place once there is
	// text. There the field is not focused, so the keyboard stays down while
	// you talk. Each press of the mic starts or stops a session, and what it
	// hears follows whatever the box held when it began.
	let phoneMic = $state(false);
	let session = 0;
	// Talking to the assistant out loud ($lib/voice), where this device can.
	// Its button shows while the box is empty, like the mic, and opens live
	// mode, which covers the chat while the session runs (LiveMode.svelte).
	let canTalkHere = $state(false);
	const showVoice = $derived(
		!!voiceChatId &&
			canTalkHere &&
			!reachability.unreachable &&
			trailingMode === "send" &&
			inputIsEmpty &&
			!isBusy &&
			!listening,
	);
	// A tab's listening code loads on the first press of the mic, so it is not
	// part of what loads before the composer first paints.
	let browserDictation: typeof import("$lib/dictation/browser") | null = null;
	async function startListening(onWords: (text: string | null, final: boolean) => void) {
		if (!browserMic) return startPhoneDictation(onWords);
		browserDictation ??= await import("$lib/dictation/browser");
		return browserDictation.startBrowserDictation(onWords);
	}
	function stopListening() {
		if (browserMic) browserDictation?.stopBrowserDictation();
		else void stopPhoneDictation();
	}
	async function toggleListening() {
		if (listening) {
			stopListening();
			return;
		}
		const id = ++session;
		const before = docText.trim() ? `${docText.trimEnd()} ` : "";
		listening = true;
		// Before the microphone opens, so dictation doesn't write it down.
		playSound("mic-on");
		const failure = await startListening((text, final) => {
			if (id !== session) return;
			if (text !== null) editor?.setMarkdown(before + text);
			if (final) {
				listening = false;
				playSound("mic-off");
			}
		});
		if (failure && id === session) {
			listening = false;
			toast.error(failure);
		}
	}
	/** End a session without keeping what it hears after this point. */
	function endListening() {
		if (!listening) return;
		session++;
		listening = false;
		stopListening();
		playSound("mic-off");
	}

	function handleWrapperClick(e: MouseEvent) {
		const target = e.target as HTMLElement;
		if (target.closest("button")) {
			return;
		}
		editor?.focus();
	}

	onMount(() => {
		editor = createComposer({
			element: inputEl,
			markdown: value,
			placeholder,
			disabled,
			isMobile: () => mobileLayout.isMobile,
			onSubmit: handleSubmit,
			onChange: (markdown) => {
				docText = markdown;
				value = markdown;
				inputIsEmpty = !markdown.trim();
			},
			onFocusChange: (f) => {
				// A focused composer that is removed, by leaving the chat, blurs
				// while Svelte is still tearing the page down, where writing state
				// throws `state_unsafe_mutation`. The write waits a microtask, for
				// focus and blur alike so the two keep their order.
				queueMicrotask(() => (isFocused = f));
				// The first `@` opens with rows: its answers are asked for as the field takes the focus.
				if (f) {
					void loadMentions().then(() => import("$lib/mentions/search")).then((m) => m.warmRefs());
					todaySky().catch(() => {});
				}
			},
			onHeight: setHeight,
			onAttach,
			onMentionOpen: (q) => (mention = q),
			onMentionQuery: (q) => {
				if (mention !== null) mention = q;
			},
			onMentionClose: () => (mention = null),
			onSlashOpen: (q) => (slash = q),
			onSlashQuery: (q) => {
				if (slash !== null) slash = q;
			},
			onSlashClose: () => (slash = null),
		});
		docText = value;
		inputIsEmpty = !value.trim();
		editorReady = true;
		markStartup("composer-ready");
		void canDictate().then((yes) => (showMic = yes));
		void canDictateOnPhone().then((yes) => (phoneMic = yes));
		browserMic = canDictateInBrowser();
		void canTalk().then((yes) => (canTalkHere = yes));
	});

	onDestroy(() => {
		endListening();
		editor?.destroy();
		editor = null;
	});
</script>

<div class="chat-input-container {maxWidth} w-full">
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<div
		aria-label="Chat input"
		class="chat-input-wrapper border border-border-strong cursor-text"
		class:focused={isFocused}
		class:phone
		class:glass={onGlass}
		class:lq={onGlass}
		class:tray-open={trayOpen}
		class:mention-over={mentionOver}
		bind:this={shellEl}
		{...{ [MENTION_DROP_ATTR]: "" }}
		ondragovercapture={onDragOverCapture}
		ondragleave={(e) => {
			if (!shellEl?.contains(e.relatedTarget as Node | null)) rowOver = false;
		}}
		ondropcapture={onDropCapture}
		onclick={handleWrapperClick}
		onfocusout={onShellFocusOut}
		onkeydown={onShellKeydown}
		role="textbox"
		tabindex="-1"
	>
		<div
			class="tray"
			class:open={trayOpen}
			inert={!trayOpen}
			{...{ [COMPOSER_OVERLAY_ATTR]: "" }}
			style:height="{trayOpen ? trayContentHeight : 0}px"
		>
			<div bind:offsetHeight={trayContentHeight}>
				{#key viewKey}
					<div class="tray-view panel" in:fly={viewIn}>
						{#if shownView === "context"}
							{#await loadMentions() then { default: ComposerMentions }}
								<ComposerMentions
									query={shownQuery}
									active={mention !== null}
									onSelect={pickContext}
									onClose={() => closeContext()}
								/>
							{/await}
						{:else if shownView === "skills"}
							<SkillsPanel
								query={shownQuery}
								active={slash !== null}
								onSelect={pickSkill}
								onClose={() => closeSkills()}
							/>
						{/if}
					</div>
				{/key}
			</div>
		</div>

		<div class="composer-card" class:bg-surface={!phone && !onGlass} class:one-row={oneRow} class:plus-end={!phone} bind:offsetHeight={cardHeight}>
			{#if onAttach}
				<input
					bind:this={fileInputEl}
					type="file"
					multiple
					accept={ATTACH_ACCEPT}
					class="sr-only"
					onchange={onFilesPicked}
				/>
				<!-- No `capture`: a phone then offers its library and its camera. -->
				<input
					bind:this={photoInputEl}
					type="file"
					multiple
					accept="image/*"
					class="sr-only"
					onchange={onFilesPicked}
				/>
			{/if}

			<div class="field-row" style:--skill-indent="{skill ? skillChipWidth + 6 : 0}px">
				{#if listening && !phone}
					<span class="bars" aria-hidden="true" transition:barsRoom><span></span><span></span><span></span><span></span></span>
				{/if}
				{#if skill}
					<span class="skill-chip" title={skill.description} bind:offsetWidth={skillChipWidth}>
						<Icon icon={skill.icon ?? "mynaui:zap"} width="13" style="color: inherit" />
						<span>/{skill.name}</span>
						<button
							type="button"
							class="skill-chip-remove"
							aria-label="Remove skill"
							onclick={(e) => {
								e.stopPropagation();
								skill = null;
								editor?.focus();
							}}
						>
							<Icon icon="mynaui:x" width="12" />
						</button>
					</span>
				{/if}
				<!-- The editor mounts here. The box's height is the spring; this box
				     scrolls once the content passes the cap, so the caret scrolls
				     into view through the nearest scrollable ancestor, as
				     ProseMirror expects. -->
				<div
					id="chat-input"
					bind:this={inputEl}
					class="chat-input text-foreground font-sans bg-transparent"
					class:empty={inputIsEmpty}
					style:height="{inputHeight.current}px"
					style:overflow-y={shouldScroll ? 'auto' : 'hidden'}
				></div>
			</div>

			<div class="composer-toolbar">
				{#if onAttach}
					<!-- The menu closes itself on the press outside it, so the
					     press records whether this one was meant to close it. -->
					<button
						type="button"
						onpointerdown={() => (attachWasOpen = attachOpen)}
						onclick={(e) => {
							e.stopPropagation();
							if (attachWasOpen) {
								attachWasOpen = false;
								return;
							}
							openAttach(e.currentTarget);
						}}
						class="pill-btn attach-button"
						class:open={attachOpen}
						aria-label={attachOpen ? "Close" : "Add files and more"}
						aria-haspopup="menu"
						aria-expanded={attachOpen}
						title="Add files and more"
					>
						<span class="plus-mark"><Icon icon="mynaui:plus" width="18" /></span>
					</button>
				{/if}

				<!-- Said inside the box because sending is where being offline bites.
				     The phone has its own banner under the header (MobileShell). -->
				{#if reachability.unreachable && !mobileLayout.isMobile}
					<span class="offline-note" role="status" title="Messages won't send until your server answers again.">
						<Icon icon="mynaui:wifi-off" width="13" style="color: inherit" />
						<span>Can't reach your server</span>
					</span>
				{/if}

				<span class="toolbar-spacer"></span>

				{#if showVoice && voiceChatId}
					<span class="voice-slot">
						<VoiceButton chatId={voiceChatId} {disabled} onstart={endListening} />
					</span>
				{/if}
				{#if phoneMic && phone && trailingMode === "send" && (listening || (inputIsEmpty && !isBusy))}
					<button
						type="button"
						onclick={toggleListening}
						{disabled}
						class="pill-btn mic-button"
						class:listening
						aria-label={listening ? "Stop dictating" : "Dictate"}
						aria-pressed={listening}
					>
						<Icon icon={listening ? "mynaui:stop-solid" : "mynaui:microphone"} width={listening ? 15 : 17} />
					</button>
				{/if}
				<!-- One persistent trailing button. Its icon flips between the mic,
				     send and stop, so each change animates. As the mic, mousedown is
				     held back so the field keeps the focus the dictation writes into. -->
				<button
					type="button"
					onmousedown={(e) => {
						if (micLast) e.preventDefault();
					}}
					onclick={micLast ? dictate : trailingAction}
					disabled={micLast ? disabled : trailingMode === "send" && !canSubmit && !canQueue}
					class="pill-btn action-btn"
					class:mic={micLast}
					class:listening={micLast && listening}
					title={micLast && !listening ? (showMic ? "Dictate (⌘D)" : "Dictate") : undefined}
					aria-pressed={micLast && browserMic ? listening : undefined}
					class:idle={phone && trailingMode === "send" && ((!canSubmit && !canQueue && !isBusy) || listening)}
					aria-label={micLast ? (listening ? "Stop dictating" : "Dictate") : trailingLabel}
				>
					<span class="icon-swap">
						<span class="swap-icon" class:active={micLast && !listening}>
							<Icon icon="mynaui:microphone" width="17" style="color: inherit" />
						</span>
						<span class="swap-icon arrow" class:active={!micLast && trailingMode === "send" && (!isBusy || canQueue)}>
							<Icon icon="mynaui:arrow-up" width="15" style="color: inherit" />
						</span>
						<span class="swap-icon" class:active={trailingMode === "send" && isBusy && !canQueue}>
							<!-- Spin only while shown: a hidden infinite animation keeps the page repainting. -->
							<Icon icon="mynaui:spinner" class={trailingMode === "send" && isBusy && !canQueue ? "animate-spin" : ""} width="15" style="color: inherit" />
						</span>
						<span class="swap-icon" class:active={trailingMode === "stop" || (micLast && listening)}>
							<Icon icon="mynaui:stop-solid" width="15" style="color: inherit" />
						</span>
					</span>
				</button>
			</div>
		</div>
	</div>
</div>

<style>
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		padding: 0;
		margin: -1px;
		overflow: hidden;
		clip: rect(0, 0, 0, 0);
		white-space: nowrap;
		border-width: 0;
	}

	/* The shell: a tinted frame around the white card. At rest the card
	   fills it; the tray opens inside it, above the card. */
	.chat-input-wrapper {
		--shell-radius: 1rem;
		position: relative;
		display: flex;
		flex-direction: column;
		/* design-ok: the shell's corners are the card's plus the frame, so the two curves stay concentric. */
		border-radius: var(--shell-radius);
		background: color-mix(in srgb, var(--color-foreground) 3%, var(--color-surface));
		/* design-ok: the composer floats over the page (§6 elevation), so it takes a soft lift.
		   Black, not the ink: on Dark the ink is light and the lift came out as a white haze.
		   TODO(2026-12-11): migrate this color to a per-theme shadow token in themes.css. */
		box-shadow: 0 6px 18px -6px color-mix(in srgb, black 10%, transparent);
		/* Out at hover-out. A state that comes on (ChatView's drop ring) sets
		   its own hover-in duration. */
		transition:
			border-color var(--motion-hover-out) var(--ease-premium),
			box-shadow var(--motion-hover-out) var(--ease-premium);
	}

	/* The card: the message on top, the toolbar under it. */
	.composer-card {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		padding: 0.75rem 0.625rem 0.5rem;
		border-top: 1px solid transparent;
		/* design-ok: one pixel inside the shell's radius, so the card sits flush in it. */
		border-radius: calc(var(--shell-radius) - 1px);
		transition: border-color var(--motion-enter) var(--ease-premium);
	}

	/* One row: the toolbar's buttons join the field's row. */
	.composer-card.one-row {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto auto auto;
		align-items: center;
		gap: 0;
		padding: 0.375rem 0.5rem;
	}
	.one-row .composer-toolbar {
		display: contents;
	}
	.one-row .toolbar-spacer {
		display: none;
	}
	.one-row .attach-button { grid-area: 1 / 1; }
	.one-row .field-row { grid-area: 1 / 2; }
	.one-row .offline-note { grid-area: 1 / 3; margin-right: 0.25rem; }
	/* Voice takes the offline note's place: it is hidden while the server is out of reach. */
	.one-row .voice-slot { grid-area: 1 / 3; }
	.one-row .mic-button { grid-area: 1 / 4; }
	.one-row .action-btn { grid-area: 1 / 5; }

	/* On a computer (+) sits at the right, beside the last button, so the
	   words you type start the row. It stays there when the text wraps. */
	.plus-end .composer-toolbar .offline-note { order: 0; }
	.plus-end .composer-toolbar .toolbar-spacer { order: 1; }
	.plus-end .composer-toolbar .voice-slot { order: 1; }
	.plus-end .composer-toolbar .attach-button { order: 2; }
	.plus-end .composer-toolbar .action-btn { order: 3; }
	.composer-card.plus-end.one-row {
		grid-template-columns: minmax(0, 1fr) auto auto auto;
		padding-left: 1rem;
	}
	.plus-end.one-row .field-row { grid-area: 1 / 1; }
	.plus-end.one-row .offline-note { grid-area: 1 / 2; }
	.plus-end.one-row .voice-slot { grid-area: 1 / 2; }
	.plus-end.one-row .attach-button { grid-area: 1 / 3; }
	.plus-end.one-row .action-btn { grid-area: 1 / 4; }
	/* One row is a full pill. Once the text wraps, or the tray opens above
	   the card, the corners ease back to the card's own. */
	.chat-input-wrapper {
		transition:
			border-color var(--motion-hover-out) var(--ease-premium),
			box-shadow var(--motion-hover-out) var(--ease-premium),
			border-radius var(--motion-layout) var(--ease-premium);
	}
	.chat-input-wrapper:not(.phone):not(.tray-open):has(.one-row) {
		/* design-ok: half the one-row composer's height, so its ends are round. */
		--shell-radius: 1.625rem;
	}

	/* What you type, and the placeholder, are in the body font even in the
	   essay layout, whose serif is for the assistant's replies. */
	.chat-input-wrapper {
		--prose-family: var(--font-body);
		/* The chat's body size, so what you type is the size of the replies
		   above it. It follows Text size with them. */
		--prose-size: var(--md-body-size);
	}
	/* A phone never goes under 16px: iOS zooms the page into a field set
	   smaller, and Small text is 15px. */
	.chat-input-wrapper.phone {
		--prose-size: max(var(--text-body), var(--md-body-size));
	}

	/* On a phone one row is a full pill too, like the door bar under it.
	   Once the text wraps, or the tray opens, it takes the card's corners. */
	.chat-input-wrapper.phone:not(.tray-open):has(.one-row) {
		/* design-ok: half the phone's 48px one-row composer, so its ends are round. */
		--shell-radius: 1.5rem;
	}
	/* On the painting the composer is the app's glass (.lq in app.css), like
	   the home cards and the corner buttons, so it follows the Glass setting.
	   The wrapper's own fill would win over .lq, so the glass is restated
	   here. */
	.chat-input-wrapper.glass,
	.chat-input-wrapper.glass:is(:hover, .focused):not(.mention-over) {
		border-color: transparent;
		background: var(--lq-sheen), var(--lq-fill);
		/* design-ok: glass is lifted off the painting */
		box-shadow: var(--lq-rim), var(--lq-lift);
	}
	/* On the phone, send appears once there is something to send. */
	.phone .action-btn.idle {
		display: none;
	}
	/* 48px in all with its border: the height of the + beside it. */
	.phone .composer-card.one-row {
		min-height: 46px;
		padding-top: 0;
		padding-bottom: 0;
	}

	.tray-open .composer-card {
		border-top-color: var(--color-border);
	}

	/* Closing is quicker than opening and the content fades out before the
	   height has finished, so nothing is left hanging over the card. */
	.tray {
		height: 0;
		overflow: hidden;
		opacity: 0;
		transition:
			height 200ms var(--ease-premium),
			opacity 120ms var(--ease-premium);
	}

	/* Opening ends on a long ease-out (quint), so the top edge settles
	   slowly instead of stopping. */
	.tray.open {
		opacity: 1;
		transition:
			height 340ms cubic-bezier(0.22, 1, 0.36, 1),
			opacity 200ms var(--ease-premium) 40ms;
	}

	.tray-view {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		padding: 0.4375rem 0.5rem;
	}

	.tray-view.panel {
		padding: 0.5rem 0.5rem 0.375rem;
	}

	@media (prefers-reduced-motion: reduce) {
		.tray,
		.tray.open,
		.composer-card {
			transition: none;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.chat-input-wrapper {
			transition: none;
		}
	}

	.chat-input-wrapper:hover {
		border-color: color-mix(in srgb, var(--color-foreground) 28%, var(--color-border-strong));
	}

	/* A row or tab held over the composer, which would mention it. */
	.chat-input-wrapper.mention-over {
		border-color: var(--color-primary);
	}

	.chat-input-wrapper.focused {
		border-color: color-mix(in srgb, var(--color-foreground) 28%, var(--color-border-strong));
	}

	.field-row {
		position: relative;
		display: flex;
		align-items: flex-start;
		gap: 0.25rem;
		min-width: 0;
	}

	/* Over the start of the first line (the field's padding plus the
	   centring in a 1.5rem line), not beside the field. Shaped like a
	   mention in the composer; a neutral fill, because a skill is a command
	   and not a reference. */
	.skill-chip {
		position: absolute;
		top: 0.1875rem;
		left: 0.625rem;
		z-index: 1;
		display: inline-flex;
		align-items: center;
		gap: 0.1875rem;
		height: 1.375rem;
		padding: 0 0.125rem 0 0.375rem;
		border-radius: var(--radius-sm);
		background: var(--fill-bg);
		font-size: 0.8125rem;
		color: var(--color-foreground);
		white-space: nowrap;
	}

	.chat-input :global(.composer-field > :first-child) {
		text-indent: var(--skill-indent, 0px);
	}

	.chat-input :global(.composer-field p.is-editor-empty:first-child::before) {
		margin-left: var(--skill-indent, 0px);
	}

	/* A mention while it is being written is a token, so it is drawn as one:
	   a tinted pill (ref-badge.css's editing treatment) instead of the
	   dotted underline it has where it is read. Pages keep their own. */
	.chat-input :global(.doc-mention .ref-link) {
		padding: 0 0.3125rem;
		border-bottom: none;
		border-radius: var(--radius-sm);
		background: var(--ref-pill-bg);
		color: var(--ref-pill-color);
		transition: background-color 0.15s ease;
	}

	.chat-input :global(.doc-mention .ref-link:hover) {
		background: var(--ref-pill-bg-hover);
	}

	.skill-chip-remove {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.125rem;
		height: 1.125rem;
		border-radius: var(--radius-sm);
		color: var(--color-foreground-muted);
		cursor: pointer;
	}

	.skill-chip-remove:hover {
		color: var(--color-foreground);
	}

	.chat-input {
		flex: 1;
		min-width: 0;
		padding: 0 0.375rem;
		font-family: var(--font-sans);
	}

	/* (+) turns 45 degrees into a close mark. */
	.plus-mark {
		display: flex;
		transition: transform 0.2s var(--ease-premium);
	}

	.attach-button.open .plus-mark {
		transform: rotate(45deg);
	}

	@media (prefers-reduced-motion: reduce) {
		.plus-mark {
			transition: none;
		}
	}

	.composer-toolbar {
		display: flex;
		align-items: center;
		gap: 0.125rem;
		min-width: 0;
	}

	.toolbar-spacer {
		flex: 1;
	}

	.offline-note {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		margin-left: 0.25rem;
		font-size: 0.75rem;
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}



	/* The field around the message as typed. The text itself is prose.css's
	   (`prose prose--compact`), so it reads as it will in the chat. */
	/* Even padding puts the middle of the sans's capitals on the box's middle
	   line, as design.md's "Center text by its capitals" asks. */
	.chat-input :global(.composer-field) {
		padding: 2px 0.25rem;
		outline: none;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	/* Softer than the subtle ink, so the empty field sits back. */
	.chat-input :global(.composer-field p.is-editor-empty:first-child::before) {
		content: attr(data-placeholder);
		float: left;
		height: 0;
		pointer-events: none;
		color: color-mix(in srgb, var(--color-foreground-subtle) 60%, transparent);
	}

	/* Round icon buttons that sit inside the pill */
	.pill-btn {
		flex-shrink: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 2rem;
		height: 2rem;
		border-radius: var(--radius-full);
		cursor: pointer;
		/* The shell's press (design.md, Motion): a hover comes on fast and goes
		   off slow; a press fills or darkens at once, and the button sinks to
		   94% and springs back. */
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			opacity var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	.pill-btn:hover:not(:disabled) {
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.pill-btn:active:not(:disabled) {
		transform: scale(0.94);
		transition-duration: var(--motion-press);
	}

	/* Keep the fill, drop the sink. */
	@media (prefers-reduced-motion: reduce) {
		.pill-btn {
			transition: none;
		}
		.pill-btn:active:not(:disabled) {
			transform: none;
		}
	}

	/* The composer's buttons are 32px because the pill they sit in is tight, and
	   growing them would push it open. So the hit area grows instead of the
	   button: an invisible 44pt square centred on each, which is what a finger
	   actually aims at. They sit at opposite ends of the pill, so the two
	   expanded areas never meet. */
	@media (max-width: 768px), (pointer: coarse) {
		.pill-btn {
			position: relative;
		}

		.pill-btn::after {
			content: "";
			position: absolute;
			top: 50%;
			left: 50%;
			width: max(100%, 44px);
			height: max(100%, 44px);
			transform: translate(-50%, -50%);
		}
	}

	.attach-button,
	.mic-button {
		color: var(--color-foreground-muted);
	}
	.voice-slot {
		display: flex;
	}
	.attach-button:hover,
	.attach-button.open,
	.mic-button:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}
	.attach-button:active,
	.mic-button:active:not(:disabled) {
		background: var(--press-bg);
	}
	/* Listening: the mic becomes a stop in the send button's square, so
	   the place you tap to stop is the place send will appear. */
	.mic-button.listening,
	.mic-button.listening:hover:not(:disabled) {
		border-radius: var(--radius-md);
		background: var(--color-primary);
		color: var(--color-surface);
	}

	/* Send is a soft square on the phone and a circle on a computer (below):
	   grey while there is nothing to send, the navy
	   primary once there is. */
	.action-btn {
		width: 1.875rem;
		height: 1.875rem;
		margin-left: 0.25rem;
		border-radius: var(--radius-md);
		background-color: var(--color-primary);
		color: var(--color-surface);
	}
	.action-btn:hover:not(:disabled) {
		background-color: var(--color-primary-hover);
	}
	.action-btn:active:not(:disabled) {
		background-color: var(--color-primary-active);
	}

	.action-btn:disabled {
		background-color: color-mix(in srgb, var(--color-foreground) 8%, transparent);
		color: var(--color-foreground-subtle);
		cursor: not-allowed;
	}

	/* As the mic the button has no fill, like (+) beside it. The fill comes
	   in with the send arrow. */
	.action-btn.mic,
	.action-btn.mic:disabled {
		background-color: transparent;
		color: var(--color-foreground-muted);
	}
	.action-btn.mic:hover:not(:disabled) {
		background-color: var(--hover-bg);
		color: var(--color-foreground);
	}
	.action-btn.mic:active:not(:disabled) {
		background-color: var(--press-bg);
	}
	/* Listening: the mic is a stop in send's own fill, as on the phone, and
	   a ring leaves it while it hears you. */
	.action-btn.mic.listening,
	.action-btn.mic.listening:hover:not(:disabled) {
		background-color: var(--color-primary);
		color: var(--color-surface);
	}
	.action-btn.mic.listening::after {
		content: "";
		position: absolute;
		inset: 0;
		border: 1.5px solid var(--color-primary);
		border-radius: var(--radius-full);
		pointer-events: none;
		animation: mic-ring 1.4s var(--ease-premium) infinite;
	}
	@keyframes mic-ring {
		from {
			opacity: 0.6;
			transform: scale(1);
		}
		to {
			opacity: 0;
			transform: scale(1.7);
		}
	}

	/* On a computer the last button is a circle the size of (+) beside it,
	   and the arrow lifts under the pointer. The phone keeps the square. */
	.plus-end .action-btn {
		position: relative;
		width: 2rem;
		height: 2rem;
		border-radius: var(--radius-full);
	}
	.plus-end .action-btn .arrow :global(svg) {
		transition: transform 180ms var(--ease-premium);
	}
	.plus-end .action-btn:hover:not(:disabled) .arrow.active :global(svg) {
		transform: translateY(-1.5px);
	}

	/* Listening: four bars move where the words will start. */
	.bars {
		display: inline-flex;
		align-items: center;
		/* design-ok: the bars are 2px wide and stand 2px apart. */
		gap: 2px;
		flex: none;
		align-self: center;
		height: 16px;
		margin-right: 8px;
	}
	.bars span {
		width: 2px;
		height: 14px;
		border-radius: var(--radius-full);
		background: var(--color-primary);
		animation: mic-bar 900ms ease-in-out infinite;
	}
	.bars span:nth-child(2) { animation-delay: -300ms; }
	.bars span:nth-child(3) { animation-delay: -600ms; }
	.bars span:nth-child(4) { animation-delay: -150ms; }
	@keyframes mic-bar {
		0%, 100% { transform: scaleY(0.3); }
		50% { transform: scaleY(1); }
	}

	@media (prefers-reduced-motion: reduce) {
		.action-btn.mic.listening::after {
			display: none;
		}
		.bars span {
			animation: none;
			transform: scaleY(0.6);
		}
		.plus-end .action-btn .arrow :global(svg) {
			transition: none;
			transform: none;
		}
	}

	/* Icon crossfade/flip: all states share one stacked box; the active one
	   rotates+fades in while the outgoing one rotates+fades out. */
	.icon-swap {
		position: relative;
		width: 1.125rem;
		height: 1.125rem;
	}

	.swap-icon {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		opacity: 0;
		transform: rotate(-90deg) scale(0.5);
		transition:
			opacity 0.16s ease,
			transform 0.24s cubic-bezier(0.34, 1.35, 0.64, 1);
		pointer-events: none;
	}

	.swap-icon.active {
		opacity: 1;
		transform: rotate(0deg) scale(1);
	}

	/* Keep the fade, drop the turn. */
	@media (prefers-reduced-motion: reduce) {
		.swap-icon {
			transform: none;
			transition: opacity 0.16s ease;
		}
	}

</style>
