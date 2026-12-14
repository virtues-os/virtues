/**
 * The skills list, held once for every surface that shows it: the Skills
 * page, the Server tasks page in Settings, a skill's own page and the
 * sidebar's Recents. One copy, so no two of them disagree about whether
 * something is broken.
 */
import { listSkills, type Skill } from '$lib/api/client';
import { cameWithServer, hasView, inYours } from '$lib/skills/kind';
import { shippedInOrder, yoursInOrder } from '$lib/skills/order';

class SkillsStore {
	list = $state<Skill[]>([]);
	loaded = $state(false);
	error = $state<string | null>(null);
	private inflight: Promise<void> | null = null;

	/** What you set up (`inYours`), in the Skills page's order (`yoursInOrder`). */
	mine = $derived(yoursInOrder(this.list.filter(inYours)));

	/** The ones among them that have a view, which the search list's recents hold. */
	withView = $derived(this.mine.filter(hasView));

	/** The skills that came with your server (`cameWithServer`), in the Skills page's order. */
	shipped = $derived(shippedInOrder(this.list.filter(cameWithServer)));

	/** Load, or join the load already in flight. */
	load(): Promise<void> {
		this.inflight ??= listSkills()
			.then((list) => {
				this.list = list;
				this.loaded = true;
				this.error = null;
			})
			.catch((e) => {
				this.error = e instanceof Error ? e.message : String(e);
			})
			.finally(() => {
				this.inflight = null;
			});
		return this.inflight;
	}
}

export const skillsStore = new SkillsStore();
