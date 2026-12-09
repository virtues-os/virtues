<script lang="ts">
	/**
	 * LiveBrowser — the browser on your server, as a live picture you can
	 * click and type into.
	 *
	 * The server streams its browser's page as H.264 over `/ws/browser/view`
	 * (virtues-core/src/chromium/view.rs). This decodes it with WebCodecs onto
	 * a canvas and sends pointer, wheel, key and pasted text back, in picture
	 * pixels, which are the page's own pixels. It connects only while `active`,
	 * so nothing is encoded while nobody watches.
	 *
	 * `onstatus('unavailable')` means this server cannot show its browser, and
	 * the caller falls back to the Mac's own pane.
	 */
	import { onDestroy } from 'svelte';
	import { getWsUrl } from '$lib/config/backend';
	import { ownerProof } from '$lib/api/client';

	type Status = 'connecting' | 'live' | 'unavailable' | 'error';

	let {
		active,
		onpage,
		onstatus,
		onhandoff
	}: {
		active: boolean;
		onpage?: (url: string, title: string) => void;
		onstatus?: (status: Status, message?: string) => void;
		/** The step the assistant handed you, or null once it is answered. */
		onhandoff?: (reason: string | null) => void;
	} = $props();

	const PATH = '/ws/browser/view';

	let canvas = $state<HTMLCanvasElement | null>(null);
	let status = $state<Status>('connecting');
	let message = $state('');

	let socket: WebSocket | null = null;
	let decoder: VideoDecoder | null = null;
	let needKey = true;
	let retry = 0;
	let retryTimer: ReturnType<typeof setTimeout> | null = null;
	let disposed = false;

	function setStatus(s: Status, text = '') {
		status = s;
		message = text;
		onstatus?.(s, text);
	}

	function send(msg: Record<string, unknown>) {
		if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(msg));
	}

	export function go(url: string) {
		send({ t: 'go', url });
	}
	export function back() {
		send({ t: 'back' });
	}
	export function forward() {
		send({ t: 'forward' });
	}
	export function reload() {
		send({ t: 'reload' });
	}
	/** Answer the assistant's handoff: Done, or "I can't". */
	export function answer(done: boolean) {
		send({ t: done ? 'done' : 'decline' });
	}

	function base64Bytes(b64: string): Uint8Array {
		const s = atob(b64);
		const out = new Uint8Array(s.length);
		for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
		return out;
	}

	function configure(cfg: { codec: string; width: number; height: number; description: string }) {
		if (!canvas) return;
		canvas.width = cfg.width;
		canvas.height = cfg.height;
		const ctx = canvas.getContext('2d');
		decoder?.close();
		decoder = new VideoDecoder({
			output: (frame) => {
				ctx?.drawImage(frame, 0, 0);
				frame.close();
			},
			error: () => {
				// A decoder that failed waits for the next configuration and
				// keyframe, which come at least every two seconds.
				needKey = true;
			}
		});
		decoder.configure({
			codec: cfg.codec,
			description: base64Bytes(cfg.description),
			optimizeForLatency: true,
			hardwareAcceleration: 'prefer-hardware'
		});
		needKey = true;
	}

	function picture(buf: ArrayBuffer) {
		const view = new DataView(buf);
		if (view.getUint8(0) !== 1 || !decoder || decoder.state !== 'configured') return;
		const key = view.getUint8(1) === 1;
		if (needKey && !key) return;
		needKey = false;
		// A decoder that falls behind skips to the next keyframe.
		if (decoder.decodeQueueSize > 30) {
			needKey = true;
			return;
		}
		decoder.decode(
			new EncodedVideoChunk({
				type: key ? 'key' : 'delta',
				timestamp: view.getUint32(2) * 1000,
				data: new Uint8Array(buf, 6)
			})
		);
	}

	async function connect() {
		if (disposed || socket || !active) return;
		if (typeof VideoDecoder === 'undefined') {
			setStatus('error', "This app can't decode the live view. Update it, or open your server in a current browser.");
			return;
		}
		setStatus('connecting');
		let proof: string | null;
		try {
			proof = await ownerProof('GET', PATH);
		} catch (e) {
			setStatus('error', e instanceof Error ? e.message : String(e));
			return;
		}
		if (disposed || !active) return;
		const url = proof ? `${getWsUrl(PATH)}?owner_proof=${encodeURIComponent(proof)}` : getWsUrl(PATH);
		const ws = new WebSocket(url);
		ws.binaryType = 'arraybuffer';
		socket = ws;
		let opened = false;
		ws.onopen = () => {
			opened = true;
		};
		ws.onmessage = (ev) => {
			if (typeof ev.data !== 'string') {
				picture(ev.data as ArrayBuffer);
				return;
			}
			const msg = JSON.parse(ev.data);
			if (msg.type === 'config') {
				configure(msg);
				retry = 0;
				setStatus('live');
			} else if (msg.type === 'page') {
				onpage?.(msg.url ?? '', msg.title ?? '');
			} else if (msg.type === 'agent') {
				onhandoff?.(msg.handoff ?? null);
			} else if (msg.type === 'error') {
				const cannot = /cannot show its browser/.test(msg.message ?? '');
				setStatus(cannot ? 'unavailable' : 'error', msg.message ?? '');
				if (cannot) retry = -1;
			}
		};
		ws.onclose = () => {
			if (socket === ws) socket = null;
			decoder?.close();
			decoder = null;
			// A server with no live view route at all is an older one: the Mac pane.
			if (!opened && retry === 0 && status === 'connecting') {
				setStatus('unavailable');
				return;
			}
			if (retry < 0 || disposed || !active) return;
			retry += 1;
			if (status !== 'error') setStatus('connecting');
			retryTimer = setTimeout(() => void connect(), Math.min(1000 * retry, 8000));
		};
	}

	function disconnect() {
		if (retryTimer) clearTimeout(retryTimer);
		retryTimer = null;
		const ws = socket;
		socket = null;
		if (ws) {
			ws.onclose = null;
			ws.close();
		}
		decoder?.close();
		decoder = null;
	}

	$effect(() => {
		if (active) void connect();
		else disconnect();
	});

	onDestroy(() => {
		disposed = true;
		disconnect();
	});

	// ── Input ────────────────────────────────────────────────────────────

	const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);

	/** CDP's modifier bits: Alt 1, Ctrl 2, Meta 4, Shift 8. The server's
	 *  browser runs on Linux, where shortcuts use Ctrl, so a Mac's Command
	 *  sends Ctrl. */
	function mods(e: MouseEvent | KeyboardEvent | WheelEvent): number {
		const ctrl = e.ctrlKey || (isMac && e.metaKey);
		return (e.altKey ? 1 : 0) | (ctrl ? 2 : 0) | (!isMac && e.metaKey ? 4 : 0) | (e.shiftKey ? 8 : 0);
	}

	function point(e: MouseEvent): { x: number; y: number } | null {
		if (!canvas || !canvas.width) return null;
		const r = canvas.getBoundingClientRect();
		if (!r.width || !r.height) return null;
		return {
			x: Math.round(((e.clientX - r.left) * canvas.width) / r.width),
			y: Math.round(((e.clientY - r.top) * canvas.height) / r.height)
		};
	}

	const BUTTONS = ['left', 'middle', 'right'];

	function mouse(type: 'down' | 'up' | 'move', e: MouseEvent) {
		const p = point(e);
		if (!p) return;
		send({
			t: 'mouse',
			type,
			...p,
			button: type === 'move' ? 'none' : (BUTTONS[e.button] ?? 'none'),
			buttons: e.buttons,
			clicks: type === 'move' ? 0 : Math.max(1, e.detail),
			mods: mods(e)
		});
	}

	let moveQueued: MouseEvent | null = null;
	function onMove(e: MouseEvent) {
		if (!moveQueued) requestAnimationFrame(() => {
			if (moveQueued) mouse('move', moveQueued);
			moveQueued = null;
		});
		moveQueued = e;
	}

	function onWheel(e: WheelEvent) {
		e.preventDefault();
		const p = point(e);
		if (!p) return;
		const scale = e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? 800 : 1;
		send({ t: 'wheel', ...p, dx: e.deltaX * scale, dy: e.deltaY * scale, mods: mods(e) });
	}

	function onKey(type: 'down' | 'up', e: KeyboardEvent) {
		if (e.isComposing) return;
		// Paste goes through the paste event, which carries your clipboard.
		const paste = (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'v';
		if (!paste) e.preventDefault();
		if (paste && type === 'down') return;
		send({ t: 'key', type, key: e.key, code: e.code, keyCode: e.keyCode, mods: mods(e) });
	}

	function onPaste(e: ClipboardEvent) {
		if (document.activeElement !== canvas) return;
		const text = e.clipboardData?.getData('text/plain');
		if (!text) return;
		e.preventDefault();
		send({ t: 'text', text });
	}

	$effect(() => {
		window.addEventListener('paste', onPaste);
		return () => window.removeEventListener('paste', onPaste);
	});

	// Wheel needs a listener that may prevent the page from scrolling.
	$effect(() => {
		const c = canvas;
		if (!c) return;
		c.addEventListener('wheel', onWheel, { passive: false });
		return () => c.removeEventListener('wheel', onWheel);
	});
</script>

<div class="live">
	<canvas
		bind:this={canvas}
		class:shown={status === 'live'}
		tabindex="0"
		aria-label="The browser on your server"
		onmousedown={(e) => {
			canvas?.focus();
			mouse('down', e);
		}}
		onmouseup={(e) => mouse('up', e)}
		onmousemove={onMove}
		oncontextmenu={(e) => e.preventDefault()}
		onkeydown={(e) => onKey('down', e)}
		onkeyup={(e) => onKey('up', e)}
	></canvas>
	{#if status === 'connecting'}
		<p class="note">Opening the browser on your server…</p>
	{:else if status === 'error'}
		<p class="note">{message}</p>
	{/if}
</div>

<style>
	.live {
		position: relative;
		flex: 1;
		min-width: 0;
		min-height: 0;
		display: flex;
		align-items: center;
		justify-content: center;
		background: var(--surface);
	}
	canvas {
		display: none;
		max-width: 100%;
		max-height: 100%;
		outline: none;
		cursor: default;
	}
	canvas.shown {
		display: block;
	}
	.note {
		position: absolute;
		color: var(--color-foreground-muted);
		font-size: 13px;
		text-align: center;
		padding: 0 24px;
	}
</style>
