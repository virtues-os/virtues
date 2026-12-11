/**
 * Marks a label whose text does not fit with the class `clipped`, so its
 * styles can fade it out at its end, as a browser tab does. An ellipsis
 * spends three letters' room saying the same thing. The node's first child
 * element is the text's own line, which clips itself and so is the one that
 * overflows. Re-measured when the node resizes or the text it is given
 * changes.
 */
export function fadeWhenClipped(node: HTMLElement, _text: string) {
	const measure = () => {
		const text = node.firstElementChild as HTMLElement | null;
		node.classList.toggle('clipped', !!text && text.scrollWidth > text.clientWidth + 1);
	};
	const observer = new ResizeObserver(measure);
	observer.observe(node);
	measure();
	return {
		update: () => requestAnimationFrame(measure),
		destroy: () => observer.disconnect(),
	};
}
