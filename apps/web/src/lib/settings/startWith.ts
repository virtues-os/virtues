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
	/** One line on what that means in Virtues. */
	line: string;
	/** A Myna name, written out in full so scripts/myna-icons.mjs bundles it. */
	icon: string;
}

export const START_WITH: readonly StartWithChoice[] = [
	{ id: 'insights', title: 'Insights about my life', line: "Patterns I wouldn't spot myself.", icon: 'mynaui:eye' },
	{ id: 'days', title: 'My days, written', line: 'Every day, written from how I spent it.', icon: 'mynaui:file-text' },
	{
		id: 'threads',
		title: 'Keeping up with everything',
		line: "What I'm in the middle of, and what is next.",
		icon: 'mynaui:layers-three',
	},
	{ id: 'numbers', title: 'My own numbers', line: "Against what's normal for me.", icon: 'mynaui:chart-bar' },
	{ id: 'ownership', title: 'Taking my life back', line: 'My server keeps my data. Nobody sells it.', icon: 'mynaui:lock' },
];

export function isStartWith(s: unknown): s is StartWith {
	return typeof s === 'string' && START_WITH.some((c) => c.id === s);
}
