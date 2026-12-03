/**
 * Arrow keys for a radio group built from buttons: `use:radioKeys` on the
 * element with `role="radiogroup"`. Left and Up pick the radio before the
 * checked one, Right and Down the one after, wrapping at the ends, and Home
 * and End pick the first and the last. The checked radio is the group's one
 * tab stop, or the first when none is checked.
 *
 * Picking is a click on the radio, so the group needs no handler of its
 * own. Segmented has the same keys built in.
 */
export function radioKeys(node: HTMLElement): { destroy(): void } {
	const radios = () => Array.from(node.querySelectorAll<HTMLElement>('[role="radio"]:not([disabled]):not([aria-disabled="true"])'));

	/** Keep one tab stop: the checked radio, or the first. */
	function sync(): void {
		const all = radios();
		const stop = all.find((r) => r.getAttribute('aria-checked') === 'true') ?? all[0];
		for (const r of all) {
			const tabindex = r === stop ? '0' : '-1';
			if (r.getAttribute('tabindex') !== tabindex) r.setAttribute('tabindex', tabindex);
		}
	}

	function onkeydown(e: KeyboardEvent): void {
		const all = radios();
		if (!all.length) return;
		const at = all.indexOf(document.activeElement as HTMLElement);
		let next: number;
		if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = at < 0 ? 0 : (at + 1) % all.length;
		else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = at < 0 ? all.length - 1 : (at - 1 + all.length) % all.length;
		else if (e.key === 'Home') next = 0;
		else if (e.key === 'End') next = all.length - 1;
		else return;
		e.preventDefault();
		all[next].focus();
		all[next].click();
	}

	// The radios and the checked one change as the page does.
	const observer = new MutationObserver(sync);
	observer.observe(node, { subtree: true, childList: true, attributes: true, attributeFilter: ['aria-checked', 'disabled', 'aria-disabled'] });
	node.addEventListener('keydown', onkeydown);
	sync();

	return {
		destroy() {
			observer.disconnect();
			node.removeEventListener('keydown', onkeydown);
		},
	};
}
