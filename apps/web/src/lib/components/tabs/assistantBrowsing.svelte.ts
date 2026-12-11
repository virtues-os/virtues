/**
 * Open the Browser tab when a chat on this device starts using the browser:
 * a `browse` task, a `browser_open`, or a `browser_handoff` that waits for
 * you. The Mac's pane announces itself through the shell
 * (`browserPaneListener.ts`); the server's browser has no shell, so its use
 * is read from the chat. Each tool call opens the tab once.
 */
import { chatInstances } from '$lib/stores/chatInstances.svelte';
import { showBrowserTab } from './browserPaneListener';

const OPENS = new Set(['browse', 'browser_open', 'browser_handoff']);

export function followAssistantBrowsing(): () => void {
	const seen = new Set<string>();
	return $effect.root(() => {
		$effect(() => {
			for (const { chat } of chatInstances.browserDrivers()) {
				const last = chat.messages[chat.messages.length - 1];
				for (const part of (last?.parts ?? []) as any[]) {
					const name = String(part.type === 'dynamic-tool' ? part.toolName : part.type).replace(/^tool-/, '');
					const id: string | undefined = part.toolCallId;
					if (!OPENS.has(name) || !id || seen.has(id) || part.state !== 'input-available') continue;
					seen.add(id);
					showBrowserTab(name === 'browser_open' ? String(part.input?.url ?? '') : '');
				}
			}
		});
	});
}
