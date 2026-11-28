<script lang="ts">
	/**
	 * A task that repeats, on its page: its newest result, when it runs or
	 * what went wrong, the fix for that, and Options. Its earlier results are
	 * listed under it. Nothing to accept: opening it is all it asks. The
	 * page draws this only for a task that repeats.
	 */
	import type { Task } from '$lib/api/client';
	import { Button } from '$lib';
	import Markdown from '$lib/components/Markdown.svelte';
	import Folded from '$lib/components/Folded.svelte';
	import RefCard from '$lib/components/RefCard.svelte';
	import { pagesStore } from '$lib/stores/pages.svelte';
	import { isClosed } from '$lib/tasks/actions';
	import { appletOf } from '$lib/tasks/requests';
	import { describeTriggers } from '$lib/applets/palette';
	import { actionOf, problemOf } from '$lib/applets/standing';
	import { optionsOf } from '$lib/applets/kind';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { getAppletPages, runApplet, type AppletPage } from '$lib/api/client';
	import TextAction from '$lib/components/TextAction.svelte';
	import { whenInWords } from '$lib/utils/dateUtils';
	import { appletsStore } from '$lib/stores/applets.svelte';
	import { toast } from 'svelte-sonner';

	let { task }: { task: Task } = $props();

	// A task that repeats is run by its applet, which says when it runs and
	// whether its last run went wrong.
	const applet = $derived(appletOf(task));
	const trouble = $derived(applet ? problemOf(applet) : null);
	const fix = $derived(applet ? actionOf(applet) : null);
	let starting = $state(false);

	function openOptions() {
		if (applet) windowShellStore.openRouteBeside(optionsOf(applet), applet.name);
	}

	// The pages its earlier runs wrote, newest first. The newest result is
	// already shown above, so its page is left out of this list.
	const EARLIER = 6;
	let wrote = $state<AppletPage[]>([]);
	$effect(() => {
		const id = task.applet_id;
		// Read so that a new result reads the list again.
		void task.result_url;
		wrote = [];
		if (!id) return;
		let gone = false;
		getAppletPages(id)
			.then((pages) => {
				if (!gone) wrote = pages;
			})
			.catch(() => {
				// The result above still shows. Its earlier pages are in Pages.
			});
		return () => {
			gone = true;
		};
	});
	const earlier = $derived(wrote.filter((p) => `/page/${p.page_id}` !== task.result_url).slice(0, EARLIER));

	function openPage(id: string, title: string) {
		windowShellStore.openRouteBeside(`/page/${id}`, title);
	}

	async function actOnTrouble() {
		if (!applet || !fix) return;
		if (fix.kind === 'fix') {
			windowShellStore.openTabFromRoute(fix.href, { focusExisting: true });
			return;
		}
		starting = true;
		try {
			await runApplet(applet.id);
			await appletsStore.load();
		} catch (e) {
			toast.error("Your server didn't start it", { description: e instanceof Error ? e.message : undefined });
		} finally {
			starting = false;
		}
	}
	function resultLabel(url: string): string {
		const id = url.slice(url.lastIndexOf('/') + 1);
		return pagesStore.pages.find((p) => p.id === id)?.title || 'The page it made';
	}
</script>

{#if !isClosed(task)}
	<div class="task-actions">
		{#if task.result}
			<div class="result">
				<Folded><Markdown content={task.result} /></Folded>
				{#if task.result_url}
					<RefCard type={task.result_url.split('/')[1] ?? null} label={resultLabel(task.result_url)} url={task.result_url} />
				{/if}
			</div>
		{/if}
		<p class="state">
			{#if !applet}
				It repeats on its own.
			{:else if !applet.enabled}
				It is off. Turn it on in Options.
			{:else if trouble}
				{trouble}.
			{:else}
				{describeTriggers(applet)}.{#if !task.result}{' '}Its first result shows here.{/if}
			{/if}
		</p>
		<div class="buttons">
			{#if applet?.enabled && fix}
				<Button onclick={actOnTrouble} loading={starting}>{fix.label}</Button>
			{/if}
			{#if applet}
				<Button variant="secondary" onclick={openOptions}>Options</Button>
			{/if}
		</div>
		{#if earlier.length > 0}
			<div class="earlier">
				<h4 class="earlier-head">Earlier</h4>
				<ul role="list">
					{#each earlier as p (p.page_id)}
						<li>
							<TextAction onclick={() => openPage(p.page_id, p.title)}>{p.title}</TextAction>
							<span class="earlier-when">{whenInWords(p.written_at)}</span>
						</li>
					{/each}
				</ul>
			</div>
		{/if}
	</div>
{/if}

<style>
	.task-actions {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.result {
		font-size: var(--text-body);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.earlier-head {
		margin: 0 0 4px;
		font-size: var(--text-small);
		font-weight: 400;
		color: var(--color-foreground-subtle);
	}
	.earlier ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.earlier li {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 12px;
		padding: 4px 0;
		font-size: var(--text-label);
	}
	.earlier-when {
		flex-shrink: 0;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	.state {
		margin: 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.buttons {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
</style>
