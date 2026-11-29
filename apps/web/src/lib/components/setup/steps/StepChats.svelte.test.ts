/**
 * Chats, against invented chat histories: what came in shows only what the
 * server holds, in words, a site row opens to its export steps, the page's
 * own import takes files one export at a time, and an agent's import reads
 * the server's history again.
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

function show() {
	onnext = vi.fn();
	mounted = mount(StepChats, { target, props: { onnext } });
	flushSync();
}

/** Choose files with the page's own file button. */
function choose(...files: File[]) {
	const input = target.querySelector<HTMLInputElement>('input[aria-label="Export file"]')!;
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
	it('opens to its export steps and asks for the export', async () => {
		show();
		const head = [...target.querySelectorAll<HTMLButtonElement>('button[aria-expanded]')].find((b) =>
			b.textContent?.includes('ChatGPT'),
		)!;
		expect(head.getAttribute('aria-expanded')).toBe('false');
		expect(button('Request export')).toBeUndefined();

		head.click();
		flushSync();
		expect(head.getAttribute('aria-expanded')).toBe('true');
		expect(text()).toContain('In ChatGPT, open Settings, then Data controls, then Export data.');

		button('Request export')!.click();
		await vi.waitFor(() => expect(bridge.openExternal).toHaveBeenCalledWith('https://chatgpt.com/#settings/DataControls'));
		flushSync();
		expect(fakeSetup.askedExport).toHaveBeenCalledWith('chatgpt', expect.any(String));
		expect(text()).toContain('You asked for your export today.');
		expect(button('Request export')).toBeUndefined();
		expect(button('Continue')).toBeTruthy();
	});

	it('says the span of a site whose chats are in', () => {
		fakeSetup.chats = [{ provider: 'claude', months: [{ month: '2026-05', messages: 1 }, { month: '2026-11', messages: 1 }] }];
		show();
		expect(text()).toContain('Your chats from May to November 2026 are in.');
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
		expect(line()).toBe('Uploading your export, 40%');
		// The percent is seen, not announced.
		expect(status()).toBe('Uploading your export.');
		expect(target.querySelector('.chats-lines p')?.hasAttribute('aria-live')).toBe(false);

		drop({ files: [new File(['b'], 'claude.zip')] });
		expect(imports.importFile).toHaveBeenCalledTimes(1);
		expect(alert()).toBe('Your server reads one export at a time. Add this one when the current one finishes.');

		finish('Brought in your ChatGPT chats.');
		await vi.waitFor(() => expect(status()).toBe('Brought in your ChatGPT chats.'));
		expect(alert()).toBeUndefined();
	});

	it('says what to drop instead of a folder', () => {
		show();
		drop({ folder: true });
		expect(imports.importFile).not.toHaveBeenCalled();
		expect(alert()).toBe('That is a folder. Drop the conversations.json inside it, or the zip itself.');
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
	it('reads the server history again once its import finishes', async () => {
		show();
		const input = target.querySelector<HTMLInputElement>('input[aria-label="Hermes Agent file"]')!;
		expect(input).toBeTruthy();
		const file = new File(['x'], 'state.db');
		Object.defineProperty(input, 'files', { value: [file], configurable: true });
		input.dispatchEvent(new Event('change', { bubbles: true }));

		await vi.waitFor(() => expect(fakeSetup.refresh).toHaveBeenCalledTimes(1));
		expect(imports.importFile).toHaveBeenCalledWith('chat_import', file, expect.anything());
	});

	it('says how to show hidden folders only on a Mac', () => {
		show();
		expect(text()).not.toContain('show hidden folders');
		unmount(mounted!);

		platform.isAppleKeyboard = true;
		show();
		expect(text()).toContain('press Command, Shift and the period key together to show hidden folders.');
	});
});

describe('on a phone', () => {
	it('offers the file button and no agent list', () => {
		platform.isPhoneBrowser = true;
		show();
		expect(text()).not.toContain('On this computer');
		expect(target.querySelector('input[aria-label="Hermes Agent file"]')).toBeNull();
		expect(line()).toBe('Already have an export? Choose the zip here.');
		expect(button('Choose a file')).toBeTruthy();
	});
});
