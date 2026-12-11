/**
 * The sentence Chats shows for a failed import: each case the server or the
 * importer is known to say, in the step's words for an export and for an
 * agent's file, and anything else as a general failure that goes to the
 * console.
 */

import { afterEach, describe, expect, it, vi } from 'vitest';
import { importErrorLine } from './importError';

afterEach(() => vi.restoreAllMocks());

describe('importErrorLine', () => {
	it('says another file is still being read', () => {
		const e = new Error('Another import is still being read.');
		expect(importErrorLine(e, 'export')).toBe('Your server is still reading another file. Add this one when it finishes.');
		expect(importErrorLine(e, 'agent')).toBe('Your server is still reading another file. Try this one again when it finishes.');
	});

	it('says the page lost the import, which may still finish', () => {
		const line = 'This page stopped following the import, but your server may still finish it. Come back in a few minutes to see.';
		expect(importErrorLine(new Error('The page lost track of the import.'), 'export')).toBe(line);
		expect(importErrorLine(new Error('The page lost track of the import.'), 'agent')).toBe(line);
	});

	it('says the file has no chats in it', () => {
		const e = new Error('This file has no chats in it.');
		expect(importErrorLine(e, 'export')).toBe(
			'This file has no chats in it. Use the zip that ChatGPT or Claude emails you, or the conversations.json inside it.',
		);
		expect(importErrorLine(e, 'agent')).toBe('This file has no chats in it. Group chats, scheduled runs and subagents are left out.');
	});

	it('says the file is not a chat export', () => {
		const e = new Error('That is not a chat export.');
		expect(importErrorLine(e, 'export')).toBe('This file is not a chat export. Use the zip that ChatGPT or Claude emails you.');
		expect(importErrorLine(e, 'agent')).toBe(
			"Your server couldn't read this as the agent's chat file. Check it's the file named above. If it is, update your server, then try again.",
		);
	});

	it('says a damaged or unreadable file could not be read, from a string too', () => {
		expect(importErrorLine(new Error('The zip is damaged.'), 'export')).toBe(
			"Your server couldn't read this file. Download the export again and retry.",
		);
		expect(importErrorLine('The database could not be opened.', 'agent')).toBe(
			"Your server couldn't read this file. Copy it again and retry.",
		);
		expect(importErrorLine(new Error('The file could not be read.'), 'agent')).toBe(
			"Your server couldn't read this file. Copy it again and retry.",
		);
	});

	it('says anything else as a general failure, and logs the raw error', () => {
		const log = vi.spyOn(console, 'error').mockImplementation(() => {});
		const e = new Error('HTTP 502: upstream connect error');
		expect(importErrorLine(e, 'export')).toBe("Your server couldn't bring in this file. Check your connection and try again.");
		expect(importErrorLine({ odd: true }, 'agent')).toBe("Your server couldn't bring in this file. Check your connection and try again.");
		expect(log).toHaveBeenCalledWith('[setup] a chat import failed', e);
	});

	it('logs nothing for a known case', () => {
		const log = vi.spyOn(console, 'error').mockImplementation(() => {});
		importErrorLine(new Error('This file has no chats in it.'), 'export');
		expect(log).not.toHaveBeenCalled();
	});
});
