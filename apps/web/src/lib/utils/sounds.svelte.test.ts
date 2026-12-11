// Which cuelume sound each app cue plays, and when the Sounds switch keeps it quiet.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const play = vi.fn();
const setTheme = vi.fn();
vi.mock('cuelume', () => ({ play, setTheme, unlock: vi.fn(async () => true) }));

const { playSound } = await import('./sounds');
const { sounds } = await import('$lib/stores/sounds.svelte');

/** Let the lazy import of cuelume settle. */
const settle = () => new Promise((r) => setTimeout(r, 0));

describe('playSound', () => {
	beforeEach(() => play.mockClear());
	afterEach(() => sounds.set(true));

	it('plays the Press theme sound behind each cue, at its level', async () => {
		playSound('copied');
		playSound('restored');
		await settle();
		expect(setTheme).toHaveBeenCalledWith('press');
		expect(play).toHaveBeenCalledWith('success', { volume: 0.55, emphasis: 'subtle' });
		expect(play).toHaveBeenCalledWith('navigate', { volume: 0.55, direction: 'back' });
	});

	it('plays nothing with Sounds off', async () => {
		sounds.set(false);
		playSound('task-done');
		await settle();
		expect(play).not.toHaveBeenCalled();
	});

	it('plays an always cue with Sounds off', async () => {
		sounds.set(false);
		playSound('mic-on', { always: true });
		await settle();
		expect(play).toHaveBeenCalledWith('open', { volume: 0.7 });
	});

	it('keeps the choice in this browser, and on is the default', () => {
		sounds.set(false);
		expect(localStorage.getItem('virtues-sounds')).toBe('off');
		sounds.set(true);
		expect(localStorage.getItem('virtues-sounds')).toBeNull();
	});
});
