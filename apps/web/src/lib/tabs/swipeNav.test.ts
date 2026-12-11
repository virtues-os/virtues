// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import { COMMIT_PX, mouseButtonDir, scrollsSideways, shortcutDir, swipeAxis, swipeProgress } from './swipeNav';

describe('swipeAxis', () => {
	it('waits until the fingers have moved', () => {
		expect(swipeAxis(3, 2)).toBeNull();
	});

	it('reads fingers to the right as back and to the left as forward', () => {
		expect(swipeAxis(20, 2)).toBe('back');
		expect(swipeAxis(-20, 2)).toBe('forward');
	});

	it('leaves a mostly vertical swipe to scrolling', () => {
		expect(swipeAxis(10, 12)).toBe('scroll');
	});
});

describe('swipeProgress', () => {
	it('reaches 1 at the commit distance and stops there', () => {
		expect(swipeProgress('back', COMMIT_PX / 2)).toBeCloseTo(0.5);
		expect(swipeProgress('back', COMMIT_PX * 3)).toBe(1);
	});

	it('counts travel the other way as none', () => {
		expect(swipeProgress('back', -40)).toBe(0);
		expect(swipeProgress('forward', -COMMIT_PX)).toBe(1);
	});
});

describe('scrollsSideways', () => {
	function scroller(scrollLeft: number): HTMLElement {
		const el = document.createElement('div');
		el.style.overflowX = 'auto';
		Object.defineProperty(el, 'scrollWidth', { value: 500 });
		Object.defineProperty(el, 'clientWidth', { value: 200 });
		el.scrollLeft = scrollLeft;
		Object.defineProperty(el, 'scrollLeft', { value: scrollLeft });
		document.body.append(el);
		return el;
	}

	it('gives the swipe to content that can still scroll that way', () => {
		const child = document.createElement('span');
		scroller(100).append(child);
		expect(scrollsSideways(child, 'back')).toBe(true);
		expect(scrollsSideways(child, 'forward')).toBe(true);
	});

	it('gives the swipe to the pane once the content is at its edge', () => {
		expect(scrollsSideways(scroller(0), 'back')).toBe(false);
		expect(scrollsSideways(scroller(300), 'forward')).toBe(false);
	});
});

describe('shortcutDir', () => {
	const press = (key: string, target: EventTarget, init: KeyboardEventInit = { metaKey: true }) => {
		let e!: KeyboardEvent;
		target.addEventListener('keydown', (ev) => (e = ev as KeyboardEvent), { once: true });
		target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, ...init }));
		return e;
	};

	it('maps ⌘[ and ⌘] to back and forward', () => {
		expect(shortcutDir(press('[', document.body))).toBe('back');
		expect(shortcutDir(press(']', document.body))).toBe('forward');
	});

	it('leaves the keys to a field being typed in', () => {
		const editor = document.createElement('div');
		editor.contentEditable = 'true';
		document.body.append(editor);
		expect(shortcutDir(press('[', editor))).toBeNull();
	});

	it('ignores other modifiers', () => {
		expect(shortcutDir(press('[', document.body, { metaKey: true, shiftKey: true }))).toBeNull();
	});
});

describe('mouseButtonDir', () => {
	it('maps the side buttons', () => {
		expect(mouseButtonDir(3)).toBe('back');
		expect(mouseButtonDir(4)).toBe('forward');
		expect(mouseButtonDir(0)).toBeNull();
	});
});
