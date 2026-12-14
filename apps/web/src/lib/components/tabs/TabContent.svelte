<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";
	import { type Tab, routeToEntityId } from "$lib/tabs/types";
	import { tabRegistry, getComponent, getVirtuesComponent } from "$lib/tabs/registry";
	import { loadView, peekView, reloadForStaleChunk, type View, type ViewLoader } from "$lib/tabs/lazy";
	import { reloadApp } from "$lib/reload";
	import Button from "$lib/components/Button.svelte";
	import ActionToolbar from "./ActionToolbar.svelte";
	import PinBar from "./PinBar.svelte";
	import { pinBarShown } from "$lib/pins/pinView";
	import { provideTabId } from "$lib/stores/paneActions.svelte";
	import { providePageKind, kindOf, pageWidth } from "$lib/stores/pageWidth.svelte";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";

	let { tab, active }: { tab: Tab; active: boolean } = $props();

	provideTabId(() => tab.id);
	providePageKind({ tabId: () => tab.id, kind: () => kindOf(tab, isOne) });

	// A tab shows one thing ('/person/person_abc') or a list ('/wiki').
	// "/" is a new chat, which counts as one.
	const isOne = $derived(tab.route === '/' || !!routeToEntityId(tab.route));

	// A page that fits its content draws its own card, as wide as the
	// content, and the pane behind it lets the background through
	// (SplitContainer). The phone always fills.
	const fitWidth = $derived(mobileLayout.isMobile ? undefined : pageWidth.fitWidthFor(tab.id));
	// A page with a column always carries its own paper, the same as the
	// pane's beneath it. Switching to Fit then only clears the pane's, so
	// the page never shows the background through itself on the way.
	const column = $derived(!mobileLayout.isMobile && !!pageWidth.declaredFor(tab.id));

	// Which view this tab wants, as a loader (see $lib/tabs/lazy.ts). Handles
	// detail variants for entity namespaces.
	const loader = $derived.by((): ViewLoader => {
		const def = tabRegistry[tab.type];
		if (!def) {
			// Fallback to session if type not found
			return tabRegistry.chat.component;
		}

		// Handle virtues namespace specially - dispatch to correct component
		if (tab.type === 'virtues' && tab.virtuesPage) {
			return getVirtuesComponent(tab.virtuesPage);
		}

		// For all other types, use getComponent which handles list vs detail view
		return getComponent(tab.type, isOne);
	});

	// The resolved view. Eager views (chat, home) and any chunk that has
	// already arrived resolve synchronously, so a tab whose view is loaded
	// never renders an empty frame. A first-time view shows nothing for the
	// few milliseconds its chunk takes — a spinner for that would flash.
	let ViewComponent = $state<View | null>(null);
	// The chunk failed and an automatic reload was already spent: say so,
	// instead of the blank pane this used to leave.
	let loadFailed = $state(false);
	let attempt = $state(0);
	$effect(() => {
		const wanted = loader;
		void attempt;
		loadFailed = false;
		const ready = peekView(wanted);
		if (ready) {
			ViewComponent = ready;
			return;
		}
		ViewComponent = null;
		let cancelled = false;
		loadView(wanted).then(
			(view) => {
				if (!cancelled) ViewComponent = view;
			},
			(err) => {
				if (cancelled) return;
				console.warn("[TabContent] view failed to load", err);
				void reloadForStaleChunk().then((reloading) => {
					if (!reloading && !cancelled) loadFailed = true;
				});
			},
		);
		return () => {
			cancelled = true;
		};
	});
</script>

<!-- On the desktop every page has the action toolbar on top (ActionToolbar).
     The phone has no toolbar row. -->
<div
	class="tab-content"
	class:active
	class:column
	class:fit={!!fitWidth}
	inert={!active}
	style:--fit-width={fitWidth}
>
	{#if !mobileLayout.isMobile}
		<ActionToolbar {tab} />
		{#if pinBarShown(tab.id)}<PinBar {tab} />{/if}
	{/if}
	<div class="tab-body">
		{#if ViewComponent}
			<ViewComponent {tab} {active} />
		{:else if loadFailed}
			<div class="placeholder" role="alert">
				<Icon icon="mynaui:refresh" />
				<span class="title">This view didn't load</span>
				<span class="subtitle">Your server may have just updated. Reload the app to get its latest version.</span>
				<div class="actions">
					<Button variant="secondary" onclick={() => (attempt += 1)}>Try again</Button>
					<Button onclick={() => reloadApp()}>Reload the app</Button>
				</div>
			</div>
		{:else if !tabRegistry[tab.type]}
			<!-- Placeholder for unknown tab types -->
			<div class="placeholder">
				<Icon icon="mynaui:file" />
				<span class="title">Unknown View</span>
				<span class="subtitle">Tab type: {tab.type}</span>
			</div>
		{/if}
	</div>
</div>

<style>
	.tab-content {
		position: absolute;
		display: flex;
		inset: 0;
		margin-inline: auto;
		flex-direction: column;
		overflow: hidden;
		max-width: 100%;
		border-radius: calc(var(--radius-lg) - 1px);
		transition: max-width var(--motion-layout) var(--ease-premium);
	}

	/* Not the pane's tab: hidden with its layout kept, so showing it again
	   costs a paint, not a rebuild (SplitContainer's `.tab-slot[data-kept]`
	   says why). */
	.tab-content:not(.active) {
		visibility: hidden;
		content-visibility: hidden;
		pointer-events: none;
	}

	.tab-content.column {
		background-color: var(--color-page);
	}

	/* Fit: the page's paper, toolbar and all, centered in a pane that
	   shows the background (SplitContainer clears the pane's paper). When
	   less than 1.5rem of background would show either side, the page
	   fills the pane instead: the last term is 0 while there is room and
	   huge once there is not. */
	.tab-content.fit {
		max-width: calc(var(--fit-width) + max(0px, (3rem - (100% - var(--fit-width))) * 1000));
		border: 1px solid var(--card-edge);
	}

	@media (prefers-reduced-motion: reduce) {
		.tab-content {
			transition: none;
		}
	}

	/* Under the toolbar, the view gets the column layout and containment it
	   expects from the tab itself. */
	.tab-body {
		position: relative;
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
		overflow: hidden;
	}

	.placeholder {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 8px;
		height: 100%;
		color: var(--color-foreground-muted);
	}

	.placeholder :global(svg) {
		font-size: 48px;
		opacity: 0.4;
		margin-bottom: 8px;
	}

	.placeholder .title {
		font-size: 18px;
		font-weight: 400;
		color: var(--color-foreground);
	}

	.placeholder .subtitle {
		font-size: 14px;
		opacity: 0.7;
		max-width: 36ch;
		text-align: center;
	}

	.placeholder .actions {
		display: flex;
		gap: 8px;
		margin-top: 8px;
	}

</style>
