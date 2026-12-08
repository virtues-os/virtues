<!--
	DocumentEditor: the block editor for a page whose text is a Yjs tree
	(lib/document). Mount it once the binding has synced; it writes nothing on
	mount.

	It drives the page's existing pieces: MentionMenu on `@`, SlashMenu on `/`,
	SelectionToolbar on a selection (lib/document/toolbar.ts says when and
	where; in a code block it offers Ask AI alone), AiPromptPopover on ⌘J,
	`/ai` and Ask AI, the link panel on ⌘K (claimed from the app's own ⌘K
	while there is a link or text to link), FindBar on ⌘F, TableMenu in a
	table (Alt-F10 takes the keyboard there), SuggestionBar in a proposal.
	It reports what the page around it shows: the status bar's counts
	(`onDocChange`, 300 ms after the last change, saying whether any of it
	was typed here), the outline (`onOutline`, `onOutlineNav`) and the
	editor itself (`onEditorReady`, and the registry by page).
	A paste converts markdown in the page (lib/document/converter.ts): the
	page mounts this editor once the converter has loaded, failed, or taken
	three seconds (`converterSettled`).
-->

<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import type { Editor } from "@tiptap/core";
	import { Extension } from "@tiptap/core";
	import { isChangeOrigin } from "@tiptap/extension-collaboration";
	import { TextSelection } from "@tiptap/pm/state";
	import type { EditorView } from "@tiptap/pm/view";
	import type { Node as PmNode } from "@tiptap/pm/model";
	import { contract, isRoute } from "$lib/document/schema";
	import { toast } from "svelte-sonner";
	import "$lib/document/document.css";
	import { codeAt, createPageEditor, setPageEditorState, type EditorBinding, type TreeAiDriver } from "$lib/document/editor";
	import { skillCommands, insertEntity, treeCommands, type TreeCommand } from "$lib/document/commands";
	import { closeTrigger, openTrigger, pickedRange, setTriggerHint, triggerState, triggers } from "$lib/document/triggers";
	import { markLanding } from "$lib/document/landing";
	import { find } from "$lib/document/find";
	import { focusMode, setFocusMode } from "$lib/document/focus";
	import { codeHighlight } from "$lib/document/code";
	import { pasteHandling } from "$lib/document/paste";
	import { addFiles, mediaUploads } from "$lib/document/media";
	import { anchorAt, anchorRange, pinAt, placeOf, resolveRange, type Anchor, type AnchoredRange, type Pinned } from "$lib/document/anchor";
	import { canEditLinkAtSelection, editLinkAtSelection, linkContext, links, openLink, previewType } from "$lib/document/links";
	import { cellAt, selectionForCellMenu, tableActions, tableBarAnchor, tableMenuItems } from "$lib/document/tables";
	import { aiPresence } from "$lib/document/presence";
	import {
		acceptAllProposals,
		acceptProposal,
		proposalAt,
		proposalIds,
		proposalKeys,
		proposalSaid,
		rejectAllProposals,
		rejectProposal,
	} from "$lib/document/suggestions";
	import { selectionToolbarAt, toolbarTiming, visibleBottom, type ToolbarTiming } from "$lib/document/toolbar";
	import { shortcuts } from "$lib/shortcuts/registry.svelte";
	import { contextGesture, type ContextHandler } from "$lib/document/gesture";
	import { registerTreeEditor, unregisterTreeEditor } from "$lib/document/registry";
	import { treeHeadings, treeOutlineNav, scrollerOf } from "$lib/document/outline";
	import { treeStats } from "$lib/document/stats";
	import { filterCommands } from "$lib/components/menuCommand";
	import type { DocStats } from "$lib/components/pages/stats";
	import type { OutlineNav, PageHeading } from "$lib/components/pages/outline";
	import type { AiIntent } from "$lib/ai/inlineComplete";
	import { listSkills } from "$lib/api/client";
	import { contextMenu } from "$lib/stores/contextMenu.svelte";
	import { pageDisplay } from "$lib/stores/pageDisplay.svelte";
	import { veil } from "$lib/stores/veil.svelte";
	import MentionMenu from "$lib/components/pages/MentionMenu.svelte";
	import type { MentionRow } from "$lib/mentions/menu";
	import { warmRefs } from "$lib/mentions/search";
	import RefPreview from "$lib/components/RefPreview.svelte";
	import RecordCard from "$lib/components/RecordCard.svelte";
	import { RECORD_CITE, recordCards, type RecordCiteDetail } from "$lib/utils/recordCards.svelte";
	import { windowShellStore } from "$lib/stores/window-shell.svelte";
	import SlashMenu from "$lib/components/SlashMenu.svelte";
	import SelectionToolbar from "$lib/components/SelectionToolbar.svelte";
	import AiPromptPopover from "$lib/components/pages/AiPromptPopover.svelte";
	import FindBar from "$lib/components/pages/FindBar.svelte";
	import { portal } from "$lib/actions/portal";
	import { fade, fly } from "$lib/utils/transitions";
	import { cubicOut } from "svelte/easing";
	import TableMenu from "$lib/components/pages/TableMenu.svelte";
	import SuggestionBar from "$lib/components/pages/SuggestionBar.svelte";

	interface Props {
		/** The page's binding: a `TreeDocument`, synced. */
		doc: EditorBinding;
		pageId: string;
		/** The page's title, for the inline writer's context. */
		pageTitle?: string;
		/**
		 * The page is an article (a wiki article or a day page): the inline
		 * writer's markdown is read as an article's, its footnotes, figures
		 * and veils the article's own.
		 */
		article?: boolean;
		editable: boolean;
		/** The page is drawn as an A4 sheet (stores/pageWidth.svelte.ts). */
		sheet?: boolean;
		placeholder?: string;
		/** The inline writer; without one, Ask AI is not offered. */
		ai?: TreeAiDriver;
		/** 300 ms after the last change; `local` when any of it was typed here. */
		onDocChange?: (stats: DocStats, local: boolean) => void;
		onOutline?: (headings: PageHeading[]) => void;
		onOutlineNav?: (nav: OutlineNav | null) => void;
		onEditorReady?: (editor: Editor | null) => void;
		/**
		 * Where the find bar docks: the page's top bar, where it takes the
		 * toolbar's place in the row. Without one it floats at the top of the text.
		 */
		findHost?: HTMLElement | null;
		/** Told when the find bar docks in `findHost` and when it leaves, so the toolbar can step aside. */
		onFindOpen?: (open: boolean) => void;
	}

	let {
		doc,
		pageId,
		pageTitle,
		article = false,
		editable,
		sheet = false,
		placeholder = "Start writing, or press / for commands…",
		ai,
		onDocChange,
		onOutline,
		onOutlineNav,
		onEditorReady,
		findHost = null,
		onFindOpen,
	}: Props = $props();

	const DOC_CHANGE_MS = 300;

	let host: HTMLDivElement;
	let frame: HTMLDivElement;
	let editor = $state<Editor | null>(null);
	/** Bumped on every transaction, so overlays that read the editor follow it. */
	let revision = $state(0);

	// ── Menus ────────────────────────────────────────────────────────────
	let slashOpen = $state(false);
	let slashPos = $state({ x: 0, y: 0 });
	let slashQuery = $state("");
	let slashFrom = 0;
	/** The skills to insert, when the Skill command asked for them; otherwise the commands. */
	let skillList = $state<TreeCommand[] | null>(null);
	/** Where the menus over the page opened, held to the page as it scrolls (`placeMenus`). */
	let slashPin: Pinned | null = null;
	let pickerPin: Pinned | null = null;
	let aiPin: Pinned | null = null;

	let pickerOpen = $state(false);
	let pickerPos = $state({ x: 0, y: 0 });
	/** What is typed after the `@`: the menu's query. */
	let mentionQuery = $state("");
	/** The routes the page mentions as the menu opens: they come first in it. */
	let mentionInPage = $state<Set<string>>(new Set());
	/**
	 * Counts the `@` menu's openings. Each one gets a fresh menu: one still
	 * fading out from the last pick would otherwise come back as it was.
	 */
	let mentionOpens = $state(0);
	/**
	 * What the mention replaces when the `@` is no longer open: the `@`, or
	 * nothing at a position. Anchored, so edits made while the picker is
	 * open move it with the text.
	 */
	let pickerRange: AnchoredRange | null = null;

	let toolbarOpen = $state(false);
	let toolbarPos = $state({ x: 0, y: 0 });
	/** The selection is in a code block, which holds no marks: the toolbar offers Ask AI alone. */
	let toolbarInCode = $state(false);
	/** When the toolbar may show: never mid-drag, a keyboard selection once it holds still. */
	let toolbarTimer: ToolbarTiming | null = null;
	let toolbarMarks = $state({ strong: false, em: false, underline: false, code: false, strikethrough: false, link: false });
	/** The selection the toolbar was dismissed on; it stays away until the selection changes. */
	let toolbarDismissed: { from: number; to: number } | null = null;
	/** When the selection last moved: a click that moves it also closes the toolbar, and is no dismissal. */
	let selectionMovedAt = 0;

	let aiOpen = $state(false);
	let aiPos = $state({ x: 0, y: 0 });
	let aiIntent = $state<AiIntent>("continue");

	let findOpen = $state(false);
	$effect(() => onFindOpen?.(findOpen && !!findHost));
	/** A motion's length, or none when the person asks for reduced motion. */
	const motion = (ms: number) =>
		reducedMotion() ? 0 : ms;
	let findInitial = $state("");

	let tableAnchor = $state<{ x: number; y: number; width: number } | null>(null);
	/** The element the page scrolls in, once mounted. */
	let pageScroller: HTMLElement | null = null;
	let tableMenu = $state<{ focus(): void } | null>(null);
	/** The keyboard is in the table's bar, which stays while it is. */
	let tableMenuFocused = false;

	let suggestion = $state<{ id: string; x: number; y: number; count: number } | null>(null);
	/** What a screen reader is told as the caret comes into a proposal; the bar beside it is never focused. */
	let suggestionSaid = $state("");

	let hover = $state<{ anchor: HTMLElement; href: string; label: string } | null>(null);
	let hoverHide: ReturnType<typeof setTimeout> | null = null;

	// The record card: a mention of a record or a link to one opens it, and
	// ← and → step through the page's records in order (lib/utils/recordCards).
	const cards = recordCards(() => frame, { mark: false });

	let fileInput: HTMLInputElement;
	let fileAccept = $state("*/*");
	/** Where the files the file dialog returns go: anchored while it is open. */
	let fileAt: Anchor | null = null;

	// ── Reporting ────────────────────────────────────────────────────────
	let changeTimer: ReturnType<typeof setTimeout> | null = null;
	let changedHere = false;

	function report() {
		changeTimer = null;
		if (!editor || editor.isDestroyed) return;
		const local = changedHere;
		changedHere = false;
		onDocChange?.(treeStats(editor.state.doc), local);
		reportOutline(editor.state.doc);
	}

	/**
	 * The outline, only when its headings changed. A new array on every
	 * report made the outline rail measure itself again after each pause in
	 * typing, though the words typed were almost never in a heading.
	 */
	let outlineKey: string | null = null;
	function reportOutline(doc: PmNode) {
		if (!onOutline) return;
		const headings = treeHeadings(doc);
		const key = JSON.stringify(headings);
		if (key === outlineKey) return;
		outlineKey = key;
		onOutline(headings);
	}

	function scheduleReport(local: boolean) {
		changedHere ||= local;
		if (changeTimer) clearTimeout(changeTimer);
		changeTimer = setTimeout(report, DOC_CHANGE_MS);
	}

	// ── Helpers ──────────────────────────────────────────────────────────
	function coordsAt(view: EditorView, pos: number): { x: number; y: number } {
		const c = view.coordsAtPos(Math.min(pos, view.state.doc.content.size));
		return { x: c.left, y: c.bottom };
	}

	const coarse = () => typeof matchMedia !== "undefined" && matchMedia("(pointer: coarse)").matches;

	// ── The insert menu and its pickers ──────────────────────────────────
	const commandHost = {
		pickFiles(kind: "image" | "file", pos: number) {
			if (!editor) return;
			fileAccept = kind === "image" ? "image/*" : "*/*";
			fileAt = anchorAt(editor.state, pos);
			// The accept change must reach the input before it opens.
			queueMicrotask(() => fileInput?.click());
		},
		async pickSkill(pos: number) {
			if (!editor) return;
			const at = coordsAt(editor.view, pos);
			const pin = pinAt(editor.view, pos, at);
			try {
				const list = skillCommands(await listSkills(), pin.at);
				if (!list.length) {
					toast("You have no site to show in a page yet. Ask for one in chat.");
					return;
				}
				skillList = list;
				slashPin = pin;
				slashPos = placeOf(editor.view, pin) ?? at;
				slashOpen = true;
			} catch (err) {
				toast.error("Couldn't load your sites", {
					description: err instanceof Error ? err.message : String(err),
				});
			}
		},
		// The insert menu's Mention writes the `@`, so the menu reads what is typed after it.
		mention(pos: number) {
			if (!editor) return;
			openTrigger(editor.view, "@", pos);
			editor.commands.focus();
		},
		askAi(pos: number) {
			if (!editor || !ai) return;
			openAi(coordsAt(editor.view, pos), "continue", pos);
		},
	};

	const allCommands = treeCommands(commandHost);
	const commands = $derived.by(() => {
		if (skillList) return skillList;
		const list = ai ? allCommands : allCommands.filter((c) => c.label !== "Ask AI");
		return filterCommands(list, slashQuery);
	});

	function handleSlashSelect(cmd: TreeCommand) {
		if (!editor) return;
		const listing = skillList !== null;
		slashOpen = false;
		skillList = null;
		if (listing) {
			cmd.run(editor, { from: 0, to: 0 });
			return;
		}
		// Where the `/` is now: someone else's edit may have moved it.
		const at = triggerState(editor.state, "/");
		const range = { from: at.active ? at.from : slashFrom, to: editor.state.selection.from };
		closeTrigger(editor.view, "/");
		cmd.run(editor, range);
	}

	function handleSlashClose() {
		slashOpen = false;
		skillList = null;
		if (editor) {
			closeTrigger(editor.view, "/");
			editor.commands.focus();
		}
	}

	function handleMention(row: MentionRow) {
		if (!editor) return;
		pickerOpen = false;
		const caret = editor.state.selection.from;
		const at = (pickerRange && resolveRange(pickerRange)) ?? { from: caret, to: caret };
		const range = pickedRange(editor.state, "@", at);
		closeTrigger(editor.view, "@");
		if (isRoute(row.url)) markLanding(row.url);
		insertEntity(editor, range, { name: row.label, url: row.url, entity_type: row.kind, mime_type: row.mimeType });
	}

	/** The menu closed with nothing picked: what was typed after the `@` stays as text. */
	function handleMentionClose() {
		pickerOpen = false;
		if (!editor) return;
		closeTrigger(editor.view, "@");
		editor.commands.focus();
	}

	/** The routes the page mentions or links to. */
	function mentionedRoutes(node: PmNode): Set<string> {
		const out = new Set<string>();
		node.descendants((n) => {
			if (n.type.name === "mention" && n.attrs.to) out.add(String(n.attrs.to));
			for (const m of n.marks) if (m.type.name === "link" && isRoute(String(m.attrs.href ?? ""))) out.add(String(m.attrs.href));
		});
		return out;
	}

	/** The card beside the menu needs room beside it, and the veil keeps a record's words off the screen. */
	const menuPeeks = () => !veil.hiding && !coarse() && !matchMedia("(max-width: 40rem)").matches;

	function handleFiles(e: Event) {
		const input = e.target as HTMLInputElement;
		const files = Array.from(input.files ?? []);
		input.value = "";
		if (editor && files.length) addFiles(editor.view, files, fileAt ?? editor.state.selection.from);
		fileAt = null;
	}

	// ── Selection toolbar ────────────────────────────────────────────────
	type MarkName = "strong" | "em" | "underline" | "code" | "strikethrough" | "link";

	function handleFormat(mark: MarkName) {
		if (!editor) return;
		const c = editor.chain().focus();
		if (mark === "strong") c.toggleBold().run();
		else if (mark === "em") c.toggleItalic().run();
		else if (mark === "underline") c.toggleUnderline().run();
		else if (mark === "code") c.toggleCode().run();
		else if (mark === "strikethrough") c.toggleStrike().run();
		else {
			toolbarOpen = false;
			editLinkAtSelection(editor, toolbarPos);
		}
	}

	function handleToolbarClose() {
		if (!editor) return;
		// A click in the page that made a new selection: the bar follows it.
		if (performance.now() - selectionMovedAt < 400) {
			updateToolbar(editor);
			return;
		}
		toolbarOpen = false;
		toolbarDismissed = { from: editor.state.selection.from, to: editor.state.selection.to };
	}

	function updateToolbar(e: Editor) {
		const sel = e.state.selection;
		const place = codeAt(e.state);
		const show =
			e.isEditable &&
			sel instanceof TextSelection &&
			!sel.empty &&
			place !== "across" &&
			(place === "text" || !!ai) &&
			e.view.hasFocus() &&
			!e.view.composing &&
			(toolbarTimer?.ready() ?? true) &&
			!(toolbarDismissed && toolbarDismissed.from === sel.from && toolbarDismissed.to === sel.to);
		if (!show) {
			toolbarOpen = false;
			if (toolbarDismissed && (sel.from !== toolbarDismissed.from || sel.to !== toolbarDismissed.to)) toolbarDismissed = null;
			return;
		}
		const start = e.view.coordsAtPos(sel.from);
		const end = e.view.coordsAtPos(sel.to);
		// On touch the platform's own menu sits above a selection; the bar goes
		// under it, unless the keyboard leaves no room there.
		toolbarPos = selectionToolbarAt(start, end, { coarse: coarse(), bottom: visibleBottom() });
		toolbarInCode = place === "code";
		toolbarMarks = {
			strong: e.isActive("bold"),
			em: e.isActive("italic"),
			underline: e.isActive("underline"),
			code: e.isActive("code"),
			strikethrough: e.isActive("strike"),
			link: e.isActive("link"),
		};
		toolbarOpen = true;
	}

	// ── The inline writer ────────────────────────────────────────────────
	/** The prompt at `at` on screen, opened at `pos` in the page. */
	function openAi(at: { x: number; y: number }, intent: AiIntent, pos: number) {
		// A code block takes a rewrite outright; across its edge nothing could be proposed.
		if (!editor || !ai || codeAt(editor.state) === "across") return;
		aiPos = at;
		aiPin = pinAt(editor.view, pos, at);
		aiIntent = intent;
		aiOpen = true;
	}

	function openAiAtCaret() {
		if (!editor) return;
		const sel = editor.state.selection;
		openAi(coordsAt(editor.view, sel.head), sel.empty ? "continue" : "rewrite", sel.head);
	}

	function handleAiSubmit(instruction: string) {
		aiOpen = false;
		if (!editor || !ai) return;
		editor.commands.focus();
		ai.start({ editor, intent: aiIntent, instruction, pageTitle, article });
	}

	function handleAiClose() {
		aiOpen = false;
		editor?.commands.focus();
	}

	// ── Tables and proposals, while the caret is in one ─────────────────
	function updateTable(e: Editor) {
		const at = e.isEditable && (e.view.hasFocus() || tableMenuFocused) ? cellAt(e.state) : null;
		if (!at) {
			tableAnchor = null;
			return;
		}
		const dom = e.view.nodeDOM(at.tablePos) as HTMLElement | null;
		const box = dom?.getBoundingClientRect();
		// The top of the page's visible part: its scroller's, or the window's.
		const top = !pageScroller || pageScroller === document.scrollingElement ? 0 : Math.max(0, pageScroller.getBoundingClientRect().top);
		tableAnchor = box ? tableBarAnchor(box, top) : null;
	}

	/**
	 * The menus opened at a place in the page (the `/` menu, the skill
	 * list, the `@` picker, the inline writer's prompt) go where that place
	 * is now: each is placed once, by screen coordinates, and the page
	 * scrolls under it.
	 */
	function placeMenus(e: Editor) {
		if (slashOpen) slashPos = placeOf(e.view, slashPin) ?? slashPos;
		if (pickerOpen) pickerPos = placeOf(e.view, pickerPin) ?? pickerPos;
		if (aiOpen) aiPos = placeOf(e.view, aiPin) ?? aiPos;
	}

	function updateSuggestion(e: Editor) {
		const sel = e.state.selection;
		const p = e.isEditable && sel.empty ? proposalAt(e.state, sel.head) : null;
		if (!p) {
			suggestion = null;
			suggestionSaid = "";
			return;
		}
		if (suggestion?.id !== p.id) {
			suggestionSaid = proposalSaid(p, {
				accept: shortcuts.format("mod+alt+enter"),
				reject: shortcuts.format("mod+alt+backspace"),
			});
		}
		const at = coordsAt(e.view, sel.head);
		suggestion = { id: p.id, ...at, count: proposalIds(e.state).length };
	}

	const proposalContext: ContextHandler = (view, at) => {
		const e = editor;
		if (!e || !e.isEditable) return false;
		const p = proposalAt(view.state, at.pos);
		if (!p) return false;
		contextMenu.show({ x: at.x, y: at.y }, [
			{ id: "accept", label: "Accept", icon: "mynaui:check", action: () => void acceptProposal(e, p.id) },
			{ id: "reject", label: "Reject", icon: "mynaui:x", action: () => void rejectProposal(e, p.id) },
		]);
		return true;
	};

	// A heading's level mark (Flat headings) opens this: the levels the
	// contract allows up to 3, any deeper one the heading already has, and Text.
	const headingMenu = (view: EditorView, pos: number, at: { x: number; y: number }) => {
		const node = view.state.doc.nodeAt(pos);
		if (!node || node.type.name !== "heading") return;
		const current = Number(node.attrs.level);
		const levels = [1, 2, 3];
		if (current > 3) levels.push(current);
		const id = node.attrs[contract.id.attr];
		// Where the heading is when a level is picked: another device or the
		// writer may have edited the page while the menu was open.
		const headingNow = (): { at: number; heading: typeof node } | null => {
			const { doc } = view.state;
			const same = doc.nodeAt(pos);
			if (same === node) return { at: pos, heading: same };
			if (!id) return null;
			let found: { at: number; heading: typeof node } | null = null;
			doc.descendants((n, p) => {
				if (found) return false;
				if (n.type.name === "heading" && n.attrs[contract.id.attr] === id) found = { at: p, heading: n };
				return !n.isTextblock;
			});
			return found;
		};
		const setLevel = (level: number) => {
			const now = headingNow();
			if (now) view.dispatch(view.state.tr.setNodeMarkup(now.at, undefined, { ...now.heading.attrs, level }));
		};
		const toText = () => {
			const now = headingNow();
			if (!now) return;
			const paragraph = view.state.schema.nodes.paragraph;
			view.dispatch(view.state.tr.setNodeMarkup(now.at, paragraph, id ? { [contract.id.attr]: id } : null));
		};
		contextMenu.show(at, [
			...levels.map((level) => ({
				id: `heading-${level}`,
				label: `Heading ${level}`,
				shortcut: "#".repeat(level),
				checked: level === current,
				role: "menuitemradio" as const,
				action: () => setLevel(level),
			})),
			{ id: "heading-text", label: "Text", dividerBefore: true, action: toText },
		]);
		view.focus();
	};

	const tableContext: ContextHandler = (view, at) => {
		const e = editor;
		if (!e || !e.isEditable || !at.target.closest("td, th")) return false;
		const selection = selectionForCellMenu(view.state, at.pos);
		if (!selection.eq(view.state.selection)) view.dispatch(view.state.tr.setSelection(selection));
		const actions = tableActions(e);
		if (!actions.length) return false;
		contextMenu.show({ x: at.x, y: at.y }, tableMenuItems(actions));
		return true;
	};

	// ── Link previews ────────────────────────────────────────────────────
	// A mention of a record is a `Ref`, which asks the page for its card.
	$effect(() => {
		const el = frame;
		if (!el) return;
		const onCite = (e: Event) => {
			const { route, focus } = (e as CustomEvent<RecordCiteDetail>).detail;
			e.preventDefault();
			cards.show(route, e.target as HTMLElement, focus);
		};
		el.addEventListener(RECORD_CITE, onCite);
		return () => el.removeEventListener(RECORD_CITE, onCite);
	});

	function openRecordBeside(ref: string) {
		const label = cards.open?.anchor.textContent ?? undefined;
		cards.close();
		windowShellStore.openRouteBeside(ref, label);
	}

	function showPreview(anchor: HTMLElement, href: string, label: string) {
		if (hoverHide) clearTimeout(hoverHide);
		hover = { anchor, href, label };
	}

	function hidePreview() {
		if (hoverHide) clearTimeout(hoverHide);
		hoverHide = setTimeout(() => (hover = null), 160);
	}

	// ── The page's keys ──────────────────────────────────────────────────
	const pageKeys = Extension.create({
		name: "pageKeys",
		addKeyboardShortcuts() {
			return {
				"Mod-k": ({ editor: e }) => {
					const c = coordsAt(e.view, e.state.selection.from);
					return editLinkAtSelection(e, c);
				},
				// The table's bar, from the keyboard (as Alt-F10 reaches a toolbar elsewhere).
				"Alt-F10": ({ editor: e }) => {
					if (!cellAt(e.state) || !tableMenu) return false;
					tableMenu.focus();
					return true;
				},
				"Mod-j": () => {
					if (!ai) return false;
					openAiAtCaret();
					return true;
				},
				"Mod-Shift-f": () => {
					pageDisplay.toggleFocus();
					return true;
				},
				Escape: () => {
					if (!ai?.isActive()) return false;
					if (editor) ai.abortIn(editor);
					return true;
				},
			};
		},
	});

	// ── Lifecycle ────────────────────────────────────────────────────────
	let cleanup: (() => void) | null = null;

	onMount(() => {
		// The first `@` opens with rows: the empty query's answer is asked for now.
		if (editable) warmRefs();
		const e = createPageEditor({
			element: host,
			doc,
			editable,
			placeholder,
			label: pageTitle,
			spellcheck: pageDisplay.spellcheck,
			headingMenu,
			plugins: [
				triggers([
					{
						char: "/",
						onOpen: (coords, from) => {
							slashFrom = from;
							slashPos = coords;
							slashPin = editor ? pinAt(editor.view, from, coords) : null;
							skillList = null;
							slashOpen = true;
						},
						onQuery: (q) => (slashQuery = q),
						onClose: () => {
							slashQuery = "";
							if (!skillList) slashOpen = false;
						},
					},
					{
						char: "@",
						token: "doc-mention-typing",
						onOpen: (coords, from) => {
							if (!editor) return;
							pickerRange = anchorRange(editor.state, from, from + 1);
							mentionQuery = triggerState(editor.state, "@").query;
							mentionInPage = mentionedRoutes(editor.state.doc);
							pickerPos = coords;
							pickerPin = pinAt(editor.view, from, coords);
							mentionOpens++;
							pickerOpen = true;
						},
						onQuery: (q) => (mentionQuery = q),
						onClose: () => (pickerOpen = false),
					},
				]),
				find({
					onOpen: (selected) => {
						findInitial = selected;
						// Reopening with a new selection remounts the bar.
						findOpen = false;
						queueMicrotask(() => (findOpen = true));
					},
					onClose: () => (findOpen = false),
				}),
				focusMode(pageDisplay.focusMode),
				codeHighlight(),
				pasteHandling(),
				mediaUploads(),
				links({ onHover: showPreview, onLeave: hidePreview, onCite: (el, href) => cards.show(href, el) }),
				aiPresence(),
				contextGesture([linkContext(() => editor), proposalContext, tableContext]),
				proposalKeys(),
				pageKeys,
			],
		});
		editor = e;

		// The editor can dispatch while Svelte is rendering (a menu taking
		// focus blurs it), and state must not change mid-render: the menus
		// follow the editor a microtask later, once per burst of transactions.
		let followQueued = false;
		const follow = () => {
			if (followQueued) return;
			followQueued = true;
			queueMicrotask(() => {
				followQueued = false;
				if (e.isDestroyed) return;
				revision++;
				updateToolbar(e);
				updateTable(e);
				updateSuggestion(e);
				cards.reattach();
			});
		};
		toolbarTimer = toolbarTiming(e.view, follow);
		e.on("transaction", ({ transaction }) => {
			if (transaction.selectionSet) selectionMovedAt = performance.now();
			toolbarTimer?.note(transaction);
			if (transaction.docChanged) scheduleReport(!isChangeOrigin(transaction));
			follow();
		});
		e.on("focus", follow);
		// A click on a menu over the page keeps focus (they cancel mousedown);
		// anything else that takes it hides the menus that need it.
		e.on("blur", follow);

		// Everything over the page follows it when it scrolls: the table's
		// bar, the toolbar, Accept and Reject, and the menus opened at a place.
		// The document's own scroller reports its scrolling on the window.
		pageScroller = scrollerOf(frame);
		const scroller: HTMLElement | Window = pageScroller === document.scrollingElement ? window : pageScroller;
		const onScroll = () => {
			updateTable(e);
			updateSuggestion(e);
			if (toolbarOpen) updateToolbar(e);
			placeMenus(e);
		};
		scroller.addEventListener("scroll", onScroll, { passive: true });

		// ⌘K is the app's (Ask or search) everywhere but here, where it links
		// the selection or edits the link at the caret, when there is one.
		const releaseLinkKey = shortcuts.claim(e.view.dom, "mod+k", () => canEditLinkAtSelection(e.state));

		cleanup = () => {
			scroller.removeEventListener("scroll", onScroll);
			releaseLinkKey();
			toolbarTimer?.destroy();
			toolbarTimer = null;
		};

		registerTreeEditor(pageId, e);
		onEditorReady?.(e);
		onOutlineNav?.(treeOutlineNav(e));
		onDocChange?.(treeStats(e.state.doc), false);
		outlineKey = null;
		reportOutline(e.state.doc);
	});

	$effect(() => {
		const on = pageDisplay.focusMode;
		if (editor && !editor.isDestroyed) setFocusMode(editor.view, on);
	});

	// Editable or read only, spelling checked or not, and named for its page:
	// the editor's attributes say each to assistive technology too.
	$effect(() => {
		const state = { editable, spellcheck: pageDisplay.spellcheck, label: pageTitle };
		if (editor && !editor.isDestroyed) setPageEditorState(editor, state);
	});

	onDestroy(() => {
		const e = editor;
		if (changeTimer) clearTimeout(changeTimer);
		if (hoverHide) clearTimeout(hoverHide);
		cleanup?.();
		if (e) {
			ai?.abortIn(e);
			unregisterTreeEditor(pageId, e);
			onEditorReady?.(null);
			onOutlineNav?.(null);
			e.destroy();
		}
		editor = null;
	});
