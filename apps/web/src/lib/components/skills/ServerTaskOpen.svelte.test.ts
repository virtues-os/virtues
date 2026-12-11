/**
 * A task on Server tasks, opened in place: turning off one that came with
 * your server asks first, and saves nothing when the answer is to keep it on.
 * Every name here is invented.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

const api = vi.hoisted(() => ({
	getSkillLog: vi.fn(),
	patchSkill: vi.fn(),
	runSkill: vi.fn(),
}));
vi.mock('$lib/api/client', async (orig) => ({ ...(await orig()), ...api }));
const dialog = vi.hoisted(() => ({ confirmAction: vi.fn() }));
vi.mock('$lib/stores/dialog.svelte', () => dialog);
// Its link to the run history opens a tab through the window shell, which
// loads the whole app. Nothing here presses it.
vi.mock('$lib/stores/window-shell.svelte', () => ({ windowShellStore: { openRouteBeside: vi.fn() } }));

const { default: ServerTaskOpen } = await import('./ServerTaskOpen.svelte');

const task = (over: Record<string, unknown> = {}) =>
	({
		id: 'tide-tables',
		name: 'Tide tables',
		description: 'Keeps the tide tables for your harbor on your server.',
		kind: 'server_task',
		origin: 'system',
		enabled: true,
		schedule: '0 0 6 * * *',
		triggers: ['schedule'],
		archived_at: null,
		...over,
	}) as never;

let host: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
const onchanged = vi.fn();

async function open(props: Record<string, unknown> = {}) {
	app = mount(ServerTaskOpen, { target: host, props: { task: task(props), onchanged } });
	await tick();
	flushSync();
}

async function pressSwitch() {
	host.querySelector<HTMLButtonElement>('[role="switch"]')!.click();
	// The answer, then the save, each settle on a later turn.
	for (let i = 0; i < 4; i++) await tick();
	flushSync();
}

beforeEach(() => {
	host = document.createElement('div');
	document.body.appendChild(host);
	api.getSkillLog.mockResolvedValue([]);
	api.patchSkill.mockResolvedValue({});
});

afterEach(() => {
	if (app) unmount(app);
	app = null;
	host.remove();
	vi.clearAllMocks();
});

describe('the switch on a server task', () => {
	it('asks before turning off one that came with your server, and saves nothing when you keep it on', async () => {
		dialog.confirmAction.mockResolvedValue(false);
		await open();
		await pressSwitch();
		expect(dialog.confirmAction).toHaveBeenCalledWith(expect.objectContaining({ title: 'Turn off Tide tables?', confirmLabel: 'Turn off' }));
		expect(api.patchSkill).not.toHaveBeenCalled();
		expect(onchanged).not.toHaveBeenCalled();
	});

	it('turns it off once you confirm', async () => {
		dialog.confirmAction.mockResolvedValue(true);
		await open();
		await pressSwitch();
		expect(api.patchSkill).toHaveBeenCalledWith('tide-tables', { enabled: false });
		expect(onchanged).toHaveBeenCalled();
	});

	it('turns one on, and turns off one you set up, without asking', async () => {
		await open({ enabled: false });
		await pressSwitch();
		expect(api.patchSkill).toHaveBeenCalledWith('tide-tables', { enabled: true });
		unmount(app!);
		app = null;
		await open({ origin: 'user' });
		await pressSwitch();
		expect(api.patchSkill).toHaveBeenLastCalledWith('tide-tables', { enabled: false });
		expect(dialog.confirmAction).not.toHaveBeenCalled();
	});
});
