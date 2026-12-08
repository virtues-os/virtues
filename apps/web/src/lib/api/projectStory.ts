/**
 * A project's story: the written account your server keeps as the project's
 * article (API 23, `api::wiki_maintainer::project_story`). From API 25 the
 * wiki maintainer writes it when you ask.
 */
import { apiGet, apiSend } from './client';

export interface ProjectStory {
	/** An abstract, then `## ` sections. Each sentence ends with links labelled `source` to the records it rests on. */
	text: string;
	/** The article's page, where its history is. */
	page_id: string;
	updated_at: string;
}

/**
 * What asking for a story came to. For a project with no story: `wrote`,
 * `nothing` (no step to write about yet) or `no_records`. For one with a
 * story: `revised`, `unchanged`, or `refused` when the revision would have
 * lost a sentence you wrote. A server at API 23 answers `exists` there and
 * leaves the story as it is.
 */
export type StoryOutcome = 'wrote' | 'nothing' | 'no_records' | 'revised' | 'unchanged' | 'refused' | 'exists';

/** GET /api/projects/:id/story — the story, or null when the project has none. */
export function getProjectStory(id: string): Promise<ProjectStory | null> {
	return getProjectStoryState(id).then((r) => r.story);
}

/**
 * GET /api/projects/:id/story with `asking` (API 25): true while a request for
 * the story waits for the wiki maintainer or one of its runs is going. A
 * server before 25 sends no `asking`, which reads as false.
 */
export function getProjectStoryState(id: string): Promise<{ story: ProjectStory | null; asking: boolean }> {
	return apiGet<{ story: ProjectStory | null; asking?: boolean }>(`/projects/${encodeURIComponent(id)}/story`).then(
		(r) => ({ story: r.story, asking: r.asking ?? false })
	);
}

/**
 * POST /api/projects/:id/story. From API 25 it asks the wiki maintainer and
 * answers `{ requested: true }` at once; ask for the story until `asking` is
 * false. Before 25 it answers when your server has finished, with `outcome`.
 */
export function writeProjectStory(
	id: string
): Promise<{ requested: true } | { outcome: StoryOutcome; story: ProjectStory | null }> {
	return apiSend('POST', `/projects/${encodeURIComponent(id)}/story`);
}
