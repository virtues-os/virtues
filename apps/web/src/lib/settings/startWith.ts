/**
 * What brings you to Virtues: Setup's Welcome question, "What brings you
 * here?", and its five answers. Welcome asks it (StepWelcome.svelte) and
 * Settings · Profile changes or clears it. The ids are the server's
 * `api::profile::StartWith`.
 *
 * The answer orders Meet yourself, the close of Setup (StepMeet.svelte). It
 * is not in the assistant's prompt; `api::profile::StartWith` says why.
 */
import type { Profile } from '$lib/api/client';

export type StartWith = NonNullable<Profile['start_with']>;

export interface StartWithChoice {
	id: StartWith;
	/** The answer, in the person's own voice. */
	title: string;
	/** One line on what that means in Virtues, in the same voice. */
	line: string;
}

export const START_WITH: readonly StartWithChoice[] = [
	{ id: 'insights', title: 'Insights about my life', line: "Patterns I wouldn't spot myself." },
	{
		id: 'days',
		title: 'A journal that writes itself',
		line: 'Each day written down from where I went, who I saw and what I did.',
	},
	{
		id: 'threads',
		title: 'A second brain that fills itself',
		line: "It knows what I'm in the middle of without me writing it down.",
	},
	{ id: 'numbers', title: 'Knowing my normal', line: 'My sleep, heart and spending, charted against my own history.' },
	{
		id: 'ownership',
		title: 'Owning my data outright',
		line: 'It lives on my own server. No company has it, not even Virtues.',
	},
];

export function isStartWith(s: unknown): s is StartWith {
	return typeof s === 'string' && START_WITH.some((c) => c.id === s);
}
