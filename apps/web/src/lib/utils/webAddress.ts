/** Reading what a person typed as a web address. */

/** What someone typed in the address field, as an address: a site or a search. */
export function addressFor(text: string): string {
	const t = text.trim();
	if (!t) return '';
	if (/^about:/i.test(t)) return t;
	return siteAddress(t) ?? searchAddress(t);
}

/** A web search for `text`, even when it reads as an address. */
export function searchAddress(text: string): string {
	return `https://duckduckgo.com/?q=${encodeURIComponent(text.trim())}`;
}

/**
 * Domain endings a bare name must have to count as a site. A name like
 * `node.js` or `notes.txt` stays words: in the chat box it is a message.
 */
const ENDINGS = new Set(
	('com net org io dev app ai co edu gov me info xyz so gg tv fm ly to cc biz page site blog news ' +
		'uk us ca au nz de fr nl es it se no dk fi ch at be ie pt pl jp kr cn in br mx eu').split(' '),
);

/**
 * The page `text` names, when the whole of it is one address: `virtues.com`,
 * `https://…`, `localhost:5173`. Otherwise null, and the text is words.
 */
export function siteAddress(text: string): string | null {
	const t = plain(text);
	if (!t || /\s/.test(t)) return null;
	if (/^https?:\/\/[^\s/]+/i.test(t)) return t;
	if (/^localhost(:\d+)?(\/\S*)?$/i.test(t)) return `http://${t}`;
	const m = t.match(/^((?:[a-z0-9-]+\.)+([a-z]{2,}))(:\d+)?(\/\S*)?$/i);
	return m && ENDINGS.has(m[2].toLowerCase()) ? `https://${t}` : null;
}

/**
 * An address split for the address field: what comes before the site
 * (`https://www.`), the site, and the path after it. Words that are not an
 * address are all `host`, so they show in full ink.
 */
export function addressParts(text: string): { lead: string; host: string; rest: string } {
	const scheme = text.match(/^[a-z][a-z0-9+.-]*:\/\//i)?.[0] ?? '';
	if (!scheme && (/\s/.test(text) || !/[./:]/.test(text))) return { lead: '', host: text, rest: '' };
	const after = text.slice(scheme.length);
	const www = after.match(/^www\./i)?.[0] ?? '';
	const tail = after.slice(www.length);
	const end = tail.search(/[/?#]/);
	const host = end < 0 ? tail : tail.slice(0, end);
	return { lead: scheme + www, host, rest: end < 0 ? '' : tail.slice(end) };
}

/** The name a page goes by before it has a title: its site. */
export function siteOf(url: string): string {
	try {
		return new URL(url).host.replace(/^www\./, '') || url;
	} catch {
		return url;
	}
}

/**
 * The text a composer's Markdown stands for when it is one address: the
 * editor turns a typed `virtues.com` into a link (`[virtues.com](https://…)`
 * or `<https://…>`) and may escape its dots.
 */
function plain(markdown: string): string {
	const t = markdown.trim();
	const link = t.match(/^\[([^\]]+)\]\((\S+?)\)$/);
	if (link) return link[1].replace(/\\(.)/g, '$1');
	const auto = t.match(/^<(\S+)>$/);
	if (auto) return auto[1];
	return t.replace(/\\([.\-_/:])/g, '$1');
}
