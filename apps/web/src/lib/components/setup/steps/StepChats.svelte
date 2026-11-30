<!--
	Chats. Bring what the person has already talked through with other AI
	assistants, so theirs starts out knowing them.

	The page has two columns, stacked when the step is narrow:

	  - On the left, one framed list of the assistants (ChatsRow). Each row
	    has the assistant's mark, its name, one line, and a chevron that
	    opens a line or two of detail. ChatGPT and Claude send an export by email, sometimes days
	    later, so their rows always show "Request export", which opens the
	    site's own export setting; the row then says when it was asked for,
	    on this device. On a computer, Hermes Agent and OpenClaw follow,
	    since they keep their chats on the computer (LocalAgentImport). A
	    phone is not offered them. A row whose chats are on the server says
	    the span of months they cover.
	  - On the right, what came in: each assistant with chats on the server,
	    from `setup.chats`, and the span of months they cover, in words.
	    Before anything has come in it is not there.

	Every file comes in one way: dropped anywhere on the page, or chosen with
	the one "Choose a file" beside the ways on. Both go to the server's chat
	import, which tells the file's kind from its content: the zip ChatGPT or
	Claude emails (or the conversations JSON inside it), Hermes Agent's
	state.db, OpenClaw's database or JSONL, or a zip of an agent's folder.

	Gemini is left out until the importer has been checked against a real
	Google Takeout export: today a Takeout file would fail to import.

	Every import from a drop or the file button shows its progress and result
	in one line beside the ways on, and a failure or a refused drop in a
	second line under it. A screen reader hears each phase and the result,
	but not each upload percent. Several files go in one after another; the server
	reads one file at a time. The step is optional: Continue once anything
	is in or asked for, Skip for now otherwise. Both record that this device
	moved past it (`setup.pass`), and Continue says so.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import { type ChatHistory } from "$lib/api/client";
	import { importFile, isAbort, type ImportPhase } from "$lib/imports";
	import { openExternal } from "$lib/tauri/bridge";
	import { isIOS, isPhoneBrowser } from "$lib/utils/platform";
	import Button from "$lib/components/Button.svelte";
	import Card from "$lib/components/Card.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import LocalAgentImport from "$lib/components/setup/LocalAgentImport.svelte";
	import { chatMark } from "$lib/sources/brands";
	import ChatsRow from "../ChatsRow.svelte";
	import { importErrorLine, type ImportKind } from "../importError";
	import { nextStepLine, setup } from "../setup.svelte";
	import StepFrame from "../StepFrame.svelte";

	let { onnext }: { onnext: () => void } = $props();

	/** A phone has nothing to drag a file from, so it is only offered the file
	 *  button, and no agent that keeps its chats on a computer. */
	const onComputer = !isIOS && !isPhoneBrowser;

	type ExportSite = "chatgpt" | "claude";
	const SITES: { id: ExportSite; name: string; url: string; wait: string; path: string }[] = [
		{
			id: "chatgpt",
			name: "ChatGPT",
			url: "https://chatgpt.com/#settings/DataControls",
			wait: "Your export arrives by email, sometimes days later.",
			path: "In ChatGPT, open Settings, then Data controls, then Export data.",
		},
		{
			id: "claude",
			name: "Claude",
			url: "https://claude.ai/settings/data-privacy-controls",
			wait: "Your export arrives by email.",
			path: "In Claude, open Settings, then Privacy, then Export data.",
		},
	];

	/** The assistants' names, in the order "what came in" lists them. The
	 *  server may also hold chats from a live sync (Grok). */
	const NAMES: Record<string, string> = {
		chatgpt: "ChatGPT",
		claude: "Claude",
		gemini: "Gemini",
		grok: "Grok",
		hermes: "Hermes Agent",
		openclaw: "OpenClaw",
	};
	const ORDER = Object.keys(NAMES);
	const nameOf = (provider: string) => NAMES[provider] ?? provider;
	const rankOf = (provider: string) => {
		const i = ORDER.indexOf(provider);
		return i < 0 ? ORDER.length : i;
	};

	// ── asked for, on this device ─────────────────────────────────────────
	/** When an export was asked for, per site, kept with the rest of what
	 *  this device remembers about Setup for this pairing. Losing it only
	 *  shows "Request export" again. */
	const asked = $derived(setup.exportsAsked as Partial<Record<ExportSite, string>>);

	async function requestExport(site: (typeof SITES)[number]) {
		setup.askedExport(site.id, new Date().toISOString());
		await openExternal(site.url);
	}

	function whenAsked(iso: string): string {
		const then = new Date(iso);
		const days = Math.round((startOfDay(new Date()) - startOfDay(then)) / 86_400_000);
		if (days <= 0) return "today";
		if (days === 1) return "yesterday";
		return `on ${then.toLocaleDateString("en-US", { month: "long", day: "numeric" })}`;
	}
	function startOfDay(d: Date): number {
		return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
	}

	// ── what has come in ──────────────────────────────────────────────────
	function historyOf(provider: string): ChatHistory | null {
		return setup.chats.find((h) => h.provider === provider && h.months.length > 0) ?? null;
	}

	function monthOf(ym: string, withYear: boolean): string {
		const [y, m] = ym.split("-").map(Number);
		return new Date(Date.UTC(y, m - 1, 1)).toLocaleDateString("en-US", {
			month: "long",
			year: withYear ? "numeric" : undefined,
			timeZone: "UTC",
		});
	}

	/** The months a history covers, in words: "November 2026", "March to
	 *  November 2026", or "March 2023 to November 2026". */
	function span(h: ChatHistory): string {
		const months = h.months.map((m) => m.month).sort();
		const first = months[0];
		const last = months[months.length - 1];
		if (first === last) return monthOf(first, true);
		const sameYear = first.slice(0, 4) === last.slice(0, 4);
		return `${monthOf(first, !sameYear)} to ${monthOf(last, true)}`;
	}

	/** "Your chats from March to November 2026 are in." */
	function spanLine(h: ChatHistory): string {
		return `Your chats from ${span(h)} are in.`;
	}

	function siteLine(site: (typeof SITES)[number], h: ChatHistory | null): string {
		if (h) return spanLine(h);
		const when = asked[site.id];
		if (when) return `You asked ${whenAsked(when)}. Your export arrives by email.`;
		return site.wait;
	}

	/** Each assistant with chats on the server, and the months they cover. */
	const came = $derived(
		setup.chats
			.filter((h) => h.months.length > 0)
			.sort((a, b) => rankOf(a.provider) - rankOf(b.provider))
			.map((h) => ({ provider: h.provider, line: `${nameOf(h.provider)}, ${span(h)}` })),
	);

	// ── importing ─────────────────────────────────────────────────────────
	/** What the file button lets the person pick. A phone has no agent
	 *  files, and its file picker may hide files it can't name a type for. */
	const ACCEPT = onComputer
		? ".zip,application/zip,.json,application/json,.db,.sqlite,.sqlite3,.jsonl,.zst"
		: ".zip,application/zip,.json,application/json";

	/** An agent's own file, by its name, so a failure is said for that kind
	 *  of file. Anything else is taken for an export. */
	const AGENT_FILE = /\.(db|sqlite3?|jsonl|zst)$/i;
	const kindOf = (file: File): ImportKind => (AGENT_FILE.test(file.name) ? "agent" : "export");

	let phase = $state<ImportPhase | null>(null);
	let result = $state<string | null>(null);
	/** The import failed. */
	let error = $state<string | null>(null);
	/** A drop that was not taken: a folder, or a second export while one is
	 *  going in. It goes when the next import starts or the running one ends. */
	let refused = $state<string | null>(null);
	let dragging = $state(false);
	let fileInput = $state<HTMLInputElement | null>(null);
	const stop = new AbortController();

	/** Bring in each file in turn: the server reads one export at a time. */
	async function bringIn(files: File[]) {
		if (phase) {
			refused = "Your server reads one file at a time. Add this one when the current one finishes.";
			return;
		}
		result = null;
		error = null;
		refused = null;
		const said: string[] = [];
		let current: File | null = null;
		try {
			for (const file of files) {
				current = file;
				said.push(await importFile("chat_import", file, { onPhase: (p) => (phase = p), signal: stop.signal }));
				await setup.refresh();
			}
			result = said.join(" ");
		} catch (e) {
			if (isAbort(e)) return;
			result = said.length ? said.join(" ") : null;
			error = importErrorLine(e, current ? kindOf(current) : "export");
		} finally {
			phase = null;
			refused = null;
		}
	}

	function onPick(e: Event) {
		const input = e.target as HTMLInputElement;
		const files = [...(input.files ?? [])];
		input.value = "";
		if (files.length) void bringIn(files);
	}

	/** The files in a drop, or a sentence saying why there are none to use.
	 *  Safari unzips downloads by default, so a dropped folder is likely. */
	function droppedFiles(data: DataTransfer): File[] | string {
		const items = [...data.items].filter((i) => i.kind === "file");
		if (items.some((i) => i.webkitGetAsEntry?.()?.isDirectory)) {
			return "That is a folder. Drop the zip itself, or the chat file inside the folder.";
		}
		return [...data.files];
	}

	onMount(() => {
		// The whole page takes a dropped export. `dragging` counts on the
		// window so moving between children doesn't flicker the line.
		let depth = 0;
		const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files");
		const enter = (e: DragEvent) => {
			if (!hasFiles(e)) return;
			depth++;
			dragging = true;
		};
		const leave = (e: DragEvent) => {
			if (!hasFiles(e)) return;
			depth = Math.max(0, depth - 1);
			if (!depth) dragging = false;
		};
		const over = (e: DragEvent) => {
			if (hasFiles(e)) e.preventDefault();
		};
		const drop = (e: DragEvent) => {
			if (!hasFiles(e)) return;
			e.preventDefault();
			depth = 0;
			dragging = false;
			if (!e.dataTransfer) return;
			const files = droppedFiles(e.dataTransfer);
			if (typeof files === "string") refused = files;
			else if (files.length) void bringIn(files);
		};
		window.addEventListener("dragenter", enter);
		window.addEventListener("dragleave", leave);
		window.addEventListener("dragover", over);
		window.addEventListener("drop", drop);
		return () => {
			stop.abort();
			window.removeEventListener("dragenter", enter);
			window.removeEventListener("dragleave", leave);
			window.removeEventListener("dragover", over);
			window.removeEventListener("drop", drop);
		};
	});

	/** A failure or a refused drop, said apart from the import's progress. */
	const alertLine = $derived(error ?? refused);

	/** The import's one line: its progress, its result, or how to start. */
	const statusLine = $derived.by(() => {
		if (phase?.step === "uploading") {
			return phase.percent < 100 ? `Uploading your file, ${phase.percent}%` : "Upload finished. Starting the import…";
		}
		if (phase?.step === "reading") return "Reading your chats…";
		if (dragging) return "Drop it to bring it in.";
		if (result) return result;
		if (alertLine) return "";
		return onComputer
			? "Choose or drop the zip from ChatGPT or Claude, or the chat file from Hermes Agent or OpenClaw."
			: "Choose the zip from ChatGPT or Claude.";
	});

	/** What a screen reader hears: the import's phase as it changes, and its
	 *  result, never each upload percent. */
	const announced = $derived.by(() => {
		if (phase?.step === "uploading") return phase.percent < 100 ? "Uploading your file." : "Upload finished. Starting the import.";
		if (phase?.step === "reading") return "Reading your chats.";
		return result ?? "";
	});

	// ── moving on ─────────────────────────────────────────────────────────
	const anything = $derived(setup.chats.length > 0 || Object.keys(asked).length > 0);

	function moveOn(how: "continued" | "skipped") {
		setup.pass("chats", how);
		onnext();
	}

	/** An agent's chats came in: read the server's history again, so its row,
	 *  what came in and the way on catch up. */
	function agentImported() {
		void setup.refresh();
	}
