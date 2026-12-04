/**
 * Where a task came from, as the last line of its description: "From" and a
 * link to the source. The task's page adds the line when it shows the
 * description and takes it off again before saving, so it is drawn from
 * `source_url` each time and never stored in `app_tasks.notes`. Deleting the
 * source clears `source_url`, and the line goes with it.
 */

const SOURCE_LINE = /(?:^|\n+)From \[[^\n]*\]\(([^)\n]*)\)\s*$/;

/** The line that links to `url`, named `title` when the source has a name. */
export function sourceLine(url: string, title?: string | null): string {
	const name = (title?.trim() || 'where this came from').replace(/[[\]\\]/g, '\\$&');
	return `From [${name}](${url})`;
}

/** `markdown` without its last line, when that line is the link to `url`. */
export function withoutSource(markdown: string, url: string | null | undefined): string {
	const m = url ? SOURCE_LINE.exec(markdown) : null;
	return m && m[1].replace(/^<|>$/g, '') === url ? markdown.slice(0, m.index) : markdown;
}

/** The description as the page shows it: what was written, then the source's line. */
export function withSource(notes: string | null | undefined, url: string | null | undefined, title?: string | null): string {
	const written = withoutSource(notes ?? '', url).trim();
	return [written, url ? sourceLine(url, title) : ''].filter(Boolean).join('\n\n');
}
