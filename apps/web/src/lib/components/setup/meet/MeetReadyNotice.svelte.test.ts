/**
 * The app shell's notice: one toast when your week is composed, once per
 * pass, and none for a pass this device already went into the app from.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mount, unmount } from 'svelte';

const api = vi.hoisted(() => ({
	getSetupMeet: vi.fn(),
	getSetupReadiness: vi.fn(),
	startSetupPass: vi.fn(),
	getProfile: vi.fn(async () => ({ preferred_name: 'Nick', start_with: null })),
	getAssistantProfile: vi.fn(async () => ({ assistant_name: 'Sol' })),
}));
vi.mock('$lib/api/client', () => api);
const sonner = vi.hoisted(() => ({ toast: vi.fn() }));
vi.mock('svelte-sonner', () => sonner);
const nav = vi.hoisted(() => ({ goto: vi.fn() }));
vi.mock('$app/navigation', () => nav);

const { default: MeetReadyNotice, markMeetSeen, markMeetSkipped } = await import('./MeetReadyNotice.svelte');

const START = '2030-03-04T10:00:00Z';
const meet = (pass: string, compose: string | null) => ({
	pass: { state: pass, started_at: pass === 'not_started' ? null : START },
	compose: compose ? { state: compose, first_read: null, quote: null, tasks: {}, discoveries: [] } : null,
	days: [],
	findings: [],
	suggestions: { ordinary: [] },
});

let mounted: ReturnType<typeof mount> | null = null;
function open() {
	mounted = mount(MeetReadyNotice, { target: document.body });
}

beforeEach(() => {
	vi.useFakeTimers();
	localStorage.clear();
	sessionStorage.clear();
	api.getSetupMeet.mockReset();
	api.getSetupReadiness.mockReset();
	api.startSetupPass.mockReset().mockResolvedValue({ started_at: START });
	sonner.toast.mockReset();
});
afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	vi.useRealTimers();
});

describe('MeetReadyNotice', () => {
	it('says once that your week is ready when the pass composes it', async () => {
		api.getSetupMeet.mockResolvedValueOnce(meet('running', 'waiting')).mockResolvedValue(meet('done', 'done'));
		open();
		await vi.advanceTimersByTimeAsync(0);
		expect(sonner.toast).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(30_000);
		expect(sonner.toast).toHaveBeenCalledOnce();
		expect(sonner.toast.mock.calls[0][0]).toBe('Your week is ready');
		expect(sonner.toast.mock.calls[0][1].action.label).toBe('Open');
		// Open goes into the app as the end of Setup does: nothing written
		// yet here, so to chat, covered once with Welcome home.
		sonner.toast.mock.calls[0][1].action.onClick();
		await vi.advanceTimersByTimeAsync(0);
		expect(nav.goto).toHaveBeenCalledWith('/chat');
		expect(JSON.parse(sessionStorage.getItem('virtues:welcome-home') ?? 'null')?.who).toBe('Nick');

		// A later launch of the app does not say it again.
		unmount(mounted!);
		open();
		await vi.advanceTimersByTimeAsync(0);
		expect(sonner.toast).toHaveBeenCalledOnce();
	});

	it("says nothing on the week's own page", async () => {
		history.replaceState(null, '', '/welcome');
		api.getSetupMeet.mockResolvedValue(meet('done', 'done'));
		open();
		await vi.advanceTimersByTimeAsync(0);
		history.replaceState(null, '', '/');
		expect(sonner.toast).not.toHaveBeenCalled();
		expect(localStorage.getItem('virtues:meet-seen')).toBe(START);
	});

	it('says nothing about a page this device already showed', async () => {
		markMeetSeen(START);
		api.getSetupMeet.mockResolvedValue(meet('done', 'done'));
		open();
		await vi.advanceTimersByTimeAsync(0);
		expect(sonner.toast).not.toHaveBeenCalled();
	});

	it('after a skip, starts the pass once there is enough to read', async () => {
		markMeetSkipped();
		api.getSetupMeet.mockResolvedValue(meet('not_started', null));
		api.getSetupReadiness
			.mockResolvedValueOnce({ enough_days: true, sources: ['messages'] })
			.mockResolvedValue({ enough_days: true, sources: ['messages', 'health'] });
		open();
		await vi.advanceTimersByTimeAsync(0);
		expect(api.startSetupPass).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(5 * 60_000);
		expect(api.startSetupPass).toHaveBeenCalledOnce();
	});

	it('stops checking when there is no pass', async () => {
		api.getSetupMeet.mockResolvedValue(meet('not_started', null));
		open();
		await vi.advanceTimersByTimeAsync(0);
		await vi.advanceTimersByTimeAsync(120_000);
		expect(api.getSetupMeet).toHaveBeenCalledOnce();
		expect(api.startSetupPass).not.toHaveBeenCalled();
		expect(sonner.toast).not.toHaveBeenCalled();
	});
});
