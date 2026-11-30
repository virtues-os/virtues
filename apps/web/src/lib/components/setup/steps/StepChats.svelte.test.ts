/**
 * Chats, against invented chat histories: what came in shows only what the
 * server holds, in words, a site row keeps its Request export on screen and
 * opens to its detail, and the page's one file button takes exports and
 * agent files, one file at a time.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import type { ChatHistory } from '$lib/api/client';

const imports = vi.hoisted(() => ({
	importFile: vi.fn(async (_source: string, _file: File, _opts?: unknown): Promise<string> => 'Brought in your chats.'),
	isAbort: () => false,
}));
vi.mock('$lib/imports', () => imports);

const bridge = vi.hoisted(() => ({ openExternal: vi.fn(async () => {}), shellSupports: vi.fn(async () => false) }));
vi.mock('$lib/tauri/bridge', () => bridge);

/** Read by the step on each mount, so a test can be on a phone. */
const platform = vi.hoisted(() => ({ isIOS: false, isPhoneBrowser: false, isTauri: false, isAppleKeyboard: false }));
vi.mock('$lib/utils/platform', async (orig) => ({
	...(await orig<Record<string, unknown>>()),
	get isIOS() {
		return platform.isIOS;
	},
	get isPhoneBrowser() {
		return platform.isPhoneBrowser;
	},
	get isTauri() {
		return platform.isTauri;
	},
	get isAppleKeyboard() {
		return platform.isAppleKeyboard;
	},
}));

/** The store's record of exports asked for, reactive as the store's is. */
class FakeSetup {
	chats: ChatHistory[] = [];
	exportsAsked = $state<Record<string, string>>({});
	askedExport = vi.fn((site: string, at: string) => {
		this.exportsAsked = { ...this.exportsAsked, [site]: at };
	});
	refresh = vi.fn(async () => {});
	pass = vi.fn();
}
const fakeSetup = new FakeSetup();
vi.mock('../setup.svelte', async (orig) => ({ ...(await orig<Record<string, unknown>>()), setup: fakeSetup }));

