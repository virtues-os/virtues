/**
 * The question the app asks before a skill or a task that came with your
 * server is turned off. Pages, search and answers read what these make, so
 * a slip on a switch stops more than the row it sits on. What you set up
 * yourself turns off at once, and turning anything on asks nothing.
 *
 * Every switch that turns one off goes through `mayTurnOff`: the Skills
 * page, a skill's own page, and a row on Server tasks.
 */
import type { Skill } from '$lib/api/client';
import { confirmAction, type ConfirmOptions } from '$lib/stores/dialog.svelte';
import { isServerTask, isYours, startsItself } from './kind';
import { sentence } from './standing';

type Asked = Pick<Skill, 'name' | 'kind' | 'description' | 'origin' | 'schedule' | 'triggers'> & { watch?: Skill['watch'] };

/**
 * The question for one skill or task. `slash` is the name `/` starts it by
 * in a chat, when it has one.
 */
export function turnOffQuestion(a: Asked, slash?: string): ConfirmOptions {
	const stays = 'What it already made stays. You can turn it back on at any time.';
	let stops: string;
	if (isServerTask(a)) {
		const does = a.description?.trim();
		stops = `${does ? `${sentence(does)} That stops` : 'It stops running'} while it is off, and the pages, search and answers that use it get nothing new.`;
	} else if (slash) {
		stops = `Your assistant stops using it, and /${slash} leaves the menu in a chat.`;
	} else if (startsItself(a)) {
		stops = 'It stops running on its own, and your assistant stops using it.';
	} else {
		stops = 'Your assistant stops using it.';
	}
	return {
		title: `Turn off ${a.name}?`,
		body: `${stops} ${stays}`,
		confirmLabel: 'Turn off',
		cancelLabel: 'Keep it on',
		danger: true,
	};
}

/** Whether to go ahead and turn it off: yes at once for one of yours, and your answer for one that came with your server. */
export async function mayTurnOff(a: Asked, slash?: string): Promise<boolean> {
	if (isYours(a)) return true;
	return confirmAction(turnOffQuestion(a, slash));
}
