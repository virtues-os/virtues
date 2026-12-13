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
	 *
	 * The address shows the page's site, centered, until you click into it
	 * or press ⌘L. Then the site slides to the field's left end and the
	 * whole address appears around it, selected. The text you see is drawn
	 * by `.address-text` over the input, whose own text is clear, so the
	 * site can be in full ink and the rest of the address muted.
	 */
	import { tick } from 'svelte';
	import { glide } from '$lib/actions/glide';
	import { SNAPPY } from '$lib/utils/springEasing';
	import { reducedMotion } from '$lib/stores/motion.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import IconButton from '$lib/components/IconButton.svelte';
	import Button from '$lib/components/Button.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import WebProgress from './WebProgress.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { addressFor, addressParts, searchAddress, siteAddress, siteOf } from '$lib/utils/webAddress';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import { pendingPrompt } from '$lib/stores/pendingPrompt.svelte';
	import { listWebHistory, webPage, type WebVisit } from '$lib/tauri/webPages';
	import { webKeep } from '$lib/stores/webKeep.svelte';
	import { projectStore } from '$lib/stores/project.svelte';
	import { contextMenu } from '$lib/stores/contextMenu.svelte';

	/** `drag`: the row's empty parts move the window, as in the main header. */
	let { id, drag = false }: { id: string; drag?: boolean } = $props();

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
	/** The line of address text, the part of it the input scrolls, and its site. */
	let lineEl = $state<HTMLElement | null>(null);
	let scrollEl = $state<HTMLElement | null>(null);
	let hostEl = $state<HTMLElement | null>(null);
	let address = $state('');
	let editing = $state(false);
	/** Typed in since the field took the cursor, so the list under it shows. */
	let dirty = $state(false);
	/** What you typed, without a site filled in from your history after it. */
	let typed = $state('');
	/** Whether the last change typed a letter, so a site may be filled in after it. */
	let mayFill = false;
	/** The sites in your history, newest first, for filling in what you type. */
	let hosts: string[] = [];

	const loading = $derived(!!page?.loading);
	const copiedHere = $derived(webPages.copied === id && !editing);
	/** A failed load shows its address, which Try again opens. */
	const shownUrl = $derived(page?.error && page.errorUrl ? page.errorUrl : (page?.url ?? ''));
	const parts = $derived(
		editing ? addressParts(address) : { lead: '', host: shownUrl ? siteOf(shownUrl) : '', rest: '' }
	);

	const PROMPT_WORDS: Record<string, string> = {
		camera: 'use your camera',
		microphone: 'use your microphone',
		'camera and microphone': 'use your camera and microphone',
	};

	// The address shows the page's site until you click into it.
	$effect(() => {
		if (!editing) address = shownUrl;
	});

	// ⌘L, ⌘F and a new page put the cursor here.
	$effect(() => {
		const want = webPages.cursor;
		if (!want || want.id !== id) return;
		requestAnimationFrame(() => {
			if (want.field === 'address') {
				if (document.activeElement === addressField) addressField?.select();
				else addressField?.focus();
			} else findField?.select();
		});
	});

	// The text over the input follows the input's own scrolling.
	$effect(() => {
		if (!editing) return;
		const follow = () => syncScroll();
		document.addEventListener('selectionchange', follow);
		return () => document.removeEventListener('selectionchange', follow);
	});

	function syncScroll() {
		if (!scrollEl) return;
		scrollEl.style.transform = editing && addressField ? `translateX(${-addressField.scrollLeft}px)` : '';
	}

	/** Where the site's text starts now, mid-slide included. */
	function hostLeft(): number | undefined {
		return hostEl?.getBoundingClientRect().left;
	}

	/**
	 * Slide the site from where it was (`from`) to where it is now, on the
	 * controls' spring, while the rest of the address fades in around it.
	 * A new slide starts from wherever the last one had got to.
	 */
	function slide(from: number | undefined) {
		if (from === undefined || !lineEl) return;
		for (const a of lineEl.getAnimations({ subtree: true })) a.cancel();
		const to = hostLeft();
		if (to === undefined || Math.abs(from - to) < 1) return;
		if (reducedMotion()) {
			lineEl.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 150, easing: 'cubic-bezier(0.2, 0, 0, 1)' });
			return;
		}
		lineEl.animate([{ transform: `translateX(${from - to}px)` }, { transform: 'translateX(0)' }], {
			duration: SNAPPY.duration,
			easing: SNAPPY.easing,
		});
		for (const el of lineEl.querySelectorAll('.dim')) {
			el.animate([{ opacity: 0 }, { opacity: 1 }], {
				duration: 180,
				delay: 40,
				easing: 'cubic-bezier(0.2, 0, 0, 1)',
				fill: 'backwards',
			});
		}
	}

	async function enter(input: HTMLInputElement) {
		if (editing) return;
		const from = hostLeft();
		editing = true;
		dirty = false;
		typed = '';
		address = shownUrl;
		await tick();
		input.select();
		syncScroll();
		slide(from);
		void loadHosts();
	}

	async function leave() {
		if (!editing) return;
		const from = hostLeft();
		editing = false;
		dirty = false;
		closeSuggestions();
		await tick();
		syncScroll();
		slide(from);
	}

	async function loadHosts() {
		try {
			const visits = await listWebHistory('', 300);
			hosts = [...new Set(visits.map((v) => siteOf(v.url)).filter((h) => h.includes('.')))];
		} catch {
			hosts = [];
		}
	}

	/**
	 * Fill in the rest of a site from your history after what you typed, and
	 * select it, so the next letter replaces it and Return goes there.
	 */
	function fill(input: HTMLInputElement) {
		const t = input.value;
		if (!mayFill || !t || /[\s/]/.test(t) || input.selectionStart !== t.length) return;
		const bare = t.toLowerCase().replace(/^https?:\/\//, '').replace(/^www\./, '');
		const host = bare && hosts.find((h) => h.startsWith(bare) && h.length > bare.length);
		if (!host) return;
		const full = t + host.slice(bare.length);
		input.value = full;
		input.setSelectionRange(t.length, full.length);
		address = full;
		void tick().then(() => {
			if (input.value === full) input.setSelectionRange(t.length, full.length);
			syncScroll();
		});
	}

	// Pages from your history that match what you type in the address, under
	// it. The page is frozen while the list is over it (WebPageView, .menu-glass).
	let suggestions = $state<WebVisit[]>([]);
	let picked = $state(0);
	let box = $state({ left: 0, top: 0, width: 0 });
	let suggestTimer: ReturnType<typeof setTimeout> | undefined;

	interface Row {
		kind: 'go' | 'visit' | 'search';
		url: string;
		title: string;
		site: string;
	}

	/**
	 * The list under the address: first what Return does (the site you are
	 * typing, or a search for your words), then pages from your history, then
	 * a search for your words when the first row is a site.
	 */
	const rows = $derived.by((): Row[] => {
		if (!editing || !dirty || !page?.url) return [];
		const text = address.trim();
		const words = typed.trim() || text;
		if (!text) return [];
		const target = siteAddress(text) ?? (/^about:/i.test(text) ? text : null);
		const out: Row[] = [];
		if (target) out.push({ kind: 'go', url: target, title: text.replace(/^https?:\/\//i, ''), site: '' });
		else out.push({ kind: 'search', url: searchAddress(words), title: `Search for “${words}”`, site: '' });
		for (const v of suggestions) {
			if (out.length >= 7) break;
			if (v.url === target || v.url === page.url) continue;
			out.push({ kind: 'visit', url: v.url, title: v.title || siteOf(v.url), site: siteOf(v.url) });
		}
		if (target) out.push({ kind: 'search', url: searchAddress(words), title: `Search for “${words}”`, site: '' });
		return out;
	});

	const ROW_ICON: Record<Row['kind'], string> = {
		go: 'mynaui:globe',
		visit: 'mynaui:clock-circle',
		search: 'mynaui:search',
	};

	/** A row's words, split around the first place your typing appears in them. */
	function marked(text: string): { before: string; match: string; after: string } {
		const q = typed.trim().toLowerCase();
		const at = q ? text.toLowerCase().indexOf(q) : -1;
		if (at < 0) return { before: text, match: '', after: '' };
		return { before: text.slice(0, at), match: text.slice(at, at + q.length), after: text.slice(at + q.length) };
	}

	// The list sits under the field; it is placed when it opens.
	$effect(() => {
		if (!rows.length) return;
		const r = addressField?.parentElement?.getBoundingClientRect();
		if (r) box = { left: r.left, top: r.bottom + 4, width: r.width };
	});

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
				found = await listWebHistory(q, 8);
			} catch {
				return;
			}
			if (!editing || typed.trim() !== q) return;
			suggestions = found;
			// A site you have visited that was not in the first list.
			const fresh = found.map((v) => siteOf(v.url)).filter((h) => h.includes('.') && !hosts.includes(h));
			if (fresh.length) {
				hosts = [...fresh, ...hosts];
				if (addressField && addressField.value === typed) fill(addressField);
			}
		}, 80);
	}

	function closeSuggestions() {
		clearTimeout(suggestTimer);
		suggestions = [];
		picked = 0;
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
		addressField?.blur();
	}

	function nav() {
		if (!page?.url) return;
		if (page.error) webPages.retry(id);
		else void webPage({ cmd: loading ? 'stop' : 'reload', id });
	}

	function keydown(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
		const input = e.currentTarget;
		mayFill = false;
		if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && rows.length) {
			e.preventDefault();
			const n = rows.length;
			picked = e.key === 'ArrowDown' ? (picked + 1) % n : (picked - 1 + n) % n;
		} else if (e.key === 'Enter' && rows[picked]) {
			go(rows[picked].url);
		} else if (e.key === 'Enter' && address.trim()) {
			go(address);
		} else if (e.key === 'Escape' && dirty && page?.url) {
			// The first Escape puts the page's address back; the second leaves.
			dirty = false;
			typed = '';
			address = shownUrl;
			closeSuggestions();
			void tick().then(() => {
				input.select();
				syncScroll();
			});
		} else if (e.key === 'Escape') {
			input.blur();
			if (page?.url) void webPage({ cmd: 'focus', id });
		}
		requestAnimationFrame(syncScroll);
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
	<div class="web-bar" data-tauri-drag-region={drag || undefined}>
		<!-- Reload and Stop share one place, and cross-fade as a load starts and ends. -->
		<button
			type="button"
			class="nav"
			class:loading
			onclick={nav}
			disabled={!page?.url}
			aria-label={loading ? 'Stop' : 'Reload'}
			data-tip={loading ? 'Stop' : 'Reload'}
			data-tip-key={loading ? 'mod+.' : 'mod+r'}
		>
			<span class="nav-glyph reload" aria-hidden="true"><Icon icon="mynaui:refresh" width="15" /></span>
			<span class="nav-glyph stop" aria-hidden="true"><Icon icon="mynaui:x" width="15" /></span>
		</button>
		<div class="address" class:editing class:empty={!page?.url}>
			<input
				class="address-input"
				bind:this={addressField}
				value={editing ? address : shownUrl ? siteOf(shownUrl) : ''}
				placeholder={page?.url ? 'Go to a site, or search' : 'Ask anything, or type a web address'}
				spellcheck="false"
				autocapitalize="off"
				autocomplete="off"
				role="combobox"
				aria-expanded={rows.length > 0}
				aria-controls="web-suggest-{id}"
				aria-label="Address"
				onmousedown={(e) => {
					// The first click selects the whole address, as ⌘L does.
					if (editing) return;
					e.preventDefault();
					e.currentTarget.focus();
				}}
				oninput={(e) => {
					const input = e.currentTarget;
					const kind = e instanceof InputEvent ? e.inputType : '';
					mayFill = kind.startsWith('insert') && kind !== 'insertFromPaste';
					address = input.value;
					typed = input.value;
					dirty = true;
					picked = 0;
					fill(input);
					if (!page?.url) webPages.typed[id] = typed;
					else suggest(typed);
					requestAnimationFrame(syncScroll);
				}}
				onfocus={(e) => void enter(e.currentTarget)}
				onblur={() => void leave()}
				onkeydown={keydown}
				onkeyup={syncScroll}
				onselect={syncScroll}
				onscroll={syncScroll}
				onpointermove={(e) => e.buttons && syncScroll()}
				disabled={!page}
			/>
			<div class="address-text" aria-hidden="true">
				<span class="line" class:hidden={copiedHere} bind:this={lineEl}>
					<span class="scroll" bind:this={scrollEl}
						><span class="dim">{parts.lead}</span><span class="host" bind:this={hostEl}>{parts.host}</span><span
							class="dim">{parts.rest}</span
						></span
					>
				</span>
				{#if copiedHere}
					<span class="copied"><Icon icon="mynaui:check" width="14" />Link copied</span>
				{/if}
			</div>
			{#if page?.url && !editing && !copiedHere}
				<span class="key" aria-hidden="true">⌘L</span>
			{/if}
		</div>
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
	{#if rows.length}
		<ul
			id="web-suggest-{id}"
			class="suggest menu-glass"
			role="listbox"
			aria-label="Go to or search"
			style:left="{box.left}px"
			style:top="{box.top}px"
			style:width="{box.width}px"
			use:glide={{ rows: '.row', lit: '.row.picked' }}
		>
			{#each rows as row, i (row.kind + row.url)}
				{@const words = marked(row.title)}
				{#if row.kind === 'search' && i > 0}<li class="rule" role="presentation"></li>{/if}
				<li role="option" aria-selected={i === picked}>
					<button
						type="button"
						class="row"
						class:picked={i === picked}
						onmousedown={(e) => e.preventDefault()}
						onpointermove={() => (picked = i)}
						onclick={() => go(row.url)}
					>
						<Icon icon={ROW_ICON[row.kind]} width="14" />
						<span class="s-title">{words.before}<span class="m">{words.match}</span>{words.after}</span>
						{#if row.site}<span class="s-site">{row.site}</span>{/if}
						{#if i === picked}<span class="s-return" aria-hidden="true">↩</span>{/if}
					</button>
				</li>
			{/each}
		</ul>
	{/if}
{/if}

{#if page?.url}
	<!-- How far a load has come: a line along the bar's rule, which the
	     header places (ActionToolbar's .action-toolbar.web). -->
	<div class="progress-rail" aria-hidden="true"><WebProgress {id} /></div>
{/if}

<style>
	/* Positioned against the header, not the row: no box between them is. */
	.progress-rail {
		position: absolute;
		left: 0;
		right: 0;
		bottom: -1px;
		height: 2px;
		pointer-events: none;
	}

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

	/* Reload and Stop in one place: the one going shrinks to 80% as it fades,
	   the one coming grows back from there. */
	.nav {
		position: relative;
		flex: none;
		width: 28px;
		height: 28px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-muted);
		cursor: default;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	.nav:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-foreground);
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.nav:active:not(:disabled) {
		background: var(--press-bg);
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	.nav:disabled {
		opacity: 0.5;
	}

	.nav-glyph {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		transition:
			opacity var(--motion-state) var(--ease-premium),
			transform var(--motion-state) var(--ease-premium);
	}

	.nav .stop,
	.nav.loading .reload {
		opacity: 0;
		transform: scale(0.8);
	}

	.nav.loading .stop {
		opacity: 1;
		transform: none;
	}

	/* The address: the site, centered, until you click in. A fill comes up
	   under the pointer with ⌘L at its end; in the field it is a field. */
	/* At most 760px wide and centered in its room, so a wide header
	   keeps empty space either side to move the window by. */
	.address {
		position: relative;
		flex: 1;
		min-width: 0;
		max-width: 760px;
		margin-inline: auto;
		height: 28px;
		border-radius: var(--radius-md);
		transition: background-color var(--motion-hover-out) var(--ease-premium);
	}

	.address:hover:not(.empty) {
		background: var(--hover-bg);
		transition-duration: var(--motion-hover-in);
	}

	.address.editing,
	.address.editing:hover,
	.address.empty {
		background: var(--surface-elevated, var(--surface));
	}

	/* The input takes the clicks, the caret and the selection; its own text
	   is clear, and .address-text draws the words in the same place. */
	.address-input {
		position: absolute;
		inset: 0;
		width: 100%;
		padding: 0 8px;
		border: 0;
		/* design-ok: the field's own corner */
		border-radius: inherit;
		background: transparent;
		color: transparent;
		caret-color: var(--color-foreground);
		font: inherit;
		font-size: 13px;
		letter-spacing: normal;
		outline: none;
		cursor: text;
	}

	.address:not(.editing) .address-input {
		cursor: default;
	}

	.address-input::selection {
		background: color-mix(in srgb, var(--color-primary) 28%, transparent);
		color: transparent;
	}

	.address-input::placeholder {
		color: var(--color-foreground-muted);
	}

	.address-text {
		position: absolute;
		top: 0;
		bottom: 0;
		left: 8px;
		right: 8px;
		display: flex;
		align-items: center;
		justify-content: center;
		overflow: hidden;
		pointer-events: none;
		font-size: 13px;
		letter-spacing: normal;
		color: var(--color-foreground);
		white-space: pre;
	}

	.address.editing .address-text {
		justify-content: flex-start;
	}

	.line {
		display: block;
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.address.editing .line {
		max-width: none;
		overflow: visible;
	}

	.line.hidden {
		visibility: hidden;
	}

	.address.editing .scroll {
		display: inline-block;
	}

	.dim {
		color: var(--color-foreground-muted);
	}

	.address:not(.editing) .dim {
		display: none;
	}

	/* ⇧⌘C: the address says the link is copied, for a moment. */
	.copied {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		color: var(--color-foreground);
		animation: address-say var(--motion-enter) var(--ease-premium);
	}

	.copied :global(svg) {
		color: var(--color-foreground-muted);
	}

	@keyframes address-say {
		from {
			opacity: 0;
			transform: translateY(2px);
		}
	}

	.key {
		position: absolute;
		top: 0;
		bottom: 0;
		right: 10px;
		display: flex;
		align-items: center;
		font-size: 12px;
		letter-spacing: 0.02em;
		color: var(--color-foreground-subtle, var(--color-foreground-muted));
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}

	.address:hover .key {
		opacity: 1;
		transition-duration: var(--motion-hover-in);
	}

	@media (prefers-reduced-motion: reduce) {
		.nav-glyph {
			transition: opacity var(--motion-state) linear;
		}

		.nav .stop,
		.nav.loading .reload {
			transform: none;
		}

		.copied {
			animation: none;
		}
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

	/* One fill glides to the lit row (glide.css): the row Return opens. */
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		height: 32px;
		padding: 0 12px;
		border: 0;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--color-foreground-muted);
		font-size: 13px;
		text-align: left;
		cursor: default;
	}

	.row :global(svg) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	/* The letters you typed are in full ink. */
	.m {
		color: var(--color-foreground);
	}

	.rule {
		height: 1px;
		margin: 4px 6px;
		background: var(--color-border);
	}

	.s-return {
		flex: none;
		font-size: 12px;
		color: var(--color-foreground-subtle, var(--color-foreground-muted));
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
		font-size: 12px;
		color: var(--color-foreground-subtle, var(--color-foreground-muted));
	}

	.muted {
		flex: none;
		padding: 0 4px;
		color: var(--color-foreground-muted);
	}
</style>
