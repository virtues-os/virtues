<!--
	The bar along the top of Setup's sheet: back and forward, then the path
	"Setup / <this step>". "Setup" opens the list of every step, each with
	what was chosen there, so the steps already done stay readable without a
	sidebar. Earlier steps, and later ones that can already be entered, are
	buttons; the current one is marked; the rest are quiet text. Which steps
	can be entered is `setup.steps` (setup.svelte.ts).

	The list is a plain list of buttons in a popover, tabbed through like any
	other buttons. It claims no menu role, since it moves no focus by arrow
	keys. The bar draws as the app's page bar (tabs/ActionToolbar.svelte):
	28px controls, a 13px path, the current segment in ink.
-->
<script lang="ts">
	import Popover from "$lib/floating/primitives/Popover.svelte";
	import { START_WITH } from "$lib/settings/startWith";
	import { setup, type SetupStep, type SetupStepId } from "./setup.svelte";

	let {
		steps,
		current,
		ongo,
	}: {
		steps: SetupStep[];
		/** The step on screen. */
		current: SetupStepId;
		ongo: (id: SetupStepId) => void;
	} = $props();

	let open = $state(false);

	const at = $derived(steps.findIndex((s) => s.id === current));
	const here = $derived(steps[at] ?? null);
	const prev = $derived(at > 0 ? steps[at - 1] : null);
	const next = $derived(at >= 0 && at < steps.length - 1 && steps[at + 1].reachable ? steps[at + 1] : null);

	/** What a step's row says under its name: the answer given there, in the
	 *  person's words where Setup has them, else what happened. Only steps
	 *  behind this one have said anything yet. */
	function said(s: SetupStep, i: number): string {
		if (i >= at) return "";
		if (s.status === "skipped") return "Not now";
		if (s.status !== "done") return "";
		switch (s.id) {
			case "welcome":
				return START_WITH.find((c) => c.id === setup.startWith)?.title ?? "";
			case "names": {
				const p = setup.profile;
				return [p?.preferred_name || p?.full_name, p?.home_city].filter(Boolean).join(", ");
			}
			case "server":
			case "phone":
				return "Paired";
			case "chats":
				// Done with no chats on the server means this device left by
				// Continue, which Chats offers only once something is in or an
				// export was asked for. So with none in, one was asked for.
				return setup.chats.length ? "Imported" : setup.continued("chats") ? "Export requested" : "";
			case "more":
				// Skip and Continue both settle Connections on the server, so
				// only this device knows which it was.
				return setup.continued("more") ? "Connected" : setup.passed("more") ? "Not now" : "";
			default:
				return "Connected";
		}
	}

	function goTo(id: SetupStepId, close: () => void) {
		close();
		ongo(id);
	}
</script>

<div class="setup-bar">
	<div class="setup-bar-nav">
		<button
			type="button"
			class="setup-bar-act"
			aria-label={prev ? `Back to ${prev.label}` : "Back"}
			disabled={!prev}
			onclick={() => prev && ongo(prev.id)}
		>
			<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M19.5 12h-15m5.625 6L4.5 12l5.625-6" /></svg>
		</button>
		<button
			type="button"
			class="setup-bar-act"
			aria-label={next ? `Forward to ${next.label}` : "Forward"}
			disabled={!next}
			onclick={() => next && ongo(next.id)}
		>
			<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 12h15m-5.625 6l5.625-6l-5.625-6" /></svg>
		</button>
	</div>

	<nav class="setup-bar-path" aria-label="Where this page is">
		<svg class="setup-bar-mark" aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="6" r="2.2" /><circle cx="5.5" cy="17.5" r="2.2" /><circle cx="18.5" cy="17.5" r="2.2" /></svg>
		<Popover bind:open placement="bottom-start" offset={6}>
			{#snippet trigger({ open: isOpen, toggle })}
				<button type="button" class="setup-bar-crumb setup-bar-menu" aria-expanded={isOpen} aria-controls="setup-steps" onclick={toggle}>Setup</button>
			{/snippet}
			{#snippet children({ close })}
				<ol class="setup-steps" id="setup-steps" aria-label="Setup steps">
					{#each steps as s, i (s.id)}
						{@const words = said(s, i)}
						<li>
							{#if i === at}
								<span class="setup-step is-now" aria-current="step"><span>{s.label}</span></span>
							{:else if i < at || s.reachable}
								<button type="button" class="setup-step" onclick={() => goTo(s.id, close)}>
									<span>{s.label}</span>
									{#if words}<span class="setup-step-said">{words}</span>{/if}
								</button>
							{:else}
								<span class="setup-step is-later"><span>{s.label}</span></span>
							{/if}
						</li>
					{/each}
				</ol>
			{/snippet}
		</Popover>
		<span class="setup-bar-sep" aria-hidden="true">/</span>
		{#if here}<span class="setup-bar-crumb setup-bar-here" aria-current="page">{here.label}</span>{/if}
	</nav>
</div>
