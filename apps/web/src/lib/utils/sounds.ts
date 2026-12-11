/**
 * The app's sounds: cuelume's Press theme, made in Web Audio when played, so
 * there are no audio files and nothing is fetched.
 *
 * A sound plays for something you aren't looking at, or for an action that
 * changes nothing on screen. What you can already see stays silent. So there
 * is no sound for typing, streaming, scrolling, hover, navigation, work the
 * server does on its own, or a count or goal crossing a line.
 *
 * Every cue follows the Sounds switch (`stores/sounds`), except the
 * microphone's on and off during live voice, which tell you when it is
 * listening while your eyes may be elsewhere.
 */
import type { PlayOptions, SoundName } from 'cuelume';
import { sounds } from '$lib/stores/sounds.svelte';

/**
 * Each cue the app plays, the cuelume sound behind it, and its level. The
 * levels bring the cues to about the same loudness: measured offline from
 * cuelume's own recipes, the loudest 50 ms of each sits near -34 dBFS, a
 * little louder for a reply that finished while you were away and for
 * setup reaching your server. Task done is the quietest sound in the theme
 * and plays at full level, about 4 dB under the rest.
 */
const CUES = {
	/** Live voice or dictation started listening. */
	'mic-on': { sound: 'open', volume: 0.7 },
	/** Live voice or dictation stopped listening. */
	'mic-off': { sound: 'close', volume: 0.62 },
	/** A chat reply finished while you were in another tab or app. */
	'reply-ready': { sound: 'ready', volume: 0.6 },
	/** A reply you asked for failed. */
	'reply-failed': { sound: 'error', volume: 0.55 },
	/** Something was copied. */
	copied: { sound: 'success', volume: 0.55, emphasis: 'subtle' },
	/** Setup reached your server. */
	connected: { sound: 'success', volume: 0.5, emphasis: 'strong' },
	/** A task was finished. */
	'task-done': { sound: 'toggle', volume: 1 },
	/** Something was deleted, with an Undo offered. */
	deleted: { sound: 'tap', volume: 0.9 },
	/** That Undo put it back. */
	restored: { sound: 'navigate', volume: 0.55, direction: 'back' },
} satisfies Record<string, PlayOptions & { sound: SoundName }>;

export type Cue = keyof typeof CUES;

let engine: Promise<typeof import('cuelume') | null> | null = null;

function load(): Promise<typeof import('cuelume') | null> {
	engine ??= import('cuelume')
		.then((cuelume) => {
			cuelume.setTheme('press');
			return cuelume;
		})
		.catch(() => null);
	return engine;
}

/**
 * Play a cue. Never throws, and does nothing with the switch off (unless
 * `always`), on the server, or where the browser has no Web Audio.
 */
export function playSound(cue: Cue, options: { always?: boolean } = {}): void {
	if (typeof window === 'undefined') return;
	if (!options.always && !sounds.on) return;
	const { sound, ...play } = CUES[cue];
	void load().then((cuelume) => cuelume?.play(sound, play));
}

/**
 * Browsers start a page's audio only from a click or a key press, and many
 * cues come later than that: a copy after the clipboard answers, a delete
 * after your server agrees, a reply that finishes in a hidden tab. If the
 * first cue of a visit came that way, it would be dropped. So audio starts
 * on the first press of the visit. The first press loads cuelume, and
 * cuelume starts audio on that press or the next one.
 */
if (typeof window !== 'undefined') {
	const prime = () => {
		window.removeEventListener('pointerdown', prime, true);
		window.removeEventListener('keydown', prime, true);
		if (sounds.on) void load().then((cuelume) => cuelume?.unlock());
	};
	window.addEventListener('pointerdown', prime, { capture: true, passive: true });
	window.addEventListener('keydown', prime, { capture: true, passive: true });
}
