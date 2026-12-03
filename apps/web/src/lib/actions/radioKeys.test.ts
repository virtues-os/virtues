// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from 'vitest';
import { radioKeys } from './radioKeys';

/** A radio group of buttons where a click checks the button, as the pages' card groups do. */
function group(names: string[], checked: string | null): { node: HTMLElement; picked: () => string | null; stop: () => void } {
	const node = document.createElement('div');
	node.setAttribute('role', 'radiogroup');
	for (const name of names) {
		const radio = document.createElement('button');
		radio.setAttribute('role', 'radio');
		radio.setAttribute('aria-checked', String(name === checked));
		radio.textContent = name;
		radio.addEventListener('click', () => {
			for (const other of node.querySelectorAll('[role="radio"]')) other.setAttribute('aria-checked', String(other === radio));
		});
		node.append(radio);
	}
	document.body.append(node);
	const action = radioKeys(node);
	return {
		node,
		picked: () => node.querySelector('[aria-checked="true"]')?.textContent ?? null,
		stop: () => action.destroy(),
	};
}

const press = (node: HTMLElement, key: string) => node.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
const tabStops = (node: HTMLElement) => Array.from(node.querySelectorAll('[tabindex="0"]')).map((r) => r.textContent);

afterEach(() => (document.body.innerHTML = ''));

describe('radioKeys', () => {
	it('makes the checked radio the one tab stop', () => {
		const g = group(['Light', 'Dark', 'System'], 'Dark');
		expect(tabStops(g.node)).toEqual(['Dark']);
		g.stop();
	});

	it('makes the first radio the tab stop when none is checked', () => {
		const g = group(['Light', 'Dark'], null);
		expect(tabStops(g.node)).toEqual(['Light']);
		g.stop();
	});

	it('picks the next radio on Right and the one before on Left, wrapping at the ends', () => {
		const g = group(['Light', 'Dark', 'System'], 'Dark');
		(g.node.children[1] as HTMLElement).focus();
		press(g.node, 'ArrowRight');
		expect(g.picked()).toBe('System');
		press(g.node, 'ArrowRight');
		expect(g.picked()).toBe('Light');
		press(g.node, 'ArrowLeft');
		expect(g.picked()).toBe('System');
		g.stop();
	});

	it('picks the first and the last on Home and End', () => {
		const g = group(['Light', 'Dark', 'System'], 'Dark');
		(g.node.children[1] as HTMLElement).focus();
		press(g.node, 'End');
		expect(g.picked()).toBe('System');
		press(g.node, 'Home');
		expect(g.picked()).toBe('Light');
		g.stop();
	});

	it('skips a radio that is off', () => {
		const g = group(['Light', 'Dark', 'System'], 'Light');
		g.node.children[1].setAttribute('aria-disabled', 'true');
		(g.node.children[0] as HTMLElement).focus();
		press(g.node, 'ArrowRight');
		expect(g.picked()).toBe('System');
		g.stop();
	});

	it('leaves other keys alone', () => {
		const g = group(['Light', 'Dark'], 'Light');
		(g.node.children[0] as HTMLElement).focus();
		press(g.node, 'a');
		expect(g.picked()).toBe('Light');
		g.stop();
	});
});
