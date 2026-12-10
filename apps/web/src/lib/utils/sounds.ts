/**
 * The app's sounds: cuelume's Press theme, made in Web Audio when played, so
 * there are no audio files and nothing is fetched.
 *
 * A sound plays for something you aren't looking at, or for an action that
 * changes nothing on screen. What you can already see stays silent. So there
 * is no sound for typing, streaming, scrolling, hover, navigation, work the
 * server does on its own, or a count or goal crossing a line.
 *
 * Where each cue is used:
 *   - open / close: live voice starts and ends, dictation starts and stops;
 *   - ready:   a chat reply finished while the tab was hidden;
 *   - success: something was copied, and setup reached your server;
 *   - toggle:  a task was checked off;
 *   - tap:     something was deleted with an Undo offered;
 *   - select:  that Undo put it back;
 *   - error:   a reply you asked for failed.
 *
 * Every cue follows the Sounds switch (`stores/sounds`), except live voice's
 * open and close, which tell you when the microphone is on while your eyes
 * may be elsewhere.
 */
import { sounds } from '$lib/stores/sounds.svelte';

export type Cue = 'open' | 'close' | 'ready' | 'success' | 'toggle' | 'tap' | 'select' | 'error';

/** Quieter than cuelume's default: these sit under the work, not over it. */
const VOLUME = 0.6;

let engine: Promise<typeof import('cuelume') | null> | null = null;

function load(): Promise<typeof import('cuelume') | null> {
	engine ??= import('cuelume')
		.then((cuelume) => {
			cuelume.setTheme('press');
			cuelume.setVolume(VOLUME);
			return cuelume;
		})
		.catch(() => null);
	return engine;
}

/**
 * Play a cue. Never throws, and does nothing with the switch off (unless
 * `always`), on the server, or where the browser has no Web Audio.
 */
export function playSound(cue: Cue, options: { always?: boolean; emphasis?: 'subtle' | 'normal' | 'strong' } = {}): void {
	if (typeof window === 'undefined') return;
	if (!options.always && !sounds.on) return;
	void load().then((cuelume) => cuelume?.play(cue, { emphasis: options.emphasis }));
}
