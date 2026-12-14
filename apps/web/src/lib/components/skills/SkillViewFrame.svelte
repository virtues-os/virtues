<script lang="ts">
	import { mintViewToken } from '$lib/api/client';
	import { backendUrl } from '$lib/config/backend';
	import { parseRoute } from '$lib/tabs/registry';
	import { windowShellStore } from '$lib/stores/window-shell.svelte';
	import type { TabType } from '$lib/tabs/types';
	import { getTheme, isThemeDark } from '$lib/utils/theme';
	import { viewBuilds } from '$lib/skills/viewBuilds.svelte';
	import { tokenForgotten } from '$lib/skills/viewToken';
	import { copyText } from '$lib/utils/clipboard';
	import { openWebLink } from '$lib/utils/webLinks';

	/**
	 * The frame a skill's view runs in: its `view.html`, in a sandboxed
	 * iframe. sandbox="allow-scripts" (deliberately NO allow-same-origin)
	 * gives the document an opaque origin — no cookies, no storage, no
	 * parent access; its only data door is the token-scoped, read-only
	 * /api/view/query bridge injected via virtues.js.
	 */
	let {
		skillId,
		height = '420px',
		keepAlive = true,
		fill = false
	}: {
		skillId: string;
		height?: string;
		/** Whether to keep checking the view's token. A card's small preview doesn't. */
		keepAlive?: boolean;
		/** Fill the parent edge to edge with no frame, as home's background. */
		fill?: boolean;
	} = $props();

	let src = $state<string | null>(null);
	let err = $state<string | null>(null);
	let frame = $state<HTMLIFrameElement | null>(null);

	// The rooms `virtues.open(route)` may open. A view reads the record, so
	// anything that carries a URL out of the app would let it send what it
	// read somewhere: the in-app browser is left out (a website opens only
	// through `virtues.browse`, held to the skill's `links`), and the query
	// string is dropped so no route can prefill a chat.
	const OPENABLE: ReadonlySet<TabType> = new Set<TabType>([
		'chat',
		'page',
		'day',
		'year',
		'wiki',
		'person',
		'place',
		'org',
		'project',
		'bookmark',
		'bookmarks',
		'skills',
		'skill'
	]);

	// The websites the skill lists under `links`, from its view token: the
	// only places `virtues.browse(url)` may open. A server from before links
	// sends none, so a view there opens nothing.
	let links: string[] = [];
	let lastBrowse = 0;

	/** A host the list covers: the name itself or a subdomain of it (`egress::policy::website_allowed`). */
	function linked(host: string): boolean {
		const h = host.replace(/\.$/, '').toLowerCase();
		return links.some((l) => h === l || h.endsWith('.' + l));
	}

	// `virtues.browse` and `virtues.copy`, answered only while focus is inside
	// the frame, which is how the app knows you are using the view: a view
	// cannot open pages or fill the clipboard on its own.
	async function answer(data: { type: string; id?: unknown; url?: unknown; text?: unknown }) {
		const id = typeof data.id === 'number' ? data.id : null;
		const target = frame?.contentWindow;
		const reply = (ok: boolean) => target?.postMessage({ type: 'virtues:answer', id, ok }, '*');
		if (!frame || document.activeElement !== frame) return reply(false);
		if (data.type === 'virtues:copy') {
			if (typeof data.text !== 'string' || data.text.length > 40_000) return reply(false);
			try {
				await copyText(data.text);
				reply(true);
			} catch {
				reply(false);
			}
			return;
		}
		let url: URL | null = null;
		try {
			url = typeof data.url === 'string' ? new URL(data.url) : null;
		} catch {
			url = null;
		}
		if (!url || url.protocol !== 'https:' || !linked(url.hostname)) return reply(false);
		// One page a second, so a view cannot fill the window with tabs.
		if (Date.now() - lastBrowse < 1000) return reply(false);
		lastBrowse = Date.now();
		reply(true);
		void openWebLink(url.href);
	}

	function onMessage(e: MessageEvent) {
		if (!frame || e.source !== frame.contentWindow) return;
		const data = e.data as { type?: unknown; route?: unknown; id?: unknown; url?: unknown; text?: unknown } | null;
		if (data?.type === 'virtues:browse' || data?.type === 'virtues:copy') {
			void answer({ ...data, type: data.type });
			return;
		}
		if (data?.type !== 'virtues:open' || typeof data.route !== 'string') return;
		if (!data.route.startsWith('/') || data.route.startsWith('//')) return;
		const path = new URL(data.route, 'http://localhost').pathname;
		if (path === '/') {
			windowShellStore.newChat();
			return;
		}
		if (!OPENABLE.has(parseRoute(path).type)) return;
		windowShellStore.open(path, { focusExisting: true });
	}

	// A token lasts an hour on the server. The frame loads again with a new
	// one shortly before that, or every query in a view left open would start
	// failing with nothing on screen to say why.
	const RENEW_BEFORE_MS = 5 * 60 * 1000;
	// How long to wait before asking for a token again when the server didn't
	// answer, and how often to ask whether the token the view has still stands.
	const RETRY_AFTER_MS = 30_000;
	const CHECK_EVERY_MS = 60_000;
	let renewals = $state(0);
	// The token the frame was loaded with. Not drawn, so not reactive.
	let held: string | null = null;

	$effect(() => {
		const id = skillId;
		// Read so that a rebuild of this view, or a renewal, loads it again.
		void viewBuilds.counts[id];
		void renewals;
		err = null;
		let renew: ReturnType<typeof setTimeout> | undefined;
		let gone = false;
		void (async () => {
			try {
				// A server from API 29 also answers `links`.
				// TODO(2026-12-14): migrate `links` into mintViewToken's type in client.ts
				const minted: { token: string; expires_in_seconds: number; links?: string[] } =
					await mintViewToken(id);
				const { token, expires_in_seconds } = minted;
				if (gone) return;
				held = token;
				links = minted.links ?? [];
				renew = setTimeout(
					() => (renewals += 1),
					Math.max(60_000, expires_in_seconds * 1000 - RENEW_BEFORE_MS)
				);
				// The view's stylesheet knows only light and dark (skill_views.rs, VIRTUES_CSS).
				const theme = isThemeDark(getTheme()) ? 'dark' : 'light';
				// Absolute on mobile: an iframe src bypasses the fetch shim, so a
				// root-relative path would resolve against the bundled tauri://
				// origin and render an empty frame.
				// Behind a new chat the view is told so (`virtues.surface`), and may
				// drop its title and fill the window.
				src = backendUrl(
					`/view/${encodeURIComponent(id)}/?vt=${encodeURIComponent(token)}&theme=${theme}${fill ? '&surface=background' : ''}`
				);
			} catch (e) {
				if (gone) return;
				// A view that is already showing stays while the server is away,
				// and asks again. Only a view that never loaded says it couldn't.
				if (held) renew = setTimeout(() => (renewals += 1), RETRY_AFTER_MS);
				else err = e instanceof Error ? e.message : String(e);
			}
		})();
		return () => {
			gone = true;
			clearTimeout(renew);
		};
	});

	// The server keeps tokens in memory, so a restart forgets the one this
	// view has, well before the hour is up. While the window is showing, and
	// each time it comes back, the frame asks whether its token still stands
	// and loads again with a new one when the server has forgotten it.
	$effect(() => {
		if (!keepAlive) return;
		let asking = false;
		const check = async () => {
			const token = held;
			if (!token || asking || document.visibilityState !== 'visible') return;
			asking = true;
			const forgotten = await tokenForgotten(token);
			asking = false;
			// A renewal may have replaced the token while the server answered.
			if (forgotten && held === token) renewals += 1;
		};
		const timer = setInterval(check, CHECK_EVERY_MS);
		document.addEventListener('visibilitychange', check);
		window.addEventListener('online', check);
		return () => {
			clearInterval(timer);
			document.removeEventListener('visibilitychange', check);
			window.removeEventListener('online', check);
		};
	});
