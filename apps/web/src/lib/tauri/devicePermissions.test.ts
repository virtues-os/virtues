import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('$lib/utils/platform', () => ({ isTauri: true, isIOS: true }));

const core = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => core);

import { AppTooOldError, enableAudio, enableHealth, enableSheet } from './devicePermissions';

describe('turning a stream on', () => {
	beforeEach(() => {
		core.invoke.mockReset();
	});

	it('passes on a failure, so the screen can say it did not turn on', async () => {
		core.invoke.mockImplementation(async () => {
			throw new Error('session could not start');
		});
		await expect(enableAudio()).rejects.toThrow('session could not start');
		await expect(enableHealth()).rejects.toThrow('session could not start');
		await expect(enableSheet('photos')).rejects.toThrow('session could not start');
	});

	it('says the app needs an update when the plugin is missing', async () => {
		// Tauri rejects with the message as a string.
		core.invoke.mockImplementation(async () => {
			throw 'plugin:health|enable not allowed by ACL';
		});
		await expect(enableHealth()).rejects.toBeInstanceOf(AppTooOldError);
		await expect(enableAudio()).rejects.toBeInstanceOf(AppTooOldError);
	});

	it('resolves what the phone answered', async () => {
		core.invoke.mockResolvedValue({ mic: 'granted', enabled: true });
		await expect(enableAudio()).resolves.toEqual({ mic: 'granted', enabled: true });
		expect(core.invoke).toHaveBeenCalledWith('plugin:audio|enable');
	});
});
