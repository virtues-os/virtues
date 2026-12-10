/**
 * Copy text to the clipboard. Every copy in the app goes through here, so
 * each one sounds the same: copying changes nothing on screen, and the cue
 * is how you know it worked. Throws what the browser throws, so a caller
 * can say the copy failed.
 */
import { playSound } from '$lib/utils/sounds';

export async function copyText(text: string): Promise<void> {
	await navigator.clipboard.writeText(text);
	playSound('success', { emphasis: 'subtle' });
}