const { default: StepChats } = await import('./StepChats.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
let onnext = vi.fn();
const text = () => target.textContent?.replace(/\s+/g, ' ') ?? '';
const button = (name: string) =>
	[...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === name) as HTMLButtonElement | undefined;
const came = () => [...target.querySelectorAll('[aria-labelledby="chats-came"] li')].map((li) => li.textContent?.trim());
/** The import's visible line beside the ways on. */
const line = () => target.querySelector('.chats-lines p')?.textContent?.trim();
/** What a screen reader hears of the import. */
const status = () => target.querySelector('.chats-lines [role="status"]')?.textContent?.trim();
const alert = () => target.querySelector('[role="alert"]')?.textContent?.trim();
const fileInput = () => target.querySelector<HTMLInputElement>('input[aria-label="Chat file"]')!;
/** Open a row's detail with its chevron. */
function more(name: string) {
	target.querySelector<HTMLButtonElement>(`button[aria-label="More about ${name}"]`)!.click();
	flushSync();
}

function show() {
	onnext = vi.fn();
	mounted = mount(StepChats, { target, props: { onnext } });
	flushSync();
}

/** Choose files with the page's own file button. */
function choose(...files: File[]) {
	const input = fileInput();
	Object.defineProperty(input, 'files', { value: files, configurable: true });
	input.dispatchEvent(new Event('change', { bubbles: true }));
}

/** A drop on the page, of files or of a folder. */
function drop(opts: { files?: File[]; folder?: boolean }) {
	const files = opts.files ?? [];
	const items = opts.folder
		? [{ kind: 'file', webkitGetAsEntry: () => ({ isDirectory: true }) }]
		: files.map(() => ({ kind: 'file', webkitGetAsEntry: () => ({ isDirectory: false }) }));
	const e = new Event('drop', { bubbles: true, cancelable: true }) as DragEvent;
	Object.defineProperty(e, 'dataTransfer', { value: { types: ['Files'], items, files } });
	window.dispatchEvent(e);
	flushSync();
}

/** An import that finishes when the test says so. */
function held() {
	let finish!: (said: string) => void;
	imports.importFile.mockImplementationOnce((_source, _file, opts) => {
		(opts as { onPhase?: (p: unknown) => void }).onPhase?.({ step: 'uploading', percent: 40 });
		return new Promise<string>((r) => (finish = r));
	});
	return (said: string) => finish(said);
}

beforeEach(() => {
	vi.clearAllMocks();
	imports.importFile.mockImplementation(async () => 'Brought in your chats.');
	localStorage.clear();
	fakeSetup.chats = [];
	fakeSetup.exportsAsked = {};
	platform.isIOS = false;
	platform.isPhoneBrowser = false;
	platform.isAppleKeyboard = false;
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('what came in', () => {
	it('is not there before any chats are in', () => {
		show();
		expect(target.querySelector('[aria-labelledby="chats-came"]')).toBeNull();
		expect(button('Skip for now')).toBeTruthy();
	});

	it('says each assistant and the span of its months in words, with no dot per month', () => {
		fakeSetup.chats = [
			{ provider: 'claude', months: [{ month: '2026-11', messages: 4 }] },
			{ provider: 'chatgpt', months: [{ month: '2026-03', messages: 8 }, { month: '2026-11', messages: 2 }] },
			{ provider: 'grok', months: [{ month: '2024-01', messages: 3 }, { month: '2026-05', messages: 1 }] },
		];
		show();
		expect(came()).toEqual(['ChatGPT, March to November 2026', 'Claude, November 2026', 'Grok, January 2024 to May 2026']);
		expect(target.querySelector('.months-dot, .months-row')).toBeNull();
		expect(button('Continue')).toBeTruthy();
	});
});

describe('a site row', () => {
	it('keeps Request export on screen after the export is asked for', async () => {
		show();
		expect(text()).toContain('Your export arrives by email, sometimes days later.');
		const requests = () => [...target.querySelectorAll('button')].filter((b) => b.textContent?.trim() === 'Request export');
		expect(requests()).toHaveLength(2);

		requests()[0].click();
		await vi.waitFor(() => expect(bridge.openExternal).toHaveBeenCalledWith('https://chatgpt.com/#settings/DataControls'));
		flushSync();
		expect(fakeSetup.askedExport).toHaveBeenCalledWith('chatgpt', expect.any(String));
		expect(text()).toContain('You asked today. Your export arrives by email.');
		expect(requests()).toHaveLength(2);
		expect(button('Continue')).toBeTruthy();

		// Asking again, after a closed tab, opens the setting again.
		requests()[0].click();
		await vi.waitFor(() => expect(bridge.openExternal).toHaveBeenCalledTimes(2));
	});

	it('opens to where the export setting is, and the action does not toggle it', async () => {
		show();
		const toggle = target.querySelector<HTMLButtonElement>('button[aria-label="More about ChatGPT"]')!;
		expect(toggle.getAttribute('aria-expanded')).toBe('false');
		expect(text()).not.toContain('Data controls');

		button('Request export')!.click();
		flushSync();
		expect(toggle.getAttribute('aria-expanded')).toBe('false');

		more('ChatGPT');
		expect(toggle.getAttribute('aria-expanded')).toBe('true');
		expect(text()).toContain('In ChatGPT, open Settings, then Data controls, then Export data. When the email comes, download the zip.');
		await vi.waitFor(() => expect(bridge.openExternal).toHaveBeenCalledTimes(1));
	});

	it('says the span of a site whose chats are in', () => {
		fakeSetup.chats = [{ provider: 'claude', months: [{ month: '2026-05', messages: 1 }, { month: '2026-11', messages: 1 }] }];
		show();
		expect(text()).toContain('Your chats from May to November 2026 are in.');
		more('Claude');
		expect(text()).toContain('A newer export adds only what is new.');
	});
});

describe("the page's own import", () => {
	it('brings in several files one after another and reads the history after each', async () => {
		imports.importFile
			.mockResolvedValueOnce('Brought in your ChatGPT chats.')
			.mockResolvedValueOnce('Brought in your Claude chats.');
		show();
		const a = new File(['a'], 'chatgpt.zip');
		const b = new File(['b'], 'claude.zip');
		choose(a, b);

		await vi.waitFor(() => expect(status()).toBe('Brought in your ChatGPT chats. Brought in your Claude chats.'));
		expect(imports.importFile.mock.calls.map((c) => c[1])).toEqual([a, b]);
		expect(fakeSetup.refresh).toHaveBeenCalledTimes(2);
		expect(alert()).toBeUndefined();
	});

	it('turns away a second export while one is going in, and shows the first one\'s result when it ends', async () => {
		const finish = held();
		show();
		choose(new File(['a'], 'chatgpt.zip'));
		await vi.waitFor(() => expect(imports.importFile).toHaveBeenCalledTimes(1));
		flushSync();
		expect(line()).toBe('Uploading your file, 40%');
		// The percent is seen, not announced.
		expect(status()).toBe('Uploading your file.');
		expect(target.querySelector('.chats-lines p')?.hasAttribute('aria-live')).toBe(false);

		drop({ files: [new File(['b'], 'claude.zip')] });
		expect(imports.importFile).toHaveBeenCalledTimes(1);
		expect(alert()).toBe('Your server reads one file at a time. Add this one when the current one finishes.');

		finish('Brought in your ChatGPT chats.');
		await vi.waitFor(() => expect(status()).toBe('Brought in your ChatGPT chats.'));
		expect(alert()).toBeUndefined();
	});

	it('says what to drop instead of a folder', () => {
		show();
		drop({ folder: true });
		expect(imports.importFile).not.toHaveBeenCalled();
		expect(alert()).toBe('That is a folder. Drop the zip itself, or the chat file inside the folder.');
	});

	it("says a failure in the step's words, as an alert, and keeps what did come in", async () => {
		const error = vi.spyOn(console, 'error').mockImplementation(() => {});
		imports.importFile
			.mockResolvedValueOnce('Brought in your ChatGPT chats.')
			.mockRejectedValueOnce(new Error('502 Bad Gateway: upstream closed'));
		show();
		choose(new File(['a'], 'chatgpt.zip'), new File(['b'], 'claude.zip'));

		await vi.waitFor(() =>
			expect(alert()).toBe("Your server couldn't bring in this file. Check your connection and try again."),
		);
		expect(status()).toBe('Brought in your ChatGPT chats.');
		expect(text()).not.toContain('Bad Gateway');
		expect(error).toHaveBeenCalled();
		error.mockRestore();
	});

	it("puts a known importer sentence in the step's words", async () => {
		imports.importFile.mockRejectedValueOnce(new Error('This file has no chats in it. Use the zip that Claude or ChatGPT emails you.'));
		show();
		choose(new File(['a'], 'empty.json'));
		await vi.waitFor(() =>
			expect(alert()).toBe(
				'This file has no chats in it. Use the zip that ChatGPT or Claude emails you, or the conversations.json inside it.',
			),
		);
	});
});

describe('moving on', () => {
	it('records Continue as continued', () => {
		fakeSetup.exportsAsked = { chatgpt: new Date().toISOString() };
		show();
		button('Continue')!.click();
		expect(fakeSetup.pass).toHaveBeenCalledWith('chats', 'continued');
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('records Skip as skipped', () => {
		show();
		button('Skip for now')!.click();
		expect(fakeSetup.pass).toHaveBeenCalledWith('chats', 'skipped');
		expect(onnext).toHaveBeenCalledTimes(1);
	});
});

describe('an agent on this computer', () => {
	it('has no file button of its own: the one file button takes its file', async () => {
		show();
		expect([...target.querySelectorAll('button')].filter((b) => /choose/i.test(b.textContent ?? ''))).toHaveLength(1);
		expect(target.querySelectorAll('input[type="file"]')).toHaveLength(1);
		expect(fileInput().accept).toContain('.db');
		expect(fileInput().accept).toContain('.sqlite');
		expect(line()).toBe('Choose or drop the zip from ChatGPT or Claude, or the chat file from Hermes Agent or OpenClaw.');

		const file = new File(['x'], 'state.db');
		choose(file);
		await vi.waitFor(() => expect(fakeSetup.refresh).toHaveBeenCalledTimes(1));
		expect(imports.importFile).toHaveBeenCalledWith('chat_import', file, expect.anything());
	});

	it("says a failed agent file in the agent's words", async () => {
		imports.importFile.mockRejectedValueOnce(new Error('This Hermes Agent file has no chats in it.'));
		show();
		choose(new File(['x'], 'state.db'));
		await vi.waitFor(() =>
			expect(alert()).toBe('This file has no chats in it. Group chats, scheduled runs and subagents are left out.'),
		);
	});

	it('says in one line where its file is, with the detail one tap away', () => {
		show();
		expect(text()).toContain('Hermes Agent');
		expect(text()).toContain('Its chat file is in a hidden folder.');
		expect(text()).not.toContain('.hermes');

		more('Hermes Agent');
		expect(text()).toContain('Choose state.db from .hermes in your home folder.');
	});

	it('says how to show hidden folders only on a Mac', () => {
		show();
		more('OpenClaw');
		expect(text()).not.toContain('hidden folders');
		unmount(mounted!);

		platform.isAppleKeyboard = true;
		show();
		more('OpenClaw');
		expect(text()).toContain('In the file dialog, press Command-Shift-period to see hidden folders.');
	});
});

describe('on a phone', () => {
	it('offers the file button for exports and no agents', () => {
		platform.isPhoneBrowser = true;
		show();
		expect(text()).not.toContain('Hermes Agent');
		expect(line()).toBe('Choose the zip from ChatGPT or Claude.');
		expect(fileInput().accept).not.toContain('.db');
		expect(button('Choose a file')).toBeTruthy();
	});
});