</script>

<svelte:window onmessage={onMessage} />

{#if err}
	{#if fill}
		<div class="view-error fill">Your server couldn't load the view behind your background: {err}. Choose a background in Settings › Appearance.</div>
	{:else}
		<div class="view-error">Your server couldn't load this view: {err}. Close it and open it again.</div>
	{/if}
{:else if src}
	<!-- A new frame for each address. Changing the address of a frame that
	     has loaded adds an entry to the browser's history, so Back would
	     reload the view with a token the server no longer knows. A frame's
	     first load adds none. -->
	{#key src}
		<iframe
			bind:this={frame}
			{src}
			sandbox="allow-scripts"
			title={fill ? 'Background skill view' : 'Skill view'}
			class="view-frame"
			class:fill
			style:height={fill ? undefined : height}
		></iframe>
	{/key}
{:else if !fill}
	<div class="view-loading">Loading…</div>
{/if}

<style>
	.view-frame {
		width: 100%;
		border: 1px solid var(--color-border, #e5e7eb);
		border-radius: var(--radius-lg);
		background: var(--color-surface, #fff);
	}
	.view-frame.fill {
		display: block;
		height: 100%;
		border: 0;
		border-radius: 0;
		background: transparent;
	}
	.view-error.fill {
		position: absolute;
		left: 16px;
		bottom: 16px;
		max-width: 28rem;
		padding: 0;
		border: 0;
	}
	.view-error,
	.view-loading {
		padding: 1rem;
		font-size: 0.8125rem;
		color: var(--color-foreground-subtle, #9ca3af);
		border: 1px dashed var(--color-border, #e5e7eb);
		border-radius: var(--radius-lg);
	}
</style>
