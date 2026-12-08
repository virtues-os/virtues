/**
 * A project's story: the written account your server keeps as the project's
 * article (API 23, `api::wiki_maintainer::project_story`).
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
 * lost a sentence you wrote.
 */
export type StoryOutcome = 'wrote' | 'nothing' | 'no_records' | 'revised' | 'unchanged' | 'refused';

/** GET /api/projects/:id/story — the story, or null when the project has none. */
export function getProjectStory(id: string): Promise<ProjectStory | null> {
	return apiGet<{ story: ProjectStory | null }>(`/projects/${encodeURIComponent(id)}/story`).then((r) => r.story);
}

/** POST /api/projects/:id/story — write it now, or revise the one the project has. It answers when your server has finished, which takes a model call. */
export function writeProjectStory(id: string): Promise<{ outcome: StoryOutcome; story: ProjectStory | null }> {
	return apiSend('POST', `/projects/${encodeURIComponent(id)}/story`);
}
