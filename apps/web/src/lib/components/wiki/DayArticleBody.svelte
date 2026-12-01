<!--
	DayArticleBody.svelte

	The day article's body with its margin.

	Every sentence the writer tagged with evidence opens that evidence when
	clicked: the record's own words in a card beside it (RecordCard), with a
	way on to the record among the day's records, and a way to write in the
	margin. A table or
	a photo opens its evidence the same way, as a whole.

	The card opens in the margin beside its sentence when the page has a
	margin, as a popover when it doesn't, and as a sheet on a phone. While it
	is open, ← and → step to the previous and next sentence (or figure) with a
	source.

	A section's times sit above its heading. The margin holds the first time
	a place or a person is in your record (`placeMarks`), and your notes, in
	your hand (DayHand). A note written on a sentence sits beside it with a
	bracket over exactly that sentence; a note with no passage, or whose
	words are no longer on the page, sits beside the lead (the Abstract),
	saying what it was about. Where notes go is `placeNotes`
	(lib/wiki/dayNotes.ts).

	The Abstract leads the page as a paragraph of its own. On a short page,
	one paragraph and no headings, it runs into that paragraph, so the day
	reads as one entry.

	Paragraphs are drawn sentence by sentence (DayInline) so each can be its
	own element; a figure is DayFigure; headings, tables and photos go through
	Markdown, a table on the page's card (DayCard). On a narrow screen the
	margin drops under its block. The markdown and its footnotes come from
	`parseDayArticle` (lib/wiki/dayArticle.ts).
