/**
 * The pages every server makes for its owner once (virtues-core
 * `api/default_pages.rs`), such as the founder's letter. Each is an ordinary
 * page the owner can edit or delete; the server never makes one again.
 */
import { ApiError, apiGet } from './client';

/** The stable names the server makes default pages under. */
export type DefaultPageKey = 'founders_letter' | 'about_virtues';

/** A default page that still exists. `title` is its title now. */
export interface DefaultPage {
	key: DefaultPageKey | (string & {});
	page_id: string;
	title: string;
}

/** `GET /api/default-pages`: the default pages that still exist, in the
 *  order the server made them. A deleted one is left out. A server older
 *  than default pages has no such route and answers 404, which means it
 *  made none, so that reads as an empty list. */
export async function listDefaultPages(): Promise<DefaultPage[]> {
	try {
		return await apiGet<DefaultPage[]>('/default-pages');
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) return [];
		throw e;
	}
}

/** The default page made under `key`, or null when it was deleted or this
 *  server has not made it (including a server older than default pages). */
export async function findDefaultPage(key: DefaultPageKey): Promise<DefaultPage | null> {
	return (await listDefaultPages()).find((p) => p.key === key) ?? null;
}
