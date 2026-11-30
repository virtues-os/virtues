/**
 * An agent that keeps its chats on this computer. In the Mac app, Import
 * copies each database the app found (`local_agent_stores`, then
 * `local_agent_snapshot` per database) and uploads each in turn. A copy
 * that fails says so in the step's words and points at the step's file
 * button. Without the app's commands the row has no button, and its detail
 * says which file to choose.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';

const imports = vi.hoisted(() => ({
	importFile: vi.fn(async (_source: string, _file: File, _opts?: unknown): Promise<string> => 'Brought in your chats.'),
	isAbort: () => false,
}));
vi.mock('$lib/imports', () => imports);

const bridge = vi.hoisted(() => ({ shellSupports: vi.fn(async (_surface: number) => true) }));
vi.mock('$lib/tauri/bridge', () => bridge);

const tauri = vi.hoisted(() => ({ invoke: vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => null) }));
vi.mock('@tauri-apps/api/core', () => tauri);

const platform = vi.hoisted(() => ({ isTauri: true, isAppleKeyboard: false }));
vi.mock('$lib/utils/platform', async (orig) => ({
	...(await orig<Record<string, unknown>>()),
	get isTauri() {
		return platform.isTauri;
	},
	get isAppleKeyboard() {
		return platform.isAppleKeyboard;
	},
}));

const { default: LocalAgentImport } = await import('./LocalAgentImport.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => target.textContent?.replace(/\s+/g, ' ') ?? '';
const button = (name: string) =>
	[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === name) as HTMLButtonElement | undefined;
const alerts = () => [...target.querySelectorAll('[role="alert"]')].map((a) => a.textContent?.trim());
function more() {
	target.querySelector<HTMLButtonElement>('button[aria-label="More about Hermes Agent"]')!.click();
	flushSync();
}

async function settle() {
	for (let i = 0; i < 4; i++) await new Promise((r) => setTimeout(r, 0));
	flushSync();
}

async function show(onimported = vi.fn()) {
	mounted = mount(LocalAgentImport, { target, props: { kind: 'hermes', onimported } });
	await settle();
	return onimported;
}

/** The app finds `labels`, and copies each one unless `failAt` names it. */
function app(labels: string[], failAt?: number) {
	tauri.invoke.mockImplementation(async (cmd, args) => {
		if (cmd === 'local_agent_stores') return labels.map((label) => ({ label }));
		if (cmd === 'local_agent_snapshot') {
			const { index } = args as { index: number };
			if (index === failAt) throw new Error('EACCES: permission denied');
			return new TextEncoder().encode(`db ${index}`).buffer;
		}
		throw new Error(`unexpected ${cmd}`);
	});
}

beforeEach(() => {
	vi.clearAllMocks();
	platform.isTauri = true;
	bridge.shellSupports.mockResolvedValue(true);
	imports.importFile.mockImplementation(async () => 'Brought in your chats.');
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('in the Mac app', () => {
	it('copies each database it found and uploads them one after another', async () => {
		app(['Default profile', 'Work profile']);
		const onimported = await show();

		expect(tauri.invoke).toHaveBeenCalledWith('local_agent_stores', { kind: 'hermes' });
		expect(text()).toContain('Found on this computer.');
		expect(target.querySelector('input[type="file"]')).toBeNull();

		button('Import')!.click();
		await vi.waitFor(() => expect(imports.importFile).toHaveBeenCalledTimes(2));
		await settle();

		expect(tauri.invoke).toHaveBeenCalledWith('local_agent_snapshot', { kind: 'hermes', index: 0 });
		expect(tauri.invoke).toHaveBeenCalledWith('local_agent_snapshot', { kind: 'hermes', index: 1 });
		const files = imports.importFile.mock.calls.map((c) => c[1] as File);
		expect(files.map((f) => f.name)).toEqual(['state.db', 'state.db']);
		expect(await files[1].text()).toBe('db 1');
		expect(onimported).toHaveBeenCalledTimes(2);
		expect(alerts()).toEqual([]);
	});

	it('says a failed copy in its own words, goes on to the next, and says which file to choose', async () => {
		const log = vi.spyOn(console, 'error').mockImplementation(() => {});
		app(['Default profile', 'Work profile'], 0);
		const onimported = await show();

		button('Import')!.click();
		await vi.waitFor(() => expect(imports.importFile).toHaveBeenCalledTimes(1));
		await settle();

		expect(alerts()).toEqual(["Default profile: The app couldn't copy these chats. Use Choose a file instead."]);
		expect(text()).not.toContain('EACCES');
		expect(log).toHaveBeenCalled();
		expect(onimported).toHaveBeenCalledTimes(1);
		more();
		expect(text()).toContain('Choose state.db from .hermes in your home folder.');
		log.mockRestore();
	});

	it("says a failed import in the step's words for an agent's file", async () => {
		app(['Default profile']);
		imports.importFile.mockRejectedValueOnce(new Error('This file has no chats in it.'));
		await show();

		button('Import')!.click();
		await vi.waitFor(() => expect(alerts()).toHaveLength(1));
		expect(alerts()[0]).toBe(
			'Default profile: This file has no chats in it. Group chats, scheduled runs and subagents are left out.',
		);
	});

	it('says nothing was found, and which file to choose', async () => {
		app([]);
		await show();

		expect(text()).toContain('Not found on this computer.');
		expect(button('Import')).toBeUndefined();
		more();
		expect(text()).toContain('Choose state.db from .hermes in your home folder.');
	});
});

describe('without the app commands', () => {
	it('never asks the app, and has no button of its own', async () => {
		bridge.shellSupports.mockResolvedValue(false);
		await show();

		expect(tauri.invoke).not.toHaveBeenCalled();
		expect(text()).toContain('Its chat file is in a hidden folder.');
		expect([...target.querySelectorAll('button')].map((b) => b.getAttribute('aria-label'))).toEqual(['More about Hermes Agent']);
		expect(target.querySelector('input[type="file"]')).toBeNull();
	});
});