</script>

<StepFrame
	title="Import your AI chats"
	subtitle="Bring your history from other assistants, so yours starts with what you've already said."
	next={nextStepLine("chats")}
>
	<div class="chats-room">
		<div class="chats">
			<div class="chats-left">
			<Card list>
				{#each SITES as site, k (site.id)}
					{@const h = historyOf(site.id)}
					<ChatsRow
						id="chats-{site.id}"
						mark={chatMark(site.id)}
						name={site.name}
						line={siteLine(site, h)}
						delay={0.08 + k * 0.04}
					>
						{#snippet action()}
							<Button variant="secondary" onclick={() => requestExport(site)} label="Request export from {site.name}"
								>Request export</Button
							>
						{/snippet}
						{#snippet detail()}
							<p>{site.path} {h ? "A newer export adds only what is new." : "When the email comes, download the zip."}</p>
						{/snippet}
					</ChatsRow>
				{/each}
				{#if onComputer}
					<LocalAgentImport
						kind="hermes"
						delay={0.16}
						arrived={historyOf("hermes") ? spanLine(historyOf("hermes")!) : null}
						onimported={agentImported}
					/>
					<LocalAgentImport
						kind="openclaw"
						delay={0.2}
						arrived={historyOf("openclaw") ? spanLine(historyOf("openclaw")!) : null}
						onimported={agentImported}
					/>
				{/if}
			</Card>

			<div class="chats-file">
				<div class="chats-lines">
					<!-- Visible, and not live: the percent changes many times a second. -->
					<p>{statusLine}</p>
					<p role="status" class="chats-hidden">{announced}</p>
					{#if alertLine}<p role="alert" class="chats-alert">{alertLine}</p>{/if}
				</div>
				<Button variant="secondary" disabled={!!phase} onclick={() => fileInput?.click()}>Choose a file</Button>
				<input
					bind:this={fileInput}
					class="chats-hidden"
					type="file"
					aria-label="Chat file"
					tabindex="-1"
					accept={ACCEPT}
					multiple
					disabled={!!phase}
					onchange={onPick}
				/>
			</div>
			</div>

			{#if came.length}
				<section class="came" aria-labelledby="chats-came">
					<p id="chats-came" class="chats-label">What came in</p>
					<ul class="came-list">
						{#each came as c (c.provider)}
							<li>{c.line}</li>
						{/each}
					</ul>
				</section>
			{/if}
		</div>
	</div>

	{#snippet actions()}
		{#if anything}
			<Button onclick={() => moveOn("continued")}>Continue</Button>
		{:else}
			<TextAction quiet onclick={() => moveOn("skipped")}>Skip for now</TextAction>
		{/if}
	{/snippet}
</StepFrame>

<style>
	/* Two columns: the list, then what came in. They stack when the step is
	   narrow. The list is wide enough for a row's line beside its button. */
	.chats-room {
		container-type: inline-size;
	}
	.chats {
		display: grid;
		grid-template-columns: var(--setup-split);
		column-gap: var(--setup-split-gap);
		row-gap: 40px;
		align-items: start;
	}
	@container (max-width: 760px) {
		.chats {
			grid-template-columns: minmax(0, 1fr);
		}
	}

	/* The Card's rounded corners clip a row's hover. */
	.chats :global(.v-card) {
		overflow: hidden;
	}

	.chats-label {
		margin: 0 0 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}

	/* What came in: one line per assistant, unframed, since nothing in it is
	   pressable. */
	.came-list {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.came-list li {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		text-wrap: pretty;
		animation: chats-rise 0.45s var(--ease-premium) backwards;
	}

	/* Beside the ways on, at their left. When the row has no room it wraps
	   onto a line of its own above them. */
	/* Under the list: what to bring, and the button that takes it. */
	.chats-file {
		margin-top: 16px;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 16px;
	}
	.chats-lines {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.chats-lines p {
		margin: 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.chats-lines .chats-alert {
		color: var(--color-error);
	}
	.chats-hidden {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}

	@keyframes chats-rise {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.came-list li {
			animation: none;
		}
	}
</style>