</script>

<input bind:this={fileInput} type="file" accept={fileAccept} multiple hidden onchange={handleFiles} />

<div
	bind:this={frame}
	class="document-editor"
	class:prose--article={pageDisplay.article}
	class:prose--flat-headings={pageDisplay.headingMode === "flat"}
	class:doc-page-view={sheet}
	class:doc-veiled={veil.hiding}
	style:--prose-family={pageDisplay.fontFamily}
	style:--prose-size={pageDisplay.fontSize}
	style:--prose-lh={pageDisplay.lineHeight}
	style:--prose-scale={pageDisplay.scale}
>
	{#if findOpen && editor && findHost}
		<!-- In from the right, where the toolbar's icons were; out as they come back. -->
		<div
			class="find-dock"
			use:portal={findHost}
			in:fly={{ x: 16, duration: motion(160), easing: cubicOut }}
			out:fade={{ duration: motion(100) }}
		>
			<FindBar editor={editor} initial={findInitial} {revision} docked onClose={() => (findOpen = false)} />
		</div>
	{:else if findOpen && editor}
		<FindBar editor={editor} initial={findInitial} {revision} onClose={() => (findOpen = false)} />
	{/if}

	<div class="document-editor-host" bind:this={host}></div>
	<div class="sr-only" aria-live="polite">{suggestionSaid}</div>

	{#if editor}
		{#if pickerOpen}
			{#key mentionOpens}
				<MentionMenu
					query={mentionQuery}
					position={pickerPos}
					inPage={mentionInPage}
					self="/page/{pageId}"
					peeks={menuPeeks()}
					onSelect={handleMention}
					onClose={handleMentionClose}
					onHint={(hint) => editor && setTriggerHint(editor.view, "@", hint)}
				/>
			{/key}
		{/if}

		{#if slashOpen}
			<SlashMenu {commands} position={slashPos} onSelect={handleSlashSelect} onClose={handleSlashClose} />
		{/if}

		{#if toolbarOpen && !slashOpen && !pickerOpen}
			<SelectionToolbar
				position={toolbarPos}
				activeMarks={toolbarMarks}
				marks={!toolbarInCode}
				onFormat={handleFormat}
				onAskAi={ai
					? () => {
							toolbarOpen = false;
							if (editor) openAi(toolbarPos, "rewrite", editor.state.selection.from);
						}
					: undefined}
				onClose={handleToolbarClose}
			/>
		{/if}

		{#if aiOpen}
			<AiPromptPopover position={aiPos} intent={aiIntent} onSubmit={handleAiSubmit} onClose={handleAiClose} />
		{/if}

		{#if tableAnchor && !toolbarOpen}
			<TableMenu
				bind:this={tableMenu}
				editor={editor}
				anchor={tableAnchor}
				{revision}
				onFocusChange={(inside) => {
					tableMenuFocused = inside;
					if (editor) updateTable(editor);
				}}
			/>
		{/if}

		{#if suggestion && !toolbarOpen}
			{@const e = editor}
			{@const id = suggestion.id}
			<SuggestionBar
				position={suggestion}
				count={suggestion.count}
				onAccept={() => acceptProposal(e, id)}
				onReject={() => rejectProposal(e, id)}
				onAcceptAll={() => acceptAllProposals(e)}
				onRejectAll={() => rejectAllProposals(e)}
			/>
		{/if}

		{#if cards.open}
			<RecordCard
				anchor={cards.open.anchor}
				sources={[{ ref: cards.open.route }]}
				sentence={cards.open.sentence}
				mode={cards.open.mode}
				position={cards.open.position}
				focus={cards.open.focus}
				onopen={openRecordBeside}
				onstep={(by) => cards.step(by)}
				onclose={(back) => cards.close(back)}
			/>
		{/if}

		{#if hover}
			<RefPreview
				anchor={hover.anchor}
				type={previewType(hover.href)}
				label={hover.label}
				url={hover.href}
				onOpen={() => {
					const h = hover;
					hover = null;
					if (h) openLink(h.href, h.label);
				}}
				oncardenter={() => hoverHide && clearTimeout(hoverHide)}
				oncardleave={hidePreview}
			/>
		{/if}
	{/if}
</div>

<style>
	/* In the page toolbar's cell of the top bar's grid (.page-topbar), at its
	   right edge and 12px in, as the toolbar's own padding is. */
	.find-dock {
		grid-row: 1;
		grid-column: 3;
		justify-self: end;
		align-self: center;
		position: relative;
		z-index: var(--z-sticky);
		width: min(360px, calc(100% - 24px));
		margin-right: 12px;
	}

	.document-editor {
		position: relative;
	}

	.document-editor-host {
		position: relative;
	}
</style>
