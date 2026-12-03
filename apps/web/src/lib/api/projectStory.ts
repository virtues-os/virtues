/**
 * A project's story: the written account your server keeps as the project's
 * article (API 23, `api::wiki_editor::project_story`).
 */
import { apiGet, apiSend } from './client';

export interface ProjectStory {
	/** An abstract, then `## ` sections. Each sentence ends with links labelled `source` to the records it rests on. */
	text: string;
	/** The article's page, where its history is. */
	page_id: string;
	updated_at: string;
}

/** What asking for a story came to. */
export type StoryOutcome = 'wrote' | 'exists' | 'nothing' | 'no_records';

/** GET /api/projects/:id/story — the story, or null when the project has none. */
export function getProjectStory(id: string): Promise<ProjectStory | null> {
	return apiGet<{ story: ProjectStory | null }>(`/projects/${encodeURIComponent(id)}/story`).then((r) => r.story);
}

/** POST /api/projects/:id/story — write it now. It answers when your server has finished, which takes a model call. */
export function writeProjectStory(id: string): Promise<{ outcome: StoryOutcome; story: ProjectStory | null }> {
	return apiSend('POST', `/projects/${encodeURIComponent(id)}/story`);
}
