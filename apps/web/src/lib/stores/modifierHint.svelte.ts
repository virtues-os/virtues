/**
 * "Press ⌘ to see what the number keys do."
 *
 * Shows ⌘1 to ⌘7 on the sidebar's first seven pins while the accelerator is down,
 * so the shortcut is discoverable without a permanent badge.
 *
 * It waits HOLD_MS before showing, so the labels don't flash during
 * ordinary chords (⌘S, ⌘K, ⌘N all start with ⌘). Anyone who already knows
 * ⌘1 presses it before the wait ends and sees nothing; the hint is for
 * someone who holds ⌘ and looks. The moment a non-modifier key joins,
 * `#onKeydown` cancels the wait.
 *
 * The other guard is purity: only a bare accelerator
 * arms the hint. ⌘⇧4 holds ⌘ for as long as it takes to drag a screenshot
 * marquee, which is why the old badge kept turning up in screenshots of this
 * very app.
 */

import { isAppleKeyboard } from '$lib/utils/platform';

const HOLD_MS = 600;

class ModifierHintStore {
	visible = $state(false);
	#listening = false;
	#timer: ReturnType<typeof setTimeout> | undefined;

	start(): () => void {
		if (this.#listening || typeof window === 'undefined') return () => {};
		this.#listening = true;

		window.addEventListener('keydown', this.#onKeydown);
		window.addEventListener('keyup', this.#onKeyup);
		// Losing focus mid-hold would otherwise strand the labels on screen.
		window.addEventListener('blur', this.#cancel);

		return () => {
			window.removeEventListener('keydown', this.#onKeydown);
			window.removeEventListener('keyup', this.#onKeyup);
			window.removeEventListener('blur', this.#cancel);
			this.#cancel();
			this.#listening = false;
		};
	}

	#isAccel(e: KeyboardEvent): boolean {
		return isAppleKeyboard ? e.key === 'Meta' : e.key === 'Control';
	}

	#onKeydown = (e: KeyboardEvent) => {
		// Only a bare accelerator arms the hint. Once another key joins it the
		// user is mid-chord and has already decided what they want.
		if (!this.#isAccel(e)) {
			this.#cancel();
			return;
		}
		// ...and only a BARE one. Duration alone can't tell "thinking about
		// panes" apart from "using the OS": ⌘⇧4 holds ⌘ for as long as it takes
		// to drag a screenshot marquee, and ⌘⌥/⌘⌃ chords hold it too. Every one
		// of those was firing the hint, which is why it kept appearing in
		// screenshots of the app — the act of capturing one triggered it.
		if (e.shiftKey || e.altKey || (isAppleKeyboard ? e.ctrlKey : e.metaKey)) {
			this.#cancel();
			return;
		}
		// keydown repeats while a modifier is held; the guard makes that a no-op.
		if (this.visible || this.#timer) return;
		this.#timer = setTimeout(() => {
			this.#timer = undefined;
			this.visible = true;
		}, HOLD_MS);
	};

	#onKeyup = (e: KeyboardEvent) => {
		if (this.#isAccel(e)) this.#cancel();
	};

	#cancel = () => {
		clearTimeout(this.#timer);
		this.#timer = undefined;
		this.visible = false;
	};
}

export const modifierHint = new ModifierHintStore();
