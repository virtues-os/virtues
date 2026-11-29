/**
 * The sentence Chats shows when a chat import fails (StepChats and
 * LocalAgentImport). The import's error carries the server's or the
 * importer's own text, so each case it is known to say is put in this
 * page's words, and anything else is logged and said as a general failure.
 */

/** What the file was meant to be: an export from a chat site, or an agent's
 *  own file (copied by the app or chosen by hand). */
export type ImportKind = 'export' | 'agent';

const CASES: { test: RegExp; say: Record<ImportKind, string> }[] = [
	{
		test: /still being read/i,
		say: {
			export: 'Your server is still reading another file. Add this one when it finishes.',
			agent: 'Your server is still reading another file. Try this one again when it finishes.',
		},
	},
	{
		test: /lost track of the import/i,
		say: {
			export: 'This page stopped following the import, but your server may still finish it. Come back in a few minutes to see.',
			agent: 'This page stopped following the import, but your server may still finish it. Come back in a few minutes to see.',
		},
	},
	{
		test: /has no chats in it/i,
		say: {
			export: 'This file has no chats in it. Use the zip that ChatGPT or Claude emails you, or the conversations.json inside it.',
			agent: 'This file has no chats in it. Group chats, scheduled runs and subagents are left out.',
		},
	},
	{
		test: /not a chat export/i,
		say: {
			export: 'This file is not a chat export. Use the zip that ChatGPT or Claude emails you.',
			// A server older than the agent imports says this of every agent
			// file, the right one too. It is also the server's answer to a
			// wrong file, so the sentence names both causes.
			agent:
				"Your server couldn't read this as the agent's chat file. Check it's the file named above. If it is, update your server, then try again.",
		},
	},
	{
		test: /damaged|could not be (read|opened)/i,
		say: {
			export: "Your server couldn't read this file. Download the export again and retry.",
			agent: "Your server couldn't read this file. Copy it again and retry.",
		},
	},
];

/** The sentence for a failed import. Unknown text goes to the console. */
export function importErrorLine(e: unknown, kind: ImportKind): string {
	const raw = e instanceof Error ? e.message : typeof e === 'string' ? e : '';
	const known = CASES.find((c) => c.test.test(raw));
	if (known) return known.say[kind];
	console.error('[setup] a chat import failed', e);
	return "Your server couldn't bring in this file. Check your connection and try again.";
}
