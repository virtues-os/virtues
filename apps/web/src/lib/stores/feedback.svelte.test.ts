import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('$lib/api/client', async (orig) => {
	const real = await orig<typeof import('$lib/api/client')>();
	return { ...real, apiSend: vi.fn(), apiGet: vi.fn() };
});

import { ApiError, apiSend } from '$lib/api/client';
import { windowShellStore } from '$lib/stores/window-shell.svelte';
import { currentPageName, sendFeedback } from './feedback.svelte';

const note = { kind: 'idea', note: 'A darker sidebar would help.', email: '', picture: null, includeLog: false } as const;

function onTab(route: string, label: string) {
	vi.spyOn(windowShellStore, 'focusedTab', 'get').mockReturnValue({ id: 't', type: 'chat', label, route } as never);
}

afterEach(() => vi.restoreAllMocks());

describe('feedback', () => {
	it('names the kind of page and never a title', () => {
		onTab('/chat/chat_1', 'Notes for the contractor');
		expect(currentPageName()).toBe('Chat');
		onTab('/page/page_1', 'Notes for the contractor');
		expect(currentPageName()).toBe('Pages');
	});

	it('sends the note with no picture, no log and no email unless they were added', async () => {
		onTab('/chat', 'Chat');
		vi.mocked(apiSend).mockResolvedValue(undefined);
		await sendFeedback(note);
		const body = vi.mocked(apiSend).mock.calls[0][2] as Record<string, unknown>;
		expect(body).toMatchObject({ kind: 'idea', note: note.note, email: null, picture: null, include_log: false, page: 'Chat' });
	});

	it('says the server is too old when it has no feedback route', async () => {
		onTab('/chat', 'Chat');
		vi.mocked(apiSend).mockRejectedValue(new ApiError(404, 'not_found'));
		await expect(sendFeedback(note)).rejects.toThrow(/older than this app/);
	});
});
