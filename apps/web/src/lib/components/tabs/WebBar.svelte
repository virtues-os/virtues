<script lang="ts">
	/**
	 * WebBar: what a web page shows in its pane's row. In the main view that is
	 * the row under the window's header (WebPageView); beside it, the side
	 * toolbar's middle (ActionToolbar). Both rows are the pane row every item
	 * has, so a web page differs from a chat or a page only in what it says.
	 *
	 * The row says one thing at a time: a site's question, an offer to save
	 * a password you sent, or a message about a fill while it waits,
	 * else the find field while it is open, else Reload and the address. The
	 * row keeps its height for all three, so the page never moves.
	 */
	import Icon from '$lib/components/Icon.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import Button from '$lib/components/Button.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { addressFor, siteAddress, siteOf } from '$lib/utils/webAddress';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { pendingPrompt } from '$lib/stores/pendingPrompt.svelte';
	import { listWebHistory, webPage, type WebVisit } from '$lib/tauri/webPages';
	import { webKeep } from '$lib/stores/webKeep.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';

	let { id }: { id: string } = $props();

	const page = $derived(webPages.get(id));
	/** The question shown now; a second one waits for this one's answer. */
	const ask = $derived(webPages.prompts.find((p) => p.id === id));
	const finding = $derived(webPages.finding[id] !== undefined);
	/** The piece ⌘D just kept, while its row is open. */
	const kept = $derived(webKeep.kept[id]);
	const keptIn = $derived(projectStore.projects.find((p) => p.id === kept?.projectId)?.name ?? 'No project');
	let projectButton = $state<HTMLElement | null>(null);
	let extensionsButton = $state<HTMLElement | null>(null);

	/** Up to this many extensions show a button of their own; the rest share a menu. */
	const SHOWN_EXTENSIONS = 4;
	const extensions = $derived(webPages.extensions.list);
	const ownButtons = $derived(
		extensions.length <= SHOWN_EXTENSIONS ? extensions : extensions.slice(0, SHOWN_EXTENSIONS - 1)
	);
	const inMenu = $derived(extensions.slice(ownButtons.length));

	/** Press an extension's button; its popup points at `el`. */
	function press(ext: string, el: Element | null) {
		const r = el?.getBoundingClientRect();
		if (r) void webPage({ cmd: 'extension_press', ext, x: r.left, y: r.top, w: r.width, h: r.height });
	}

	/** The extensions past the ones with a button, as a menu. */
	function showExtensions() {
		const r = extensionsButton?.getBoundingClientRect();
		if (!r) return;
		contextMenu.show(
			{ x: r.right, y: r.bottom + 4 },
			inMenu.map((x) => ({
				id: `ext-${x.id}`,
				label: x.badge ? `${x.name} (${x.badge})` : x.name,
				action: () => press(x.id, extensionsButton),
			}))
		);
	}

	/** The extension a Chrome Web Store page is about, when it is not added yet. */
	const storeExtension = $derived.by(() => {
		const url = page?.url;
		if (!url || webPages.extensions.unavailable) return null;
		let u: URL;
		try {
			u = new URL(url);
		} catch {
			return null;
		}
		if (u.hostname !== 'chromewebstore.google.com' || !u.pathname.startsWith('/detail/')) return null;
		const id = u.pathname.split('/').find((p) => /^[a-p]{32}$/.test(p));
		return id && !extensions.some((x) => x.id === id) ? id : null;
	});

	function pickProject() {
		const r = projectButton?.getBoundingClientRect();
		if (!r) return;
		contextMenu.show({ x: r.left, y: r.bottom + 4 }, [
			...projectStore.projects.map((p) => ({
				id: `keep-${p.id}`,
				label: p.name,
				action: () => void webKeep.move(id, p.id),
			})),
			{ id: 'keep-none', label: 'No project', action: () => void webKeep.move(id, null) },
		]);
	}

	let addressField = $state<HTMLInputElement | null>(null);
	let findField = $state<HTMLInputElement | null>(null);
	let address = $state('');
	let editing = $state(false);

	const PROMPT_WORDS: Record<string, string> = {
		camera: 'use your camera',
		microphone: 'use your microphone',
		'camera and microphone': 'use your camera and microphone',
	};

	// The address shows the page's site until you click into it.
	$effect(() => {
		if (!editing) address = page?.url ?? '';
	});

	// ⌘L, ⌘F and a new page put the cursor here.
	$effect(() => {
		const want = webPages.cursor;
		if (!want || want.id !== id) return;
		requestAnimationFrame(() => {
			if (want.field === 'address') addressField?.focus();
			else findField?.select();
		});
	});

	// Pages from your history that match what you type in the address, under
	// it. The page is frozen while the list is over it (WebPageView, .menu-glass).
	let suggestions = $state<WebVisit[]>([]);
	let picked = $state(-1);
	let box = $state({ left: 0, top: 0, width: 0 });
	let suggestTimer: ReturnType<typeof setTimeout> | undefined;

	function suggest(text: string) {
		clearTimeout(suggestTimer);
		const q = text.trim();
		if (!q || !page?.url) {
			suggestions = [];
			return;
		}
		suggestTimer = setTimeout(async () => {
			let found: WebVisit[];
			try {
				found = await listWebHistory(q, 7);
			} catch {
				return;
			}
			if (!editing || address.trim() !== q) return;
			suggestions = found.filter((v) => v.url !== page?.url).slice(0, 6);
			picked = -1;
			const r = addressField?.getBoundingClientRect();
			if (r) box = { left: r.left, top: r.bottom + 4, width: r.width };
		}, 80);
	}

	function closeSuggestions() {
		clearTimeout(suggestTimer);
		suggestions = [];
		picked = -1;
	}

	/**
	 * The new tab page: a new web page's box takes a question as well as an
	 * address. Words that are not an address start a chat in this view, in
	 * place of the empty page.
	 */
	function askHere(text: string) {
		pendingPrompt.set(text.trim());
		pendingPrompt.setProject(null);
		windowShellStore.open('/', { label: 'New chat', surface: 'main' });
		webPages.close(id);
	}

	function go(text: string) {
		if (page && !page.url && !siteAddress(text) && !/^about:/i.test(text.trim())) {
			askHere(text);
			return;
		}
		const url = addressFor(text);
		if (!url || !page) return;
		webPages.go(id, url);
		closeSuggestions();
		editing = false;
		addressField?.blur();
	}

	function nav(cmd: 'reload' | 'stop') {
		if (page?.url) void webPage({ cmd, id });
	}
