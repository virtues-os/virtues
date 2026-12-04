/**
 * Where a task came from, as the last line of its description: "From" and a
 * link to the source. The task's page adds the line when it shows the
 * description and takes it off again before saving, so it is drawn from
 * `source_url` each time and never stored in `app_tasks.notes`. Deleting the
 * source clears `source_url`, and the line goes with it.
 */

/** The line, and whatever was typed after it on the same line. */
const SOURCE_LINE = /^(?:From )?\[.*?\]\(<?([^)<>]*)>?\)[ \t]*(.*)$/;

/** The line that links to `url`, named `title` when the source has a name. */
export function sourceLine(url: string, title?: string | null): string {
	const name = title?.trim().replace(/[[\]\\]/g, '\\$&');
	return name ? `From [${name}](${url})` : `[Where this came from](${url})`;
}

/**
 * `markdown` without the line that links to `url`, wherever it stands.
 * Text written under the line, or after it on the same line, is kept as
 * what you wrote; left in place it would store the line and draw a second.
 */
export function withoutSource(markdown: string, url: string | null | undefined): string {
	if (!url) return markdown;
	let found = false;
	const kept = markdown.split('\n').flatMap((line) => {
		const m = SOURCE_LINE.exec(line);
		if (m?.[1] !== url) return [line];
		found = true;
		return m[2] ? [m[2]] : [];
	});
	if (!found) return markdown;
	return kept
		.join('\n')
		.replace(/\n{3,}/g, '\n\n')
		.trim();
}

/** The description as the page shows it: what was written, then the source's line. */
export function withSource(notes: string | null | undefined, url: string | null | undefined, title?: string | null): string {
	const written = withoutSource(notes ?? '', url).trim();
	return [written, url ? sourceLine(url, title) : ''].filter(Boolean).join('\n\n');
}