-->
<script lang="ts">
	import type { Snippet } from "svelte";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { tick } from "svelte";
	import Markdown from "$lib/components/Markdown.svelte";
	import {
		clockMinutes,
		dayStartIn,
		figureRefs,
		placeMarks,
		runInBlock,
		sensitiveSentence,
		abstractSentences,
		veilMarks,
		type ArticleBlock,
		type FirstMark,
		type MarginNote,
	} from "$lib/wiki/dayArticle";
	import { placeNotes, plainSentence, type NoteAnchor } from "$lib/wiki/dayNotes";
	import { getDayFirsts, type DayFirstsApi, type WikiNote } from "$lib/wiki/api";
	import { stepDay } from "$lib/timeline/day";
	import { inComposition } from "$lib/utils/ime";
	import { scrollerOf } from "$lib/document/outline";
	import { veiled } from "$lib/actions/veil";
	import { veil } from "$lib/stores/veil.svelte";
	import DayInline from "./DayInline.svelte";
	import RecordCard, { type CardMode } from "$lib/components/RecordCard.svelte";
	import DayCard from "./DayCard.svelte";
	import DayFigure from "./DayFigure.svelte";
	import DayHand from "./DayHand.svelte";

	interface Props {
		blocks: ArticleBlock[];
		/** The page's day, `YYYY-MM-DD`. */
		date: string;
		/** The zone the day was windowed in; null reads it in this device's zone. */
		timezone: string | null;
		/** The Abstract: its first word, set apart, the rest, and what the veil hides in it. */
		abstract?: { word: string; markdown: string; phrases: string[] } | null;
		/** News about the page (a rewrite, a painting), above the Abstract. */
		lead?: Snippet;
		/** Keep the Abstract in the lead even on a short page: the day's card wraps the two. */
		keepLead?: boolean;
		/** Your open notes on this day. */
		notes?: WikiNote[];
		/** Open the day's records on a cited item (`table:id`), from the sentence at `at`. */
		oncite?: (ref: string, at: { block: number; sentence: number } | null) => void;
		/** Draws a person link inside a sentence (the day's gloss card). */
		person?: Snippet<[{ name: string; url: string }]>;
		/** Keep a note you wrote; resolves to the saved note. */
		onwrite?: (body: string, anchor: NoteAnchor | null) => Promise<WikiNote>;
		onremove?: (id: number) => void;
		onundo?: (id: number) => void;
		/** Notes removed and waiting out their Undo. */
		removing?: number[];
		/** Notes whose removal just failed. */
		removeFailed?: number[];
	}

	let {
		blocks,
		date,
		timezone,
		abstract = null,
		lead,
		keepLead = false,
		notes = [],
		oncite,
		person,
		onwrite,
		onremove,
		onundo,
		removing = [],
		removeFailed = [],
	}: Props = $props();

	const context = (b: ArticleBlock) => b.notes.filter((n) => n.kind === "cx");

	/** The paragraph the Abstract runs into on a short page, or -1. */
	const runIn = $derived(abstract && !keepLead ? runInBlock(blocks) : -1);
	const blockEvidence = (b: ArticleBlock) => b.notes.filter((n) => n.kind === "ev" && n.ref);

	// ── Evidence ────────────────────────────────────────────────────────────
	/** What a card shows, and where a note written from it would go. */
	type Source = {
		evidence: MarginNote[];
		sentence: string;
		at: { block: number; sentence: number } | null;
		label: string;
	};

	/** Everything on the page with a source, in reading order: what ← and → step through. */
	type Stop = { id: string; source: Source };

	/** Every citation on the page by its record, so a figure's card can use the writer's label. */
	const cited = $derived(new Map(blocks.flatMap((b) => b.notes.filter((n) => n.kind === "ev" && n.ref).map((n) => [n.ref, n] as const))));
	const noteFor = (ref: string): MarginNote => cited.get(ref) ?? { kind: "ev", label: "", ref };

	function figureSource(fields: Record<string, string>, refs = figureRefs(fields)): Source {
		return { evidence: refs.map(noteFor), sentence: fields.text ?? "", at: null, label: "The record behind this figure" };
	}

	const stops = $derived<Stop[]>(
		blocks.flatMap((b, i): Stop[] => {
			if (b.kind === "paragraph") {
				return b.sentences.flatMap((s, j) =>
					s.evidence.length
						? [{ id: `${i}.${j}`, source: { evidence: s.evidence, sentence: s.markdown, at: { block: i, sentence: j }, label: "The record behind this sentence" } }]
						: [],
				);
			}
			if (b.kind === "figure") return b.fields && figureRefs(b.fields).length ? [{ id: `${i}`, source: figureSource(b.fields) }] : [];
			const ev = blockEvidence(b);
			return ev.length ? [{ id: `${i}`, source: { evidence: ev, sentence: b.markdown, at: null, label: "The record behind this passage" } }] : [];
		}),
	);

	/** The open card: the element it belongs to, what it shows, and where it sits. */
	type Open = Source & {
		anchor: HTMLElement;
		/** The keyboard control that opened it, which takes focus back on Escape. */
		trigger: HTMLElement | null;
		/** Its place in `stops`. */
		stop: string;
		mode: CardMode;
		place: { top: number; left: number; width: number } | null;
		/** Opened or stepped to from the keyboard: the card takes focus. */
		focus: boolean;
	};
	let open = $state<Open | null>(null);

	const sourceOf = $derived(new Map(stops.map((s) => [s.id, s.source])));

	const position = $derived.by(() => {
		const n = open ? stops.findIndex((s) => s.id === open!.stop) + 1 : 0;
		return n ? { n, total: stops.length } : null;
	});

	/** The nearest ancestor that scrolls: the page's right edge, for the card's width. */
	/**
	 * In the margin when the row has one: level with the anchor's first line,
	 * as wide as the margin and on into the page's right gutter, up to 20rem.
	 * Without a margin, a popover; on a phone, a sheet.
	 */
	function placeFor(anchor: HTMLElement): Pick<Open, "mode" | "place"> {
		const row = anchor.closest<HTMLElement>(".row");
		const style = row ? getComputedStyle(row) : null;
		const cols = style?.gridTemplateColumns.split(" ").map(parseFloat) ?? [];
		if (!root || !row || !style || cols.length < 2) {
			return { mode: matchMedia("(max-width: 40rem)").matches ? "sheet" : "popover", place: null };
		}
		const box = root.getBoundingClientRect();
		const rowBox = row.getBoundingClientRect();
		const left = rowBox.left - box.left + cols[0] + (parseFloat(style.columnGap) || 0);
		const view = scrollerOf(root);
		const right = view.getBoundingClientRect().left + view.clientWidth;
		const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
		const width = Math.min(20 * rem, Math.max(cols[1], right - (box.left + left) - rem));
		const top = (anchor.getClientRects()[0] ?? anchor.getBoundingClientRect()).top - box.top - 4;
		return { mode: "margin", place: { top, left, width } };
	}

	function show(o: Omit<Open, "mode" | "place">) {
		close();
		o.anchor.classList.add("active");
		o.trigger?.setAttribute("aria-expanded", "true");
		open = { ...o, ...placeFor(o.anchor) };
	}

	function close(returnFocus = false) {
		open?.anchor.classList.remove("active");
		open?.trigger?.setAttribute("aria-expanded", "false");
		if (returnFocus) open?.trigger?.focus({ preventScroll: true });
		open = null;
	}

	/** The card follows its sentence when the page reflows, and changes form when the margin comes or goes. */
	function reposition() {
		if (!open) return;
		const next = placeFor(open.anchor);
		const was = open.place;
		const moved = !was || !next.place || was.top !== next.place.top || was.left !== next.place.left || was.width !== next.place.width;
		if (next.mode !== open.mode || moved) open = { ...open, ...next };
	}

	const refsOf = (evidence: MarginNote[]) => evidence.map((n) => n.ref).filter(Boolean).join(" ");

	/** A click anywhere on the sentence (or table, or photo) opens its source; a second click closes it. */
	function onClick(e: MouseEvent, stop: string) {
		// A link inside the sentence is its own target, and a reader selecting
		// words to copy them isn't asking for the source.
		if ((e.target as HTMLElement).closest("button, a")) return;
		if (String(window.getSelection() ?? "").trim()) return;
		const anchor = e.currentTarget as HTMLElement;
		const source = sourceOf.get(stop);
		if (!source) return;
		if (open?.anchor === anchor) return close();
		show({ ...source, anchor, trigger: anchor.nextElementSibling as HTMLElement | null, stop, focus: false });
	}

	/** The same, from the "source" control after it, for the keyboard and screen readers. */
	function onTrigger(e: MouseEvent, stop: string) {
		const trigger = e.currentTarget as HTMLElement;
		const anchor = trigger.previousElementSibling as HTMLElement | null;
		const source = sourceOf.get(stop);
		if (!anchor || !source) return;
		if (open?.anchor === anchor) return close();
		show({ ...source, anchor, trigger, stop, focus: true });
	}

	/** A figure's own records, from the figure. Opened from the keyboard, the
	 *  figure is the control the card hands focus back to. */
	function citeFigure(block: number, refs: string[], anchor: HTMLElement, focus: boolean) {
		const fields = blocks[block]?.fields;
		if (!fields || !refs.length) return;
		if (open?.anchor === anchor) return close();
		show({ ...figureSource(fields, refs), anchor, trigger: focus ? anchor : null, stop: `${block}`, focus });
	}

	/** ← and →: the previous or next source on the page, scrolled into view. */
	function step(by: -1 | 1) {
		if (!open || !root) return;
		const next = stops[stops.findIndex((s) => s.id === open!.stop) + by];
		const el = next && root.querySelector<HTMLElement>(`[data-stop="${next.id}"]`);
		if (!next || !el) return;
		const focus = !!document.activeElement?.closest(".record-card");
		const still = reducedMotion();
		el.scrollIntoView({ block: "center", behavior: still ? "auto" : "smooth" });
		const trigger = el.nextElementSibling?.classList.contains("ev-trigger") ? (el.nextElementSibling as HTMLElement) : null;
		show({ ...next.source, anchor: el, trigger, stop: next.id, focus });
	}

	function cite(ref: string) {
		const at = open?.at ?? null;
		close();
		oncite?.(ref, at);
	}

	// ── The margin's computed marks ─────────────────────────────────────────
	const zone = $derived(timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone);
	const dayEnd = $derived(dayStartIn(stepDay(date, 1), zone));

	let firsts = $state<DayFirstsApi | null>(null);
	$effect(() => {
		const day = date;
		firsts = null;
		if (!blocks.some((b) => b.kind === "paragraph")) return;
		getDayFirsts(day)
			.then((f) => {
				if (date === day) firsts = f;
			})
			// The "new" marks add to the margin; without them the page is
			// still whole, so a failed fetch leaves them off.
			.catch(() => {});
	});

	const marks = $derived.by(() => {
		const at = (iso: string) => clockMinutes(Date.parse(iso), zone, dayEnd);
		// People and named places before places with no name: a page can
		// show only a few, and "First visit in your record" alone says least.
		const news: FirstMark[] = [
			...(firsts?.people ?? []).map((p) => ({ at: at(p.at), title: null, line: `First message from ${p.name}`, veil: [p.name], rank: 0 })),
			...(firsts?.places ?? []).map((p) => ({
				at: at(p.at),
				title: p.name,
				line: "First visit in your record",
				veil: p.name ? [p.name] : [],
				rank: p.name ? 0 : 1,
			})),
		];
		return placeMarks(blocks, news);
	});

	// ── Notes ───────────────────────────────────────────────────────────────
	const placed = $derived(placeNotes(blocks, notes));
	const notesAt = (block: number) =>
		placed.filter((p) => p.at?.block === block).sort((a, b) => (a.at?.sentence ?? 0) - (b.at?.sentence ?? 0));
	const leadNotes = $derived(placed.filter((p) => !p.at));

	/** Where you're writing: a sentence, or the lead (null) for the whole day,
	 *  and where focus goes back to when you're done. */
	let writing = $state<{
		at: { block: number; sentence: number } | null;
		quote: string | null;
		returnTo: HTMLElement | null;
	} | null>(null);
	let draft = $state("");
	let saving = $state(false);
	let failed = $state(false);
	/** The note you just wrote, which draws itself once. */
	let drawn = $state<number | null>(null);

	/** Open the margin editor for the whole day, beside the lead. */
	export function writeAboutDay() {
		close();
		writing = { at: null, quote: null, returnTo: document.activeElement as HTMLElement | null };
		draft = "";
		failed = false;
		void focusEditor();
	}

	function writeBeside(o: Open) {
		const quote = o.at ? plainSentence(blocks[o.at.block]?.sentences[o.at.sentence]?.markdown ?? o.sentence) : null;
		// From the keyboard, focus comes back to the sentence's source control.
		const fromKeyboard = (document.activeElement as HTMLElement | null)?.matches(":focus-visible") ?? false;
		close();
		writing = { at: o.at, quote, returnTo: fromKeyboard ? o.trigger : null };
		draft = "";
		failed = false;
		void focusEditor();
	}

	function stopWriting() {
		const back = writing?.returnTo;
		writing = null;
		draft = "";
		back?.focus({ preventScroll: true });
	}

	async function focusEditor() {
		await tick();
		root?.querySelector<HTMLTextAreaElement>(".hand-editor textarea")?.focus({ preventScroll: true });
		layout();
	}

	async function keep() {
		const body = draft.trim();
		if (!body || !writing || !onwrite || saving) return;
		saving = true;
		failed = false;
		const anchor = writing.quote ? { quote: writing.quote, sentence: writing.at?.sentence } : null;
		try {
			const n = await onwrite(body, anchor);
			drawn = n.id;
			stopWriting();
		} catch {
			failed = true;
		} finally {
			saving = false;
		}
	}

	function onEditorKey(e: KeyboardEvent) {
		if (inComposition(e)) return;
		if (e.key === "Escape") {
			e.stopPropagation();
			stopWriting();
		} else if (e.key === "Enter" && !e.shiftKey) {
			e.preventDefault();
			void keep();
		}
	}

	const written = (iso: string) => new Date(iso).toLocaleDateString("en-US", { month: "short", day: "numeric" });
	const uid = $props.id();
	const hintId = `margin-hint-${uid}`;

	// ── Margin layout ───────────────────────────────────────────────────────
	// Top to bottom: a note sits level with its sentence, or below whatever in
	// the margin is above it, and its row grows to hold it, so a note never
	// runs into the next section's time or past the article. A bracket spans
	// its sentence's lines.
	let root: HTMLElement | null = $state(null);

	function layout() {
		if (!root || matchMedia("(max-width: 56rem)").matches) return;
		let floor = -Infinity;
		for (const row of root.querySelectorAll<HTMLElement>(".row")) {
			const side = row.querySelector<HTMLElement>(":scope > .margin");
			const text = row.querySelector<HTMLElement>(":scope > .text");
			if (!side || !text) continue;
			side.style.minHeight = "";
			if (!row.hasAttribute("data-block")) {
				// Time labels and the lead's notes sit where they are.
				for (const n of side.querySelectorAll<HTMLElement>(".note, :scope > *")) floor = Math.max(floor, n.getBoundingClientRect().bottom + 12);
				continue;
			}
			const sideTop = side.getBoundingClientRect().top;
			const textBox = text.getBoundingClientRect();
			const at = (el: HTMLElement) =>
				(text.querySelector<HTMLElement>(`[data-s="${el.dataset.at}"]`) ?? text).getBoundingClientRect();
			for (const b of text.querySelectorAll<HTMLElement>(".bracket")) {
				const r = at(b);
				b.style.top = `${r.top - textBox.top + 2}px`;
				b.style.height = `${Math.max(8, r.height - 4)}px`;
			}
			for (const n of side.querySelectorAll<HTMLElement>(":scope > .note")) floor = Math.max(floor, n.getBoundingClientRect().bottom + 12);
			const placedEls = [...side.querySelectorAll<HTMLElement>(":scope > .placed")]
				.map((el) => ({ el, top: at(el).top - 2 }))
				.sort((x, y) => x.top - y.top);
			let bottom = sideTop;
			for (const { el, top } of placedEls) {
				el.style.top = `${Math.max(top, floor) - sideTop}px`;
				const r = el.getBoundingClientRect();
				floor = r.bottom + 12;
				bottom = Math.max(bottom, r.bottom);
			}
			if (placedEls.length) side.style.minHeight = `${bottom - sideTop + 8}px`;
		}
	}

	$effect(() => {
		// Re-place whenever what's in the margin changes.
		void placed;
		void writing;
		void blocks;
		void marks;
		tick().then(() => requestAnimationFrame(layout));
	});

	$effect(() => {
		if (!root) return;
		let frame = 0;
		const ro = new ResizeObserver(() => {
			cancelAnimationFrame(frame);
			frame = requestAnimationFrame(() => {
				layout();
				reposition();
			});
		});
		ro.observe(root);
		document.fonts?.ready.then(layout);
		return () => {
			ro.disconnect();
			cancelAnimationFrame(frame);
		};
	});
