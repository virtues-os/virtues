/**
 * A skill's settings on its page: one field per setting, each saved the
 * moment it changes, an empty field returning to the default, and a
 * required setting with no value saying the skill waits for it.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import type { Skill } from '$lib/api/client';

const patchSkill = vi.fn();

vi.mock('$lib/api/client', () => ({
	patchSkill: (...args: unknown[]) => patchSkill(...args),
	getSkillSource: vi.fn(async () => ({ files: [], origin: 'shipped' })),
	getSkillSourceFile: vi.fn(async () => ''),
	forkSkill: vi.fn()
}));

const { default: SkillSettings } = await import('./SkillSettings.svelte');

function skill(over: Partial<Skill> = {}): Skill {
	return {
		id: 'trip-notes',
		name: 'Trip notes',
		owner: 'ai',
		agent: 'List {{items}} things to do in {{city}}.',
		schedule: null,
		memory: null,
		triggers: ['manual'],
		until: null,
		archived_at: null,
		settings: [
			{ name: 'items', type: 'number', min: 1, max: 10, default: 3, value: null, required: false, missing: false },
			{ name: 'city', type: 'text', default: null, value: null, required: true, missing: true },
			{ name: 'units', type: 'choice', options: ['metric', 'imperial'], default: 'metric', value: null, required: false, missing: false }
		],
		...over
	} as Skill;
}

let target: HTMLElement;
let mounted: ReturnType<typeof mount> | null = null;

function open(action: Skill) {
	mounted = mount(SkillSettings, { target, props: { action, onRenamed: vi.fn() } });
	flushSync();
}

function field(label: string): HTMLInputElement {
	const name = [...target.querySelectorAll('.setting .label')].find((n) => n.textContent === label)!;
	return target.querySelector<HTMLInputElement>(`[aria-labelledby="${name.id}"]`)!;
}

function change(input: HTMLInputElement, value: string) {
	input.value = value;
	input.dispatchEvent(new Event('change', { bubbles: true }));
	flushSync();
}

beforeEach(() => {
	target = document.createElement('div');
	document.body.appendChild(target);
	patchSkill.mockReset();
	patchSkill.mockImplementation(async () => skill());
});

afterEach(() => {
	if (mounted) unmount(mounted);
	mounted = null;
	target.remove();
});

describe('skill settings', () => {
	it('shows each setting with its default and what it needs', () => {
		open(skill());
		expect(field('Items').placeholder).toBe('3');
		expect(target.textContent).toContain('Empty uses the default, 3.');
		expect(target.textContent).toContain('It needs a value before it can run.');
		expect(target.querySelector('[role="radiogroup"]')).not.toBeNull();
	});

	it('saves a number the moment it changes', async () => {
		open(skill());
		change(field('Items'), '7');
		await tick();
		expect(patchSkill).toHaveBeenCalledWith('trip-notes', { settings: { items: 7 } });
	});

	it('saves an empty field as a return to the default', async () => {
		const set = skill();
		set.settings![1] = { ...set.settings![1], value: 'Elmridge', missing: false } as never;
		open(set);
		change(field('City'), '  ');
		await tick();
		expect(patchSkill).toHaveBeenCalledWith('trip-notes', { settings: { city: null } });
	});

	it('saves a choice when another is picked', async () => {
		open(skill());
		const imperial = [...target.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find((b) => b.textContent?.includes('Imperial'))!;
		imperial.click();
		await tick();
		expect(patchSkill).toHaveBeenCalledWith('trip-notes', { settings: { units: 'imperial' } });
	});

	it('shows what the server refused', async () => {
		patchSkill.mockImplementation(async () => {
			throw new Error('`items` was not saved, because 40 is outside 1 to 10.');
		});
		open(skill());
		change(field('Items'), '40');
		await tick();
		await tick();
		expect(target.textContent).toContain('40 is outside 1 to 10');
	});

	// A skill nothing starts: the page is its text, with Save and the way
	// back to what ships, and none of the fields about running.
	it('shows only the text of a skill nothing starts', async () => {
		const voice = skill({ id: 'voice', name: 'Voice', owner: 'system', agent: 'Speak plainly.', triggers: [], settings: [], has_override: true } as Partial<Skill>);
		patchSkill.mockImplementation(async (_id: string, patch: { agent?: string; reset?: boolean }) =>
			patch.reset ? { ...voice, has_override: false } : { ...voice, agent: patch.agent }
		);
		mounted = mount(SkillSettings, { target, props: { action: voice, onRenamed: vi.fn(), textOnly: true } });
		flushSync();

		expect(target.querySelectorAll('input').length).toBe(0);
		const texts = target.querySelectorAll('textarea');
		expect(texts.length).toBe(1);
		expect(texts[0].getAttribute('aria-label')).toBe('Voice, its text');
		expect(texts[0].value).toBe('Speak plainly.');
		for (const gone of ['Schedule', 'What wakes it', 'Lifecycle', 'Notes it keeps', 'Source', 'each run']) {
			expect(target.textContent).not.toContain(gone);
		}
		expect(target.textContent).toContain("You've changed this text.");

		texts[0].value = 'Speak slowly.';
		texts[0].dispatchEvent(new Event('input', { bubbles: true }));
		flushSync();
		[...target.querySelectorAll('button')].find((b) => b.textContent?.includes('Save changes'))!.click();
		await tick();
		expect(patchSkill).toHaveBeenCalledWith('voice', { agent: 'Speak slowly.' });

		[...target.querySelectorAll('button')].find((b) => b.textContent?.includes('Use the version that ships'))!.click();
		await tick();
		expect(patchSkill).toHaveBeenCalledWith('voice', { reset: true });
	});
});
