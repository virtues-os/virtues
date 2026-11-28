<!--
	Chats. Bring what the person has already talked through with other AI
	assistants, so theirs starts out knowing them.

	The page has two columns, stacked when the step is narrow:

	  - On the left, the sites as one framed list. A row opens to the steps
	    of its export. ChatGPT and Claude send an export by email, sometimes
	    days later. "Request export" opens the site's own export setting; the
	    row then says it was asked for, on this device. When the zip arrives
	    it is dropped anywhere on the page or chosen with "Choose a file".
	    A site with chats on the server says the span of months they cover.
	    Under the sites, on a computer, a second list holds Hermes Agent and
	    OpenClaw, which keep their chats on the computer (LocalAgentImport),
	    so a phone is not offered them.
	  - On the right, what came in: each assistant with chats on the server,
	    from `setup.chats`, and the span of months they cover, in words.
	    Before anything has come in it is not there.

	Gemini is left out until the importer has been checked against a real
	Google Takeout export: today a Takeout file would fail to import.

	Every import from a drop or the file button shows its progress and result
	in one line beside the ways on, and a failure or a refused drop in a
	second line under it. A screen reader hears each phase and the result,
	but not each upload percent. Several files go in one after another; the server
	reads one export at a time. The step is optional: Continue once anything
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
	import { importErrorLine } from "../importError";
	import { setup } from "../setup.svelte";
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

	/** The site row showing its export steps. */
	let open = $state<ExportSite | null>(null);

	// ── asked for, on this device ─────────────────────────────────────────
	/** When an export was asked for, per site. A per-device convenience:
	 *  losing it only shows "Request export" again. */
	const ASKED_KEY = "virtues-setup-export-asked";
	function readAsked(): Partial<Record<ExportSite, string>> {
		try {
			return JSON.parse(localStorage.getItem(ASKED_KEY) ?? "{}") ?? {};
		} catch {
			return {};
		}
	}
	let asked = $state<Partial<Record<ExportSite, string>>>(readAsked());

	async function requestExport(site: (typeof SITES)[number]) {
		asked = { ...asked, [site.id]: new Date().toISOString() };
		try {
			localStorage.setItem(ASKED_KEY, JSON.stringify(asked));
		} catch {
			/* the row forgets on the next visit; the export is still coming */
		}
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
		if (when) return `You asked for your export ${whenAsked(when)}.`;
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
			refused = "Your server reads one export at a time. Add this one when the current one finishes.";
			return;
		}
		result = null;
		error = null;
		refused = null;
		const said: string[] = [];
		try {
			for (const file of files) {
				said.push(await importFile("chat_import", file, { onPhase: (p) => (phase = p), signal: stop.signal }));
				await setup.refresh();
			}
			result = said.join(" ");
		} catch (e) {
			if (isAbort(e)) return;
			result = said.length ? said.join(" ") : null;
			error = importErrorLine(e, "export");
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
			return "That is a folder. Drop the conversations.json inside it, or the zip itself.";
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
			return phase.percent < 100 ? `Uploading your export, ${phase.percent}%` : "Upload finished. Starting the import…";
		}
		if (phase?.step === "reading") return "Reading your chats…";
		if (dragging) return "Drop it to bring it in.";
		if (result) return result;
		if (alertLine) return "";
		return onComputer
			? "Already have an export? Drop the zip anywhere on this page, or choose it here."
			: "Already have an export? Choose the zip here.";
	});

	/** What a screen reader hears: the import's phase as it changes, and its
	 *  result, never each upload percent. */
	const announced = $derived.by(() => {
		if (phase?.step === "uploading") return phase.percent < 100 ? "Uploading your export." : "Upload finished. Starting the import.";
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
>
	<div class="chats-room">
		<div class="chats">
			<div class="chats-lists">
				<Card list>
					{#each SITES as site, k (site.id)}
						{@const h = historyOf(site.id)}
						{@const isOpen = open === site.id}
						<div class="chats-site" style="--chats-d: {0.08 + k * 0.04}s">
							<button
								type="button"
								class="chats-head"
								aria-expanded={isOpen}
								aria-controls="chats-steps-{site.id}"
								onclick={() => (open = isOpen ? null : site.id)}
							>
								<span class="chats-words">
									<span class="chats-name">{site.name}</span>
									<span class="chats-sub">{siteLine(site, h)}</span>
								</span>
								<svg
									class="chats-chevron"
									class:is-open={isOpen}
									aria-hidden="true"
									width="16"
									height="16"
									viewBox="0 0 24 24"
									fill="none"
									stroke="currentColor"
									stroke-width="1.5"
									stroke-linecap="round"
									stroke-linejoin="round"><path d="M6 9l6 6 6-6"></path></svg
								>
							</button>
							{#if isOpen}
								<ol id="chats-steps-{site.id}" class="chats-steps">
									{#if h}
										<li><span class="chats-num"></span><span class="chats-step">A newer export adds only what is new.</span></li>
									{:else}
										<li>
											<span class="chats-num">1</span>
											<span class="chats-step">{site.path}</span>
											{#if !asked[site.id]}
												<Button variant="secondary" onclick={() => requestExport(site)}>Request export</Button>
											{/if}
										</li>
										<li>
											<span class="chats-num">2</span>
											<span class="chats-step">When the email comes, download the zip.</span>
										</li>
										<li>
											<span class="chats-num">3</span>
											<span class="chats-step"
												>{onComputer ? "Drop it on this page, or choose it below." : "Choose it below."}</span
											>
										</li>
									{/if}
								</ol>
							{/if}
						</div>
					{/each}
				</Card>

				{#if onComputer}
					<p class="chats-label">On this computer</p>
					<Card list>
						<LocalAgentImport
							kind="hermes"
							arrived={historyOf("hermes") ? spanLine(historyOf("hermes")!) : null}
							onimported={agentImported}
						/>
						<LocalAgentImport
							kind="openclaw"
							arrived={historyOf("openclaw") ? spanLine(historyOf("openclaw")!) : null}
							onimported={agentImported}
						/>
					</Card>
				{/if}
			</div>

			{#if came.length}
				<section class="came" aria-labelledby="chats-came">
					<p id="chats-came" class="chats-label came-label">What came in</p>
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
				aria-label="Export file"
				tabindex="-1"
				accept=".zip,application/zip,.json,application/json"
				multiple
				disabled={!!phase}
				onchange={onPick}
			/>
		</div>
		{#if anything}
			<Button onclick={() => moveOn("continued")}>Continue</Button>
		{:else}
			<TextAction quiet onclick={() => moveOn("skipped")}>Skip for now</TextAction>
		{/if}
	{/snippet}
</StepFrame>

<style>
	/* Two columns: the lists, then what came in. They stack when the step is
	   narrow. */
	.chats-room {
		container-type: inline-size;
	}
	.chats {
		display: grid;
		grid-template-columns: minmax(0, 480px) minmax(0, 500px);
		column-gap: 56px;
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
	.chats-site {
		animation: chats-rise 0.5s var(--ease-premium) var(--chats-d) backwards;
	}
	.chats-head {
		display: flex;
		align-items: center;
		gap: 16px;
		box-sizing: border-box;
		width: 100%;
		min-height: 44px;
		margin: 0;
		padding: 8px 16px;
		border: 0;
		background: transparent;
		color: var(--color-foreground);
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition: background-color 0.2s var(--ease-premium);
	}
	.chats-head:hover {
		background: var(--hover-bg);
		transition-duration: 0.08s;
	}
	.chats-head:active {
		background: var(--press-bg);
		transition-duration: 0.06s;
	}
	.chats-words {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.chats-name {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
	}
	.chats-sub {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
	}
	.chats-chevron {
		flex: none;
		color: var(--color-foreground-subtle);
		transition: transform 0.25s var(--ease-premium);
	}
	.chats-chevron.is-open {
		transform: rotate(180deg);
	}

	/* An open row's export steps. */
	.chats-steps {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin: 0;
		padding: 0 16px 12px;
		list-style: none;
	}
	.chats-steps li {
		display: flex;
		align-items: center;
		gap: 12px;
		animation: chats-rise 0.35s var(--ease-premium) backwards;
	}
	.chats-steps li + li {
		animation-delay: 0.05s;
	}
	.chats-steps li + li + li {
		animation-delay: 0.1s;
	}
	.chats-num {
		flex: none;
		align-self: flex-start;
		width: 12px;
		font-family: var(--font-serif);
		font-size: var(--text-body);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		font-variant-numeric: lining-nums tabular-nums;
	}
	.chats-step {
		flex: 1;
		align-self: flex-start;
		min-width: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}

	.chats-label {
		margin: 16px 0 8px;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}

	/* What came in: one line per assistant, unframed, since nothing in it is
	   pressable. */
	.came-label {
		margin-top: 0;
	}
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
	.chats-file {
		flex: 1 1 320px;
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
		.chats-site,
		.chats-steps li,
		.came-list li {
			animation: none;
		}
		.chats-head,
		.chats-chevron {
			transition: none;
		}
	}
</style>
