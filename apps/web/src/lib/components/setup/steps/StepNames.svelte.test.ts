/**
 * The You step: the names and home are saved with Continue, the appearance
 * and the background are set the way Settings sets them, a style the server
 * does not have yet downloads when picked (never while arrowing past it),
 * and the preview beside them greets you by the name typed and says when
 * your server's day starts.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

const api = vi.hoisted(() => ({
	updateAssistantProfile: vi.fn(async () => {}),
	updateProfile: vi.fn(async () => {}),
}));
vi.mock('$lib/api/client', async (orig) => ({ ...(await orig()), ...api }));

const theme = vi.hoisted(() => ({
	DEFAULT_THEMES: { light: 'oxford', dark: 'asgard' },
	getThemeChoice: vi.fn(() => 'oxford'),
	setTheme: vi.fn(async () => {}),
	themeFor: vi.fn((c: string) => (c === 'asgard' ? 'asgard' : 'oxford')),
}));
vi.mock('$lib/utils/theme', () => theme);

const background = vi.hoisted(() => {
	const b = {
		setting: '',
		styles: [{ style: 'watercolors', title: 'Watercolors', collections: [] }],
		// The app's own drawn style first, then the server's, as the store builds it.
		allStyles: [
			{ style: 'dots', title: 'Dots', collections: [] },
			{ style: 'wash', title: 'Plain', collections: [] },
			{ style: 'watercolors', title: 'Watercolors', collections: [] },
		],
		// The styles a picker names: every style but the washes, which are the tints under Plain.
		listed: [
			{ style: 'dots', title: 'Dots', collections: [] },
			{ style: 'watercolors', title: 'Watercolors', collections: [] },
		],
		available: [
			{ style: 'photographs', title: 'Photographs', bytes: 29_000_000, preview: {} },
			{ style: 'paintings', title: 'Oil paintings', bytes: 41_000_000, preview: {} },
		],
		appearance: 'light',
		installing: {} as Record<string, unknown>,
		failed: {},
		start: vi.fn(),
		set: vi.fn(async (s: string) => {
			b.setting = s;
		}),
	};
	return b;
});
vi.mock('$lib/stores/background.svelte', () => ({ background }));

const controls = vi.hoisted(() => ({
	readStyles: vi.fn(async () => {}),
	startDownload: vi.fn(async (_style: string) => {}),
	downloadNote: vi.fn(() => '29 MB to download'),
	thumbnail: vi.fn(() => ''),
}));
vi.mock('$lib/backgrounds/controls', () => controls);

const fakeSetup = vi.hoisted(() => ({
	loaded: true,
	assistantName: 'Sol',
	profile: null as Record<string, string | null> | null,
	refresh: vi.fn(async () => {}),
}));
vi.mock('../setup.svelte', async (orig) => ({ ...(await orig()), setup: fakeSetup }));

const { default: StepNames } = await import('./StepNames.svelte');

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;
const text = () => (target.textContent ?? '').replace(/\s+/g, ' ');
const radios = (group: 'appearance' | 'background') =>
	[
		...target.querySelectorAll<HTMLButtonElement>(
			group === 'appearance' ? '[aria-label="Appearance"] [role="radio"]' : '[role="group"][aria-labelledby="you-background"] button',
		),
	];
const pressed = (b: HTMLButtonElement) => b.getAttribute('aria-pressed') === 'true';
const inputs = () => [...target.querySelectorAll<HTMLInputElement>('form#names input')];
const go = () => target.querySelector<HTMLButtonElement>('button[form="names"]')!;
function pick(segment: HTMLButtonElement) {
	segment.click();
	flushSync();
}
function type(input: HTMLInputElement, value: string) {
	input.value = value;
	input.dispatchEvent(new Event('input', { bubbles: true }));
	flushSync();
}
async function settle() {
	for (let i = 0; i < 5; i++) await tick();
	flushSync();
}
async function open(onnext = vi.fn()) {
	mounted = mount(StepNames, { target, props: { onnext } });
	await settle();
	return onnext;
}
async function submit() {
	target.querySelector<HTMLFormElement>('form#names')!.requestSubmit();
	await settle();
}

beforeEach(() => {
	vi.clearAllMocks();
	fakeSetup.assistantName = 'Sol';
	fakeSetup.profile = { preferred_name: 'Nick', home_city: 'Lisbon', home_timezone: 'Europe/Lisbon' };
	background.setting = '';
	background.installing = {};
	background.styles = [{ style: 'watercolors', title: 'Watercolors', collections: [] }];
	target = document.createElement('div');
	document.body.appendChild(target);
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('Saving', () => {
	it('saves what you are called and where home is, without resending an unchanged assistant name, then goes on', async () => {
		const onnext = await open();

		await submit();
		expect(api.updateAssistantProfile).not.toHaveBeenCalled();
		expect(api.updateProfile).toHaveBeenCalledWith({
			preferred_name: 'Nick',
			home_timezone: 'Europe/Lisbon',
			home_city: 'Lisbon',
		});
		expect(onnext).toHaveBeenCalledTimes(1);
	});

	it('sends a new assistant name before the profile', async () => {
		await open();
		type(inputs()[0], '  Ada ');

		await submit();
		expect(api.updateAssistantProfile).toHaveBeenCalledWith({ assistant_name: 'Ada' });
		expect(fakeSetup.assistantName).toBe('Ada');
	});

	it('says what happened when the server refuses, and stays on the step', async () => {
		api.updateProfile.mockRejectedValueOnce(new Error('500 internal'));
		const error = vi.spyOn(console, 'error').mockImplementation(() => {});
		const onnext = await open();

		await submit();
		const alert = target.querySelector('[role="alert"]')?.textContent ?? '';
		expect(alert).toBe("Your server couldn't save your names and home. Check your connection and try again.");
		expect(alert).not.toContain('500');
		expect(onnext).not.toHaveBeenCalled();
		expect(go().disabled).toBe(false);
		error.mockRestore();
	});
});

describe('Home', () => {
	it('takes the time zone of a city from the list', async () => {
		await open();
		type(inputs()[2], 'Chicago');

		expect(target.querySelector('#you-zone')?.textContent).toContain('America/Chicago');
		expect(text()).toContain('Your server starts each new day at midnight in Chicago.');
		await submit();
		expect(api.updateProfile).toHaveBeenCalledWith(
			expect.objectContaining({ home_timezone: 'America/Chicago', home_city: 'Chicago' }),
		);
	});

	it('clears the saved city when the field is emptied', async () => {
		await open();
		type(inputs()[2], '  ');

		await submit();
		expect(api.updateProfile).toHaveBeenCalledWith(expect.objectContaining({ home_city: '' }));
	});

	it('keeps a city the list lacks on the zone already chosen', async () => {
		await open();
		type(inputs()[2], 'Sintra');

		expect(target.querySelector('#you-zone')?.textContent).toContain('Europe/Lisbon');
		expect(text()).toContain('Your server starts each new day at midnight in Sintra.');
	});

	it('says a city guessed from the saved zone was guessed, until you type one', async () => {
		fakeSetup.profile = { preferred_name: 'Nick', home_city: null, home_timezone: 'America/Chicago' };
		await open();

		expect(inputs()[2].value).toBe('Chicago');
		expect(text()).toContain('Guessed from the time zone your server has saved.');
		type(inputs()[2], 'Austin');
		expect(text()).not.toContain('Guessed from');
		expect(text()).toContain('A city from the list brings its own time zone.');
	});
});

describe('How Virtues looks', () => {
	it('offers Light, Dark and Match this device, and saves the one picked', async () => {
		await open();

		const themes = radios('appearance');
		expect(themes.map((r) => r.textContent?.trim())).toEqual(['Light', 'Dark', 'Match this device']);
		expect(themes[0].getAttribute('aria-checked')).toBe('true');
		expect(themes.map((r) => r.tabIndex)).toEqual([0, -1, -1]);

		pick(themes[1]);
		expect(theme.setTheme).toHaveBeenCalledWith('asgard');
	});

	it('offers None, the drawn styles and each style the server has or can download, and downloads a new one when picked', async () => {
		await open();

		expect(background.start).toHaveBeenCalled();
		expect(controls.readStyles).toHaveBeenCalled();
		const choices = radios('background');
		expect(choices.map((r) => r.value)).toEqual(['plain', 'dots', 'watercolors', 'photographs', 'paintings']);
		expect(text()).toContain('29 MB to download');
		expect(text()).toContain('Your server downloads a style once, when you pick it.');

		pick(choices[1]);
		expect(background.set).toHaveBeenCalledWith('dots');

		pick(choices[2]);
		expect(background.set).toHaveBeenCalledWith('watercolors');

		pick(choices[3]);
		expect(controls.startDownload).toHaveBeenCalledWith('photographs');

		pick(choices[0]);
		expect(background.set).toHaveBeenCalledWith('plain');
	});

	it('gives the background group a tab stop before anything is picked', async () => {
		await open();

		const choices = radios('background');
		expect(choices.some(pressed)).toBe(false);
		expect(choices.map((r) => r.tabIndex)).toEqual([0, -1, -1, -1, -1]);
	});

	it('moves focus with the arrows and picks nothing, so arrowing past a style downloads nothing', async () => {
		await open();

		const group = target.querySelector<HTMLElement>('[aria-labelledby="you-background"]')!;
		const choices = radios('background');
		choices[0].focus();
		for (let i = 0; i < 4; i++) {
			group.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
			flushSync();
		}
		expect(document.activeElement).toBe(choices[4]);
		group.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
		expect(document.activeElement).toBe(choices[0]);
		expect(controls.startDownload).not.toHaveBeenCalled();
		expect(background.set).not.toHaveBeenCalled();
		expect(choices.some(pressed)).toBe(false);
	});

	it('lets the latest pick win when an earlier download finishes first', async () => {
		// As backgrounds/controls `download` does: once installed, the style
		// becomes the setting if the setting hasn't changed since it started.
		const finish = new Map<string, () => Promise<void>>();
		controls.startDownload.mockImplementation(
			(style: string) =>
				new Promise<void>((resolve) => {
					const atStart = background.setting;
					finish.set(style, async () => {
						if (background.setting === atStart) await background.set(style);
						resolve();
					});
				}),
		);
		await open();

		pick(radios('background')[3]); // Photographs
		pick(radios('background')[4]); // Oil paintings, while Photographs downloads
		expect(pressed(radios('background')[4])).toBe(true);

		await finish.get('photographs')!();
		await settle();
		// Photographs landed first, but it is no longer wanted: the setting goes back.
		expect(background.set.mock.calls.map((c) => c[0])).toEqual(['photographs', '']);
		expect(radios('background')[4].getAttribute('aria-pressed')).toBe('true');
		expect(text()).toContain('Your server is downloading Oil paintings.');

		await finish.get('paintings')!();
		await settle();
		expect(background.setting).toBe('paintings');
	});

	it('applies a style picked, then None, then the style again while its first download runs', async () => {
		// As backgrounds/controls: a second start while a style downloads
		// returns at once, and the download applies the style only if the
		// setting hasn't changed since it started.
		let finish: () => Promise<void> = async () => {};
		controls.startDownload.mockImplementation(async (style: string) => {
			if (background.installing[style]) return;
			background.installing = { ...background.installing, [style]: { received_bytes: 0, total_bytes: 1 } };
			const atStart = background.setting;
			await new Promise<void>((resolve) => {
				finish = async () => {
					background.installing = {};
					background.styles = [...background.styles, { style, title: 'Photographs', collections: [] }];
					if (background.setting === atStart) await background.set(style);
					resolve();
				};
			});
		});
		await open();

		pick(radios('background')[3]); // Photographs
		pick(radios('background')[0]); // None
		pick(radios('background')[3]); // Photographs again
		expect(controls.startDownload).toHaveBeenCalledTimes(2);

		await finish();
		await settle();
		expect(background.setting).toBe('photographs');
		expect(pressed(radios('background')[3])).toBe(true);
		expect(text()).not.toContain('Your server is downloading');
	});

	it('is a group of toggle buttons whose tab stop follows focus', async () => {
		background.setting = 'watercolors';
		await open();

		const group = target.querySelector<HTMLElement>('[aria-labelledby="you-background"]')!;
		expect(group.getAttribute('role')).toBe('group');
		const choices = radios('background');
		expect(choices.map((r) => r.tabIndex)).toEqual([-1, -1, 0, -1, -1]);
		choices[2].focus();
		group.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
		flushSync();
		expect(document.activeElement).toBe(choices[3]);
		expect(choices.map((r) => r.tabIndex)).toEqual([-1, -1, -1, 0, -1]);
		expect(pressed(choices[2])).toBe(true);
		expect(controls.startDownload).not.toHaveBeenCalled();
	});
});

describe('The preview', () => {
	it('greets you by the name typed, signed by the assistant, and says when the day starts at home', async () => {
		await open();

		const window = target.querySelector<HTMLElement>('[role="img"][data-theme]')!;
		expect(window.getAttribute('data-theme')).toBe('oxford');
		expect(window.getAttribute('aria-label')).toMatch(/Sol says: (Good (morning|afternoon|evening), Nick\.|Hello, Nick\.)$/);
		expect(text()).toContain('Your server starts each new day at midnight in Lisbon.');

		const [assistant, you] = inputs();
		type(you, 'David');
		type(assistant, 'Ada');
		expect(window.getAttribute('aria-label')).toMatch(/Ada says: .*David\.$/);
		expect(window.textContent).toContain('Ask Ada');
		// It shows no invented events: only the greeting.
		expect(window.textContent).not.toMatch(/dinner|tonight/i);
	});

	it('paints the appearance picked', async () => {
		await open();

		pick(radios('appearance')[1]);
		expect(target.querySelector('[role="img"][data-theme]')?.getAttribute('data-theme')).toBe('asgard');
	});
});

describe('Continue', () => {
	it('is off until both names are in, and says what it waits for', async () => {
		await open();

		expect(go().disabled).toBe(false);
		type(inputs()[1], '');
		expect(go().disabled).toBe(true);
		expect(text()).toContain('Say what your assistant should call you.');
	});
});
