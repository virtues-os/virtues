/*
	The routing decisions of /onboarding, kept out of +page.svelte so they can
	be tested without mounting the page and every step it imports. The page
	does the navigating; these say where to.
*/
import type { SetupStepId } from '$lib/components/setup/setup.svelte';

/**
 * The step after `from`. Setup passes over steps already done: in the web app
 * Server always is, and AI connected before pairing is too. Walking it again
 * from Settings (`replay`) shows every step in order, done or not, except
 * Server, which a paired device has nothing to do on. Null when nothing is
 * left, and Setup closes.
 */
export function nextStep(
	steps: { id: SetupStepId; status: string }[],
	from: SetupStepId,
	replay: boolean,
): SetupStepId | null {
	const after = steps.slice(steps.findIndex((s) => s.id === from) + 1);
	const next = replay ? after.find((s) => s.id !== 'server') : after.find((s) => s.status !== 'done');
	return next?.id ?? null;
}

/** Where bare `/onboarding` begins: the step Setup picks up at (the first
 *  still open, else the first set aside), or the close when there is none. */
export function startAt(resumeAt: SetupStepId | null): { to: string } | 'finish' {
	return resumeAt ? { to: `/onboarding/${resumeAt}` } : 'finish';
}

/**
 * Where a step in the URL that can't be shown goes, or null when it can.
 * An unknown step goes to bare `/onboarding`, which begins where Setup
 * stands. A known step that can't be entered yet goes to where Setup
 * stands. `resumeAt` is null only once every step is settled, and then
 * Your AI is the step every later one waits on.
 */
export function redirectFor(
	param: string | null,
	current: { reachable: boolean } | null,
	resumeAt: SetupStepId | null,
): string | null {
	if (param && !current) return '/onboarding';
	if (current && !current.reachable) return `/onboarding/${resumeAt ?? 'ai'}`;
	return null;
}

/**
 * Whether a navigation is the app's gate sending the close back here.
 * The page is reused, not remounted, so it has to notice this itself. Going
 * back in history is the person's own move, and leaving /onboarding is not a
 * bounce.
 */
export function isBounceBack(
	closing: boolean,
	nav: { type: string; to: { url: URL } | null },
): boolean {
	return closing && nav.type !== 'popstate' && !!nav.to?.url.pathname.startsWith('/onboarding');
}

/** After a bounce to bare `/onboarding`, the step to stand on. Null when the
 *  bounce landed on a step, or nothing is open: never the close again, which
 *  would loop. */
export function bounceTarget(step: SetupStepId | null, resumeAt: SetupStepId | null): string | null {
	return !step && resumeAt ? `/onboarding/${resumeAt}` : null;
}

/** The server answered the Setup read: it sent its state, or said it is too
 *  old to have one. Anything else is "Couldn't reach your server". */
export function serverAnswered(g: { loaded: boolean; state: unknown; unsupported: boolean }): boolean {
	return g.loaded && (!!g.state || g.unsupported);
}