</script>

{#if ask?.kind === 'notice'}
	<div class="web-bar ask" role="status">
		<span class="say">{ask.message}</span>
		<TextAction onclick={() => webPages.answer(ask.rid, false)}>OK</TextAction>
	</div>
{:else if ask?.kind === 'save' || ask?.kind === 'update'}
	<div class="web-bar ask" role="alertdialog" aria-label="Save password">
		<span class="say">
			{ask.kind === 'update' ? 'Update your saved password' : 'Save your password'}
			{ask.username ? `for ${ask.username} on ${ask.site}` : `for ${ask.site}`}?
		</span>
		<Button variant="secondary" onclick={() => webPages.answer(ask.rid, false)}>Not now</Button>
		<Button onclick={() => webPages.answer(ask.rid, true)}>{ask.kind === 'update' ? 'Update' : 'Save'}</Button>
	</div>
{:else if ask}
	<div class="web-bar ask" role="alertdialog" aria-label="Permission">
		<span class="say">{ask.site} wants to {PROMPT_WORDS[ask.kind] ?? `use your ${ask.kind}`}.</span>
		<Button variant="secondary" onclick={() => webPages.answer(ask.rid, false)}>Don't allow</Button>
		<Button onclick={() => webPages.answer(ask.rid, true)}>Allow</Button>
	</div>
{:else if kept}
	<div class="web-bar ask" role="group" aria-label="Kept">
		<span class="say kept-what">{kept.error ?? kept.what}</span>
		<input
			class="field why"
			value={kept.why}
			placeholder="Why you kept it"
			spellcheck="true"
			oninput={(e) => (kept.why = e.currentTarget.value)}
			onblur={() => void webKeep.saveWhy(id)}
			onkeydown={(e) => {
				if (e.key === 'Enter' || e.key === 'Escape') void webKeep.done(id);
			}}
		/>
		<span bind:this={projectButton}>
			<TextAction onclick={pickProject}>{keptIn}</TextAction>
		</span>
		<TextAction onclick={() => void webKeep.done(id)}>Done</TextAction>
	</div>
{:else if finding}
	<div class="web-bar" role="search">
		<input
			class="field"
			bind:this={findField}
			value={webPages.finding[id]}
			placeholder="Find on this page"
			spellcheck="false"
			oninput={(e) => {
				webPages.finding[id] = e.currentTarget.value;
				webPages.find(id);
			}}
			onkeydown={(e) => {
				if (e.key === 'Enter') webPages.find(id, e.shiftKey);
				else if (e.key === 'Escape') webPages.closeFind(id);
			}}
		/>
		{#if webPages.finding[id] && webPages.found[id] === false}
			<span class="muted">Not on this page</span>
		{/if}
		<IconButton size="nested" icon="mynaui:chevron-up" label="Previous" onclick={() => webPages.find(id, true)} disabled={!webPages.finding[id]} />
		<IconButton size="nested" icon="mynaui:chevron-down" label="Next" onclick={() => webPages.find(id)} disabled={!webPages.finding[id]} />
		<TextAction onclick={() => webPages.closeFind(id)}>Done</TextAction>
	</div>
{:else}
	<div class="web-bar">
		{#if page?.loading}
			<IconButton size="nested" icon="mynaui:x" label="Stop" onclick={() => nav('stop')} />
		{:else}
			<IconButton size="nested" icon="mynaui:refresh" label="Reload" onclick={() => nav('reload')} disabled={!page?.url} />
		{/if}
		<input
			class="field address"
			class:editing
			bind:this={addressField}
			value={editing ? address : page?.url ? siteOf(page.url) : ''}
			placeholder={page?.url ? 'Go to a site, or search' : 'Ask anything, or type a web address'}
			spellcheck="false"
			autocapitalize="off"
			oninput={(e) => {
				address = e.currentTarget.value;
				if (!page?.url) webPages.typed[id] = address;
				else suggest(address);
			}}
			onfocus={(e) => {
				editing = true;
				address = page?.url ?? '';
				const input = e.currentTarget;
				requestAnimationFrame(() => input.select());
			}}
			onblur={() => {
				editing = false;
				closeSuggestions();
			}}
			onkeydown={(e) => {
				if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && suggestions.length) {
					e.preventDefault();
					const n = suggestions.length;
					picked = e.key === 'ArrowDown' ? (picked + 1) % n : (picked - 1 + n) % n;
				} else if (e.key === 'Enter' && picked >= 0 && suggestions[picked]) go(suggestions[picked].url);
				else if (e.key === 'Enter' && address.trim()) go(address);
				else if (e.key === 'Escape' && suggestions.length) closeSuggestions();
				else if (e.key === 'Escape') {
					editing = false;
					e.currentTarget.blur();
					if (page?.url) void webPage({ cmd: 'focus', id });
				}
			}}
			disabled={!page}
		/>
		{#if storeExtension}
			<TextAction onclick={() => webPages.addExtension(storeExtension)}>Add to Virtues</TextAction>
		{/if}
		{#if webPages.extensions.on && extensions.length && page?.url}
			{#each ownButtons as x (x.id)}
				<button
					type="button"
					class="ext"
					aria-label={x.label || x.name}
					data-tip={x.label || x.name}
					onclick={(e) => press(x.id, e.currentTarget)}
				>
					{#if x.icon}<img src={x.icon} alt="" width="16" height="16" />{:else}<Icon icon="mynaui:puzzle" width="16" />{/if}
					{#if x.badge}<span class="badge">{x.badge}</span>{/if}
				</button>
			{/each}
			{#if inMenu.length}
				<span bind:this={extensionsButton}>
					<IconButton size="nested" icon="mynaui:puzzle" label="More extensions" onclick={showExtensions} />
				</span>
			{/if}
		{/if}
	</div>
	{#if editing && suggestions.length}
		<ul
			class="suggest menu-glass"
			role="listbox"
			aria-label="From your history"
			style:left="{box.left}px"
			style:top="{box.top}px"
			style:width="{box.width}px"
		>
			{#each suggestions as v, i (v.url)}
				<li role="option" aria-selected={i === picked}>
					<button
						type="button"
						class:picked={i === picked}
						onmousedown={(e) => e.preventDefault()}
						onclick={() => go(v.url)}
					>
						<span class="s-title">{v.title || siteOf(v.url)}</span>
						<span class="s-site">{siteOf(v.url)}</span>
					</button>
				</li>
			{/each}
		</ul>
	{/if}
{/if}

<style>
	.web-bar {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 4px;
		height: 100%;
		font-size: 13px;
		color: var(--color-foreground);
	}

	/* The address reads as the row's title, centered, until you click into
	   it; then it is a field. The find field is a field from the start. */
	.field {
		flex: 1;
		min-width: 0;
		height: 28px;
		padding: 0 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--surface-elevated, var(--surface));
		color: var(--color-foreground);
		font-size: 13px;
		text-overflow: ellipsis;
		outline: none;
	}

	/* An extension's button: its own icon, and its badge in the corner. */
	.ext {
		position: relative;
		display: inline-flex;
		flex: none;
		align-items: center;
		justify-content: center;
		width: 28px;
		height: 28px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		cursor: default;
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.ext:hover {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	.badge {
		position: absolute;
		right: 0;
		bottom: 1px;
		min-width: 14px;
		padding: 0 4px;
		border-radius: 999px;
		background: var(--color-foreground);
		color: var(--color-background);
		font-size: 11px;
		line-height: 14px;
		text-align: center;
	}

	.address {
		text-align: center;
		background: transparent;
		transition: background-color var(--motion-hover-in) var(--ease-premium);
	}

	.address:not(:disabled):hover,
	.address.editing {
		background: var(--surface-elevated, var(--surface));
	}

	.address.editing {
		text-align: left;
	}

	.say {
		flex: 1;
		min-width: 0;
		padding-left: 8px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	/* The kept row: what was kept takes a third, the why the rest. */
	.kept-what {
		flex: 0 1 auto;
		max-width: 34%;
	}

	.why {
		flex: 1;
	}

	/* History under the address while you type. */
	.suggest {
		position: fixed;
		z-index: var(--z-context-menu);
		margin: 0;
		padding: 4px;
		list-style: none;
		border-radius: var(--radius-lg);
	}

	.suggest button {
		display: flex;
		align-items: baseline;
		gap: 8px;
		width: 100%;
		padding: 6px 8px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground);
		font-size: 13px;
		text-align: left;
		cursor: default;
	}

	.suggest button:hover,
	.suggest button.picked {
		background: var(--hover-bg);
	}

	.s-title {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.s-site {
		flex: none;
		color: var(--color-foreground-muted);
	}

	.muted {
		flex: none;
		padding: 0 4px;
		color: var(--color-foreground-muted);
	}
</style>
