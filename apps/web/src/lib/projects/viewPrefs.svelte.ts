/**
 * How a project's page shows what is in it. Kept in this browser and shared
 * by every project, since it is a habit of the person and not a property of
 * one project: as lines or as icons, in what order, and whether finished
 * tasks are listed.
 */
export type ShowAs = 'lines' | 'icons';
/** Your order (new things on top), or newest first. The kind pills on the page do the grouping. */
export type Arrange = 'order' | 'recent';

/** Which kinds a project's page lists. This one is not kept: it is a look at one page, reset when you leave. */
export type ShowKind = 'all' | 'tasks' | 'pages' | 'files' | 'links' | 'chats' | 'records' | 'story';

const KEY = 'thread-view-prefs';

class ProjectViewPrefs {
	showAs = $state<ShowAs>('lines');
	arrange = $state<Arrange>('order');
	finished = $state(false);

	constructor() {
		try {
			const kept = JSON.parse(localStorage.getItem(KEY) ?? '{}');
			if (kept.showAs === 'icons') this.showAs = 'icons';
			if (kept.arrange === 'recent') this.arrange = 'recent';
			this.finished = kept.finished === true;
		} catch {
			// A private window keeps nothing; the defaults stand.
		}
	}

	set(change: { showAs?: ShowAs; arrange?: Arrange; finished?: boolean }) {
		if (change.showAs) this.showAs = change.showAs;
		if (change.arrange) this.arrange = change.arrange;
		if (change.finished !== undefined) this.finished = change.finished;
		try {
			localStorage.setItem(KEY, JSON.stringify({ showAs: this.showAs, arrange: this.arrange, finished: this.finished }));
		} catch {
			// Not kept in a private window; the page still follows the change.
		}
	}
}

export const projectViewPrefs = new ProjectViewPrefs();
