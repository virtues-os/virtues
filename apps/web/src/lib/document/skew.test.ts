// @vitest-environment happy-dom
/**
 * Version skew: a client whose contract predates a node type, opening a
 * document that holds one. Tiptap's binding cannot build the node, and its
 * error path deletes the element from the SHARED document, for every client.
 *
 * This pins the hazard the contract version guard exists for. The page socket
 * (`virtues-core/src/server/yjs.rs`) takes the client's version as
 * `?contract=N`, refuses to bind a client below the document's, closes one
 * bound below a version the server raises, and refuses an update that changes
 * the version (`check_update` in `crates/virtues-document`). If this test
 * starts failing, the binding has changed how it treats unknown nodes;
 * re-measure before relaxing the guard.
 */

import { Editor } from '@tiptap/core';
import Collaboration from '@tiptap/extension-collaboration';
import { describe, expect, it } from 'vitest';
import * as Y from 'yjs';
import { contract } from './schema';
import { pageExtensions } from './page-bases';

const FUTURE_TYPE = 'pollWidget';

function paragraph(text: string): Y.XmlElement {
	const p = new Y.XmlElement('paragraph');
	const t = new Y.XmlText();
	t.insert(0, text);
	p.insert(0, [t]);
	return p;
}

function names(fragment: Y.XmlFragment): string[] {
	return fragment.toArray().map((n) => (n as Y.XmlElement).nodeName);
}

/** The nodes and marks version 2 added, which a version 1 client would delete. */
const SINCE_VERSION_ONE = { nodes: ['figure', 'footnote'], marks: ['veil'] };
/** The figure attributes version 3 added for a chart, which a version 2 client would drop. */
const SINCE_VERSION_TWO = { figure: ['chart', 'sql', 'data'] };

describe('contract version skew', () => {
	// Version 1 shipped (staging.97, mac 1.0.30): what an article holds was
	// added under version 2, so no version 1 client binds a page holding it.
	// Version 2 shipped too, and the chart figure is version 3. Version 3
	// shipped, and the name `site` for the block that was `applet` is version
	// 4. Version 4 shipped too, and the block's name `skillView` is version 5.
	it('the contract is version 5, for the name of the block a skill’s view sits in', () => {
		expect(contract.version).toBe(5);
		expect(contract.nodes.skillView?.formerly).toEqual(['applet', 'site']);
		expect(contract.nodes.site).toBeUndefined();
		for (const name of SINCE_VERSION_ONE.nodes) expect(contract.nodes[name], name).toBeDefined();
		for (const name of SINCE_VERSION_ONE.marks) expect(contract.marks[name], name).toBeDefined();
		for (const attr of SINCE_VERSION_TWO.figure) expect(contract.nodes.figure?.attrs?.[attr], attr).toBeDefined();
	});

	it('an old client binding the document deletes what it cannot parse', () => {
		expect(contract.nodes[FUTURE_TYPE], `${FUTURE_TYPE} must stay outside the contract`).toBeUndefined();

		const ydoc = new Y.Doc();
		const fragment = ydoc.getXmlFragment(contract.fragment);
		const future = new Y.XmlElement(FUTURE_TYPE);
		future.setAttribute('question', 'Lunch?');
		fragment.insert(0, [paragraph('Before the widget.'), future, paragraph('After the widget.')]);
		expect(names(fragment)).toEqual(['paragraph', FUTURE_TYPE, 'paragraph']);

		const editor = new Editor({
			element: document.createElement('div'),
			extensions: [
				...pageExtensions(),
				Collaboration.configure({ document: ydoc, field: contract.fragment }),
			],
		});
		const after = names(fragment);
		editor.destroy();

		// The shared document lost the widget, not just this client's view.
		expect(after).toEqual(['paragraph', 'paragraph']);
	});
});
