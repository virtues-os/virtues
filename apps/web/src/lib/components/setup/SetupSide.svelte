<!--
	Setup's sidebar: the steps from Server to meeting the assistant,
	standing flat on the desk beside the step's page, as the app's own
	sidebar does. Three groups, from `SIDE_GROUPS` (setup.svelte.ts): "Set
	up" (Server, Look, Your AI), "Bring in your life" (the devices, your
	accounts and your AI chats), and Meet the assistant alone under them,
	with no heading and the ∴ for its icon. A group holding the step on
	screen says how far along it is, as text ("2 of 4").

	A row shows the step's icon and name. A step behind you shows a check and
	what was said there at the right ("Dark", "Paired"), or "Not now" when it
	was skipped. Those, and later steps that can already be entered, are
	buttons. The step on screen is marked, and a later one that can't be
	entered yet is quiet text, never a link.

	The step on screen has one fill, which glides from the row you left to
	the row you arrived at (design.md, "A chosen thing is one fill that
	glides"), on the SNAPPY spring. The check of the step you just finished
	draws in, and what you said there fades up beside it. The sidebar stays
	mounted from step to step, so it knows which row you came from.

	`foot` is a quiet row at the bottom, for switching paths ("Connect to my
	server instead").
-->
<script lang="ts">
	import { tick } from "svelte";
	import Icon from "$lib/components/Icon.svelte";
	import { SNAPPY_STYLE } from "$lib/utils/springEasing";
	import { DEFAULT_THEMES, getThemeChoice, themeFor } from "$lib/utils/theme";
	import { gettingStarted } from "$lib/stores/gettingStarted.svelte";
	import { setup, SIDE_GROUPS, type SetupStep, type SetupStepId } from "./setup.svelte";

	let {
		steps,
		current,
		ongo,
		foot,
	}: {
		steps: SetupStep[];
		/** The step on screen. */
		current: SetupStepId;
		ongo: (id: SetupStepId) => void;
		foot?: { label: string; icon: string; onclick: () => void };
	} = $props();

	const ICONS: Partial<Record<SetupStepId, string>> = {
		server: "mynaui:servers",
		look: "mynaui:swatches",
		ai: "mynaui:sparkles",
		mac: "mynaui:desktop",
		phone: "mynaui:mobile",
		more: "mynaui:at",
		chats: "mynaui:chat-messages",
	};

	const byId = $derived(new Map(steps.map((s, i) => [s.id, { ...s, i }])));
	const at = $derived(steps.findIndex((s) => s.id === current));

	/** How the app looks, in the words Look offered. */
	function lookWords(): string {
		const choice = getThemeChoice();
		if (choice === "system" || choice === "day") return "Automatic";
		return themeFor(choice) === DEFAULT_THEMES.dark ? "Dark" : "Light";
	}

	/** What a step behind this one says at the right of its row. */
	function said(s: SetupStep): string {
		if (s.status === "skipped") return "Not now";
		if (s.status !== "done") return "";
		switch (s.id) {
			case "look":
				return lookWords();
			// Going on with nothing connected also settles the step.
			case "more":
				return (gettingStarted.step("connect_world")?.connected ?? 0) > 0 ? "Connected" : "Not now";
			case "server":
			case "phone":
				return "Paired";
			case "chats":
				return setup.chats.length ? "Imported" : "Requested";
			default:
				return "Connected";
		}
	}

	// ── The fill that marks the step on screen ─────────────────────────────
	let lists = $state<HTMLElement | null>(null);
	let fillY = $state(0);
	let fillH = $state(0);
	/** The fill is drawn, and has a place to glide from. */
	let placed = $state(false);
	/** The step you were on before this one, while its check draws in. */
	let just = $state<SetupStepId | null>(null);
	let last: SetupStepId | null = null;
	let justTimer: ReturnType<typeof setTimeout> | null = null;

	$effect(() => {
		const id = current;
		const node = lists;
		if (!node) return;
		void tick().then(() => {
			const row = node.querySelector<HTMLElement>(`[data-step="${id}"]`);
			if (!row) {
				placed = false;
				return;
			}
			fillY = row.offsetTop;
			fillH = row.offsetHeight;
			// The first placement draws where it lands; every later one glides.
			if (!placed) requestAnimationFrame(() => (placed = true));
		});
		if (last && last !== id) {
			const prev = byId.get(last);
			const here = byId.get(id);
			if (prev && here && prev.i < here.i) {
				just = last;
				if (justTimer) clearTimeout(justTimer);
				justTimer = setTimeout(() => (just = null), 900);
			}
		}
		last = id;
	});
</script>

<!-- A row's icon: a check once its step is done, else the step's own. Meet
     the assistant has the ∴, the mark the sidebar's title carries. -->
{#snippet glyph(id: SetupStepId, checked: boolean)}
	{#if checked}
		<Icon icon="mynaui:check" width="16" height="16" class="side-icon" />
	{:else if id === "names"}
		<svg class="side-icon" aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="6" r="2.2" /><circle cx="5.5" cy="17.5" r="2.2" /><circle cx="18.5" cy="17.5" r="2.2" /></svg>
	{:else}
		<Icon icon={ICONS[id] ?? "mynaui:dots"} width="16" height="16" class="side-icon" />
	{/if}
{/snippet}

<aside class="setup-side" aria-label="Setup steps" style={SNAPPY_STYLE}>
	<!-- The window's top row: the Mac app draws its window buttons here. -->
	<div class="side-top" data-tauri-drag-region></div>
	<div class="side-title" data-tauri-drag-region>
		<svg class="side-mark" aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="6" r="2.2" /><circle cx="5.5" cy="17.5" r="2.2" /><circle cx="18.5" cy="17.5" r="2.2" /></svg>
		<span>Setup</span>
	</div>

	<div class="side-lists" bind:this={lists}>
		<span class="side-fill" class:placed aria-hidden="true" style="transform: translateY({fillY}px); height: {fillH}px"></span>
		{#each SIDE_GROUPS as g (g.label)}
			{@const here = g.ids.indexOf(current)}
			<div class="side-group">
				{#if g.label}
					<div class="side-head">
						<span>{g.label}</span>
						{#if here >= 0 && g.ids.length > 1}<span>{here + 1} of {g.ids.length}</span>{/if}
					</div>
				{/if}
				<ol>
					{#each g.ids as id (id)}
						{@const s = byId.get(id)}
						{#if s}
							{@const isNow = id === current}
							{@const behind = s.i < at}
							{@const words = behind ? said(s) : ""}
							{@const checked = behind && s.status === "done"}
							<li data-step={id} class:just={just === id}>
								{#if isNow}
									<span class="side-row is-now" aria-current="step">
										{@render glyph(id, false)}
										<span class="side-label">{s.label}</span>
									</span>
								{:else if behind || s.reachable}
									<button type="button" class="side-row" class:is-later={!behind} onclick={() => ongo(id)}>
										{@render glyph(id, checked)}
										<span class="side-label">{s.label}</span>
										{#if words}<span class="side-val">{words}</span>{/if}
									</button>
								{:else}
									<span class="side-row is-later">
										{@render glyph(id, false)}
										<span class="side-label">{s.label}</span>
									</span>
								{/if}
							</li>
						{/if}
					{/each}
				</ol>
			</div>
		{/each}
	</div>

	{#if foot}
		<button type="button" class="side-row side-foot" onclick={foot.onclick}>
			<Icon icon={foot.icon} width="16" height="16" class="side-icon" />
			<span class="side-label">{foot.label}</span>
		</button>
	{/if}
</aside>

<style>
	.setup-side {
		position: absolute;
		top: 0;
		bottom: 0;
		left: 0;
		width: var(--setup-side-w);
		display: flex;
		flex-direction: column;
		box-sizing: border-box;
		padding: 0 8px var(--window-air);
		color: var(--sidebar-ink);
		font-size: var(--chrome-label-font-size);
		line-height: 20px;
		user-select: none;
		-webkit-user-select: none;
		animation: side-in var(--motion-layout) var(--ease-premium) backwards;
	}
	/* The window's top row, as tall as the page's header and the desk above
	   and below it. The Mac app's window buttons stand in it. */
	.side-top {
		flex: none;
		height: calc(var(--window-air) * 2 + var(--main-header-h, 48px));
	}
	.side-title {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 30px;
		padding: 0 8px;
		margin-bottom: 8px;
		font-family: var(--font-serif-ui);
		font-size: 17px;
		color: var(--color-foreground);
	}
	.side-mark {
		color: var(--color-foreground-muted);
	}
	.side-lists {
		position: relative;
		isolation: isolate;
	}
	.side-group + .side-group {
		margin-top: 16px;
	}
	.side-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		height: 28px;
		padding: 0 8px;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	ol {
		display: flex;
		flex-direction: column;
		gap: 0;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.side-row {
		display: flex;
		align-items: center;
		gap: var(--sidebar-interactive-gap);
		width: 100%;
		height: var(--sidebar-interactive-height);
		box-sizing: border-box;
		margin: 0;
		padding: 0 8px;
		border: 0;
		border-radius: var(--sidebar-interactive-radius);
		background: transparent;
		color: var(--color-foreground-muted);
		font: inherit;
		text-align: left;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}
	button.side-row {
		cursor: pointer;
	}
	button.side-row:hover {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in);
	}
	/* A row keeps its size under the press; its glyph sinks and springs back
	   (design.md, "Press and hover"). */
	button.side-row:active {
		background: var(--press-bg);
		transition-duration: var(--motion-press);
	}
	.side-row :global(.side-icon) {
		flex: none;
		transition: transform var(--motion-release) var(--ease-glass);
	}
	button.side-row:active :global(.side-icon) {
		transform: scale(var(--press-scale));
		transition: transform var(--motion-press) var(--ease-premium);
	}
	.side-row.is-now {
		color: var(--color-foreground);
	}
	.side-row.is-later {
		color: var(--color-foreground-subtle);
	}
	.side-label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
	}
	.side-val {
		flex: none;
		max-width: 104px;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	/* The one fill behind the step on screen. */
	.side-fill {
		position: absolute;
		top: 0;
		left: 0;
		right: 0;
		z-index: -1;
		border-radius: var(--sidebar-interactive-radius);
		background: var(--active-bg);
		opacity: 0;
		transition: opacity var(--motion-state) var(--ease-premium);
	}
	.side-fill.placed {
		opacity: 1;
		transition:
			opacity var(--motion-state) var(--ease-premium),
			transform var(--spring-ms) var(--spring),
			height var(--spring-ms) var(--spring);
	}
	/* The step just finished: its check draws in, left to right, and what
	   was said there fades up after it. */
	.just :global(.side-icon) {
		animation: side-check 360ms var(--ease-premium) 120ms backwards;
	}
	.just .side-val {
		animation: side-val 300ms var(--ease-premium) 260ms backwards;
	}
	/* A way to switch paths, quieter and smaller than the steps, as the
	   design has it, so its label fits the sidebar. */
	.side-foot {
		margin-top: auto;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	@keyframes side-check {
		from {
			clip-path: inset(0 100% 0 0);
		}
		to {
			clip-path: inset(0 0 0 0);
		}
	}
	@keyframes side-val {
		from {
			opacity: 0;
			transform: translateY(2px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	@keyframes side-in {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.side-fill.placed {
			transition: opacity var(--motion-state) var(--ease-premium);
		}
		.just :global(.side-icon) {
			animation: side-val 200ms var(--ease-premium) backwards;
		}
		.just .side-val {
			animation-name: side-in;
		}
	}
	@media (pointer: coarse) {
		.side-row {
			min-height: 44px;
		}
	}
	/* A phone or a narrow window has no room for it: the page's header names
	   the step instead (setup.css). */
	@media (max-width: 720px) {
		.setup-side {
			display: none;
		}
	}
</style>
