/**
 * Meet the assistant: its name, what you are called and where home is are
 * saved with Read my week, and the line under home says when your server's
 * day starts. What you are called and home start from your server's
 * guesses, each saying where it came from. Meet yourself, which reads your
 * week, is the next step.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';

const api = vi.hoisted(() => ({
	updateAssistantProfile: vi.fn(async () => {}),
	updateProfile: vi.fn(async () => {}),
	getSetupGuesses: vi.fn(async (): Promise<unknown> => ({ name: null, home: null })),
}));
vi.mock('$lib/api/client', async (orig) => ({ ...(await orig()), ...api }));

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
const inputs = () => [...target.querySelectorAll<HTMLInputElement>('form#names input')];
/** The fields, in the order the step shows them. */
const assistant = () => inputs()[0];
const you = () => inputs()[1];
const city = () => inputs()[2];
const go = () => target.querySelector<HTMLButtonElement>('button[form="names"]')!;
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
/** Sets the time zone this device's clock reports, so a test does not depend
 *  on the machine it runs on. CI runs in UTC. */
function clockZone(timeZone: string) {
	const real = Intl.DateTimeFormat.prototype.resolvedOptions;
	return vi
		.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions')
		.mockImplementation(function (this: Intl.DateTimeFormat) {
			return { ...real.call(this), timeZone };
		});
}

beforeEach(() => {
	vi.clearAllMocks();
	fakeSetup.assistantName = 'Sol';
	fakeSetup.profile = { preferred_name: 'Nick', home_city: 'Lisbon', home_timezone: 'Europe/Lisbon' };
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
		type(assistant(), '  Ada ');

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
		type(city(), 'Chicago');

		expect(target.querySelector('#you-zone')?.textContent).toContain('America/Chicago');
		expect(text()).toContain('Your server starts each new day at midnight in Chicago.');
		await submit();
		expect(api.updateProfile).toHaveBeenCalledWith(
			expect.objectContaining({ home_timezone: 'America/Chicago', home_city: 'Chicago' }),
		);
	});

	it('clears the saved city when the field is emptied', async () => {
		await open();
		type(city(), '  ');

		await submit();
		expect(api.updateProfile).toHaveBeenCalledWith(expect.objectContaining({ home_city: '' }));
	});

	it('keeps a city the list lacks on the zone already chosen', async () => {
		await open();
		type(city(), 'Sintra');

		expect(target.querySelector('#you-zone')?.textContent).toContain('Europe/Lisbon');
		expect(text()).toContain('Your server starts each new day at midnight in Sintra.');
	});

	it('says a city guessed from the saved zone was guessed, until you type one', async () => {
		fakeSetup.profile = { preferred_name: 'Nick', home_city: null, home_timezone: 'America/Chicago' };
		await open();

		expect(city().value).toBe('Chicago');
		expect(text()).toContain('Guessed from the time zone your server has saved.');
		type(city(), 'Austin');
		expect(text()).not.toContain('Guessed from');
		expect(text()).toContain('A city from the list brings its own time zone.');
	});
});

describe('The assistant', () => {
	it('names the assistant in the labels as it is typed', async () => {
		await open();

		expect(target.querySelector('h1')?.textContent).toBe('Meet Sol');
		type(assistant(), 'Ada');
		expect(target.querySelector('h1')?.textContent).toBe('Meet Ada');
		expect(text()).toContain('What Ada calls you');
		expect(text()).toContain('What Ada says first');
		expect(text()).toContain('Ada it is. You can change it later in Settings.');
	});
});

describe('What your server guessed', () => {
	beforeEach(() => {
		fakeSetup.profile = { preferred_name: null, home_city: null, home_timezone: null };
		api.getSetupGuesses.mockResolvedValue({
			name: { value: 'Nick', from: 'mail' },
			home: { city: 'Lisbon', zone: 'Europe/Lisbon', from: 'places' },
		});
	});

	it('fills what you are called and home, and says where each came from', async () => {
		await open();

		expect(you().value).toBe('Nick');
		expect(city().value).toBe('Lisbon');
		expect(target.querySelector('#you-zone')?.textContent).toContain('Europe/Lisbon');
		expect(text()).toContain('From the mail you send');
		expect(text()).toContain("From your phone's places");
		expect(text()).toContain('Your server starts each new day at midnight in Lisbon.');
	});

	it('stops saying where a value came from once you change it', async () => {
		await open();

		type(you(), 'Nico');
		type(city(), 'Porto');
		expect(text()).not.toContain('From the mail you send');
		expect(text()).not.toContain("From your phone's places");
	});

	it('keeps what is already saved over a guess', async () => {
		fakeSetup.profile = { preferred_name: 'Nicholas', home_city: 'Madrid', home_timezone: 'Europe/Madrid' };
		await open();

		expect(you().value).toBe('Nicholas');
		expect(city().value).toBe('Madrid');
		expect(text()).not.toContain('From ');
	});

	it('fills nothing it was not given on an older server', async () => {
		api.getSetupGuesses.mockRejectedValue(new Error('Not found'));
		const clock = clockZone('America/Chicago');
		try {
			await open();

			expect(you().value).toBe('');
			expect(city().value).toBe('Chicago');
			expect(text()).toContain("'s clock.");
		} finally {
			clock.mockRestore();
		}
	});

	it('says nothing about the clock when the clock is UTC', async () => {
		api.getSetupGuesses.mockRejectedValue(new Error('Not found'));
		const clock = clockZone('UTC');
		try {
			await open();

			expect(text()).not.toContain('Guessed from');
			expect(text()).toContain('A city from the list brings its own time zone.');
		} finally {
			clock.mockRestore();
		}
	});

	it('shows what the assistant says first, to the name typed', async () => {
		await open();

		expect(target.querySelector('.you-say-line')?.textContent).toBe(
			"Hi Nick. I'll read your last week now and write each day down.",
		);
		type(you(), '');
		expect(target.querySelector('.you-say-line')?.textContent).toBe("Hi. I'll read your last week now and write each day down.");
	});
});

describe('Read my week', () => {
	it('is off until both names are in, and says what it waits for', async () => {
		await open();

		expect(go().disabled).toBe(false);
		type(you(), '');
		expect(go().disabled).toBe(true);
		expect(text()).toContain('Say what your assistant should call you.');
	});
});