</script>

{#snippet editor()}
	<div class="hand-editor" class:placed={!!writing?.at} data-at={writing?.at?.sentence ?? null}>
		<textarea
			aria-label={writing?.quote ? `Your note beside: ${writing.quote}` : "Your note about the day"}
			aria-describedby={hintId}
			placeholder="Write in the margin…"
			bind:value={draft}
			onkeydown={onEditorKey}
			onblur={() => {
				// Only the editor that lost focus, and only if it's still empty.
				const w = writing;
				setTimeout(() => {
					if (writing === w && !draft.trim() && !saving) writing = null;
				}, 150);
			}}
		></textarea>
		<span class="hint" id={hintId}>
			{#if failed}<span role="status">Your server couldn't keep that note. Press Enter to try again.</span>{:else}Enter keeps it.{/if}
			<button type="button" class="discard" onmousedown={(e) => e.preventDefault()} onclick={stopWriting}>Discard note</button>
		</span>
	</div>
{/snippet}

{#snippet abstractWords(a: { word: string; markdown: string })}{#each abstractSentences(a.markdown) as m, k (k)}{#if k > 0}{" "}{/if}<span data-sensitive={sensitiveSentence(m) ? "" : undefined}>{#if k === 0 && a.word}<strong class="lead-word">{a.word}</strong>{/if}<DayInline markdown={m} {person} /></span>{/each}{/snippet}

{#snippet whole(block: ArticleBlock, markdown: string)}
	{#if block.kind === "table"}
		<DayCard><Markdown content={markdown} refVariant="quiet" variant="article" /></DayCard>
	{:else}
		<!-- A heading, list or quote about a sensitive matter is hidden whole under the veil, as a sentence is. -->
		<div class="contents" data-sensitive={sensitiveSentence(markdown) ? "" : undefined}><Markdown content={markdown} refVariant="quiet" variant="article" /></div>
	{/if}
{/snippet}

<div class="day-body" bind:this={root} class:veiled-notes={veil.hiding}>
	<!-- Always there: its margin holds the notes about the whole day. -->
	<div class="row row-lead">
		<div class="text">
			{@render lead?.()}
			{#if abstract && runIn < 0}
				<div class="day-abstract" use:veiled={{ hiding: veil.hiding, phrases: abstract.phrases }}>
					<div class="markdown prose prose--article"><p class="abstract">{@render abstractWords(abstract)}</p></div>
				</div>
			{/if}
		</div>
		<aside class="margin" aria-label="Your notes on this day">
			{#each leadNotes as p (p.note.id)}
				<DayHand
					text={p.note.body}
					written={written(p.note.created_at)}
					lost={p.lost}
					drawing={drawn === p.note.id}
					removing={removing.includes(p.note.id)}
					failed={removeFailed.includes(p.note.id)}
					onremove={onremove ? () => onremove(p.note.id) : undefined}
					onundo={onundo ? () => onundo(p.note.id) : undefined}
				/>
			{/each}
			{#if writing && !writing.at}{@render editor()}{/if}
		</aside>
	</div>
	{#each blocks as block, i (i)}
		{@const cx = context(block)}
		{@const ev = blockEvidence(block)}
		{@const marked = veilMarks(block.markdown)}
		{@const here = notesAt(i)}
		{@const computed = marks.get(i) ?? []}
		<div
			class="row"
			class:row-heading={block.kind === "heading"}
			class:row-table={block.kind === "table"}
			class:row-drawn={block.kind === "figure"}
			class:row-figure={block.markdown.startsWith("![")}
			data-block={block.kind === "paragraph" ? i : null}
		>
			{#if block.kind === "figure" && block.fields}
				<!-- The figure veils its own words, as the card does. -->
				{@const fields = block.fields}
				<div class="text" data-stop={figureRefs(fields).length ? `${i}` : null}>
					<DayFigure {fields} {date} {timezone} oncite={(refs, anchor, focus) => citeFigure(i, refs, anchor, focus)} />
				</div>
			{:else}
				<div class="text" use:veiled={{ hiding: veil.hiding, phrases: abstract && runIn === i ? [...abstract.phrases, ...marked.phrases] : marked.phrases }}>
					{#if block.kind === "heading" && cx.length}<p class="when">{cx.map((n) => n.label).join(" · ")}</p>{/if}
					{#if block.kind === "paragraph"}
						<div class="markdown prose prose--article">
							<p class:abstract={runIn === i}>
								{#if abstract && runIn === i}{@render abstractWords(abstract)}{" "}{/if}{#each block.sentences as s, j (j)}{#if j > 0 && s.space}{" "}{/if}{#if s.evidence.length}<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions --><span
											class="s"
											data-s={j}
											data-stop="{i}.{j}"
											data-refs={refsOf(s.evidence)}
											data-sensitive={sensitiveSentence(s.markdown) ? "" : undefined}
											onclick={(e) => onClick(e, `${i}.${j}`)}
										><DayInline markdown={veilMarks(s.markdown).markdown} {person} /></span
									><button type="button" class="ev-trigger" data-for="evidence" aria-haspopup="dialog" aria-expanded="false" onclick={(e) => onTrigger(e, `${i}.${j}`)}>Source</button>{:else}<span data-s={j} data-sensitive={sensitiveSentence(s.markdown) ? "" : undefined}><DayInline markdown={veilMarks(s.markdown).markdown} {person} /></span>{/if}{/each}
							</p>
						</div>
						{#each here as p (p.note.id)}<span class="bracket" data-at={p.at?.sentence} class:drawing={drawn === p.note.id} aria-hidden="true"></span>{/each}
					{:else if ev.length}
						<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
						<div class="s s-block" data-stop={i} data-refs={refsOf(ev)} onclick={(e) => onClick(e, `${i}`)}>
							{@render whole(block, marked.markdown)}
						</div><button type="button" class="ev-trigger" data-for="evidence" aria-haspopup="dialog" aria-expanded="false" onclick={(e) => onTrigger(e, `${i}`)}>Source</button>
					{:else}
						{@render whole(block, marked.markdown)}
					{/if}
				</div>
			{/if}
			{#if (cx.length && block.kind !== "heading") || computed.length || here.length || writing?.at?.block === i}
				<aside class="margin" aria-label={here.length || writing?.at?.block === i ? "Your notes beside this passage" : "Beside this passage"}>
					{#if block.kind !== "heading"}{#each cx as n (n.label)}<span class="note">{n.label}</span>{/each}{/if}
					{#each computed as mark, k (k)}
						<span class="note mark first" use:veiled={{ hiding: veil.hiding, phrases: mark.veil }}
							><span class="new">new</span><span>{#if mark.title}<span class="what">{mark.title}</span><br />{/if}{mark.line}</span></span
						>
					{/each}
					{#each here as p (p.note.id)}
						<div class="placed" data-at={p.at?.sentence}>
							<DayHand
								text={p.note.body}
								written={written(p.note.created_at)}
								about={p.note.anchor?.quote ?? null}
								drawing={drawn === p.note.id}
								removing={removing.includes(p.note.id)}
								failed={removeFailed.includes(p.note.id)}
								onremove={onremove ? () => onremove(p.note.id) : undefined}
								onundo={onundo ? () => onundo(p.note.id) : undefined}
							/>
						</div>
					{/each}
					{#if writing?.at?.block === i}{@render editor()}{/if}
				</aside>
			{/if}
		</div>
	{/each}

	{#if open}
		<!-- One card for the page, so a step slides it to the next sentence.
		     ← and → reach `step` through the card. -->
		<RecordCard
			anchor={open.anchor}
			sources={open.evidence.map((n) => ({ ref: n.ref, label: n.label }))}
			sentence={open.sentence}
			label={open.label}
			mode={open.mode}
			place={open.place}
			{timezone}
			when="time"
			{position}
			focus={open.focus}
			openLabel="Open the record"
			onopen={cite}
			onnote={onwrite && open.at ? () => open && writeBeside(open) : undefined}
			onstep={step}
			onclose={close}
		/>
	{/if}
</div>

<style>
	/* The evidence card sits in here when it opens in the margin. */
	.day-body {
		position: relative;
		display: flex;
		flex-direction: column;
	}

	/* The text column, then the margin. The page (DayPage) sets the column's
	   width and centers it by where it starts. */
	.row {
		display: grid;
		grid-template-columns: minmax(0, var(--day-col, 40rem)) 11rem;
		column-gap: 2.25rem;
		align-items: start;
	}

	/* ── the Abstract: body size, its first letter a two-line drop cap and the
	   rest of its first word the one semibold on the page ── */
	.contents {
		display: contents;
	}

	.day-abstract {
		margin-bottom: 1.4rem;
	}

	.abstract {
		margin: 0;
	}

	/* No color of its own: the cap inherits from the element holding the
	   letter, so a veiled phrase's transparent ink hides it too. */
	.abstract::first-letter {
		-webkit-initial-letter: 2;
		initial-letter: 2;
		/* A cap sitting tight against the lines it spans reads as crowded;
		   this is a little more than a word space at body size. */
		margin-right: 0.35rem;
		font-family: var(--font-serif);
		font-weight: 400;
	}

	@supports not ((initial-letter: 2) or (-webkit-initial-letter: 2)) {
		.abstract::first-letter {
			float: left;
			font-size: 3.55em;
			line-height: 0.8;
			padding: 0.07em 0.35rem 0 0;
		}
	}

	/* The semibold cut is its own family (app.css), so no other bold serif
	   can reach it. A letter the cut lacks falls to the regular, never a
	   synthesized bold. */
	.lead-word {
		font-family: var(--font-serif-lead);
		font-weight: 600;
		font-synthesis-weight: none;
	}

	.text :global(.markdown > :first-child) {
		margin-top: 0;
	}

	/* Each block is a row of its own, so prose.css's gap between sibling
	   blocks never applies here and the rows carry it: one line of the
	   article's text. A heading, a drawn figure, a photo's caption and the
	   lead bring their own space. */
	.row:not(.row-heading, .row-drawn, .row-figure, .row-lead) + .row:not(.row-heading, .row-drawn) {
		margin-top: var(--md-article-size);
	}

	/* A section: the space above it, its times, then its heading. */
	.row-heading {
		margin-top: 3.25rem;
	}

	.row-lead + .row-heading {
		margin-top: 2rem;
	}

	.row-heading .text :global(h2) {
		margin: 0 0 0.75rem;
	}

	.when {
		margin: 0 0 0.25rem;
		font-family: var(--font-sans);
		font-size: 0.75rem;
		line-height: 1.35;
		letter-spacing: 0.03em;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}

	/* A table on the card: the card is its frame, so the table keeps only the
	   rules between its rows, and its header a rule in the ink. */
	.row-table .text :global(table) {
		border: none;
		border-radius: 0;
	}

	.row-table .text :global(:is(th, td)) {
		border-right: none;
		padding-left: 0;
	}

	.row-table .text :global(th) {
		background: none;
		border-bottom-color: var(--color-foreground);
	}

	/* A sentence with evidence carries no mark until it is touched: a faint
	   wash on hover (after a beat, so reading past it doesn't flicker), the
	   highlight while its card is open. */
	.s {
		cursor: pointer;
		border-radius: var(--radius-md);
		box-decoration-break: clone;
		-webkit-box-decoration-break: clone;
		transition: background-color 0.12s ease;
	}

	.s:hover {
		background-color: color-mix(in srgb, var(--color-highlight) 45%, transparent);
		transition-delay: 0.2s;
	}

	/* The keyboard's way to a sentence's source: out of sight until focused,
	   then a small tag after the sentence. */
	.ev-trigger {
		-webkit-user-select: none;
		user-select: none;
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
		border: 0;
		padding: 0;
	}

	.ev-trigger:focus-visible {
		position: static;
		width: auto;
		height: auto;
		overflow: visible;
		clip-path: none;
		margin-left: 0.25rem;
		padding: 0 0.375rem;
		border-radius: var(--radius-md);
		background: var(--color-highlight);
		font-family: var(--font-sans);
		font-size: 0.75rem;
		color: var(--color-foreground);
	}

	.s:global(.active) {
		background-color: var(--color-highlight);
		transition-delay: 0s;
	}

	.s-block {
		display: block;
		border-radius: var(--radius-md);
	}

	.s-block:hover {
		background-color: transparent;
	}

	.row-table .s-block :global(tr:hover td) {
		background-color: color-mix(in srgb, var(--color-primary) 5%, transparent);
	}

	.margin {
		display: flex;
		flex-direction: column;
		gap: 0.375rem;
		padding-top: 0.3rem;
		font-family: var(--font-sans);
		font-size: 0.75rem;
		line-height: 1.35;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}

	/* A photo with its caption on the line under it: the caption reads as one,
	   smaller and quieter than the prose around it. */
	.row-figure .text :global(img) {
		display: block;
		width: 100%;
		margin: 0.375rem 0 0.625rem;
		border-radius: var(--radius-md);
	}

	.row-figure .text :global(p) {
		font-size: 0.9375rem;
		line-height: 1.45;
		color: var(--color-foreground-muted);
		margin-bottom: 1.75rem;
	}

	.note {
		display: block;
	}

	/* What the record says beside the passage: a small "new" in the accent
	   before a first. */
	.mark {
		display: grid;
		grid-template-columns: 1.4rem 1fr;
		column-gap: 0.4rem;
		line-height: 1.4;
	}

	.mark .new {
		font-size: 0.625rem;
		letter-spacing: 0.04em;
		color: var(--color-primary);
		padding-top: 0.08rem;
	}

	.mark .what {
		color: var(--color-foreground-muted);
	}

	/* ── Your notes ── */
	.row-lead {
		margin-bottom: 0;
	}

	.row-lead .margin {
		gap: 1rem;
		padding-top: 0.5rem;
	}

	.row[data-block] .text {
		position: relative;
	}

	.row[data-block] .margin {
		position: relative;
		align-self: stretch;
	}

	/* Level with its sentence; the layout pass sets `top`. */
	.row[data-block] .placed {
		position: absolute;
		left: 0;
		right: 0;
	}

	/* A pen stroke down the right edge of the passage the note is about. */
	.bracket {
		position: absolute;
		left: calc(100% + 0.875rem);
		width: 8px;
		border: 1.5px solid var(--color-foreground-muted);
		border-left: 0;
		border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
		opacity: 0.75;
		transform: rotate(0.6deg);
		transform-origin: top;
		pointer-events: none;
	}

	.bracket.drawing {
		animation: bracket-draw 0.45s ease-out both;
	}

	@keyframes bracket-draw {
		from {
			clip-path: inset(0 0 100% 0);
		}
		to {
			clip-path: inset(0 0 0 0);
		}
	}

	.hand-editor {
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
	}

	.hand-editor textarea {
		width: 100%;
		min-height: 4.5rem;
		resize: none;
		border: 0;
		border-bottom: 1px dashed var(--color-border-strong);
		outline: 0;
		background: transparent;
		padding: 0 0 0.25rem;
		font-family: var(--font-hand);
		font-size: 1.125rem;
		line-height: 1.3;
		color: var(--color-foreground-muted);
	}

	.hand-editor textarea::placeholder {
		font-family: var(--font-sans);
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle);
	}

	.hint {
		display: flex;
		flex-wrap: wrap;
		gap: 0.25rem 0.75rem;
		font-size: 0.75rem;
		line-height: 1.35;
		color: var(--color-foreground-subtle);
	}

	.discard {
		font: inherit;
		color: inherit;
		background: none;
		border: none;
		padding: 0;
		cursor: pointer;
		text-decoration: underline;
		text-underline-offset: 2px;
	}

	/* With the veil on, your handwriting is as private as the names. */
	.veiled-notes .margin :global(.hand .words),
	.veiled-notes .margin :global(.hand .about) {
		filter: blur(4px);
		user-select: none;
	}

	/* The story stays centered in the page (DayPage's `day` container). Its
	   margin hangs to the right of the column only where the room either side
	   of the column holds it (2.25rem gap and 11rem margin): a 38.75rem
	   column needs 65.25rem, a 46rem one 72.5rem. Narrower, the margin drops
	   under its block, as on a phone, and the card opens as a popover. */
	@container day (max-width: 65.25rem) {
		.row {
			/* The column alone, still no wider than it reads. */
			grid-template-columns: minmax(0, var(--day-col, 40rem));
		}

		/* Under the passage, in reading order, with no bracket to point. */
		.row[data-block] .placed {
			position: static;
			margin: 0 0 0.75rem 1rem;
		}

		.bracket {
			display: none;
		}

		/* Under its passage. The gap to the next block is that row's. */
		.margin {
			padding-top: 0;
			margin: 0.25rem 0 0;
		}
	}

	@container day (max-width: 72.5rem) {
		:global(.day-full-col) .row {
			/* The column alone, still no wider than it reads. */
			grid-template-columns: minmax(0, var(--day-col, 40rem));
		}

		/* Under the passage, in reading order, with no bracket to point. */
		:global(.day-full-col) .row[data-block] .placed {
			position: static;
			margin: 0 0 0.75rem 1rem;
		}

		:global(.day-full-col) .bracket {
			display: none;
		}

		/* Under its passage. The gap to the next block is that row's. */
		:global(.day-full-col) .margin {
			padding-top: 0;
			margin: 0.25rem 0 0;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.s {
			transition: none;
		}

		.bracket.drawing {
			animation: none;
		}
	}
</style>
