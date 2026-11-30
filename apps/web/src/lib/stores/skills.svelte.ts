/**
 * The skills list, held once for every surface that shows it: the Skills
 * table, the Home sidebar's list under Skills, and the problem badge on the
 * Home rail tile. Each used to fetch on its own, and three copies of one list
 * can disagree about whether something is broken.
 */
import { listSkills, type Skill } from '$lib/api/client';
import { needsYou } from '$lib/skills/standing';
import { inSitesDoor, isYours } from '$lib/skills/kind';

class SkillsStore {
	list = $state<Skill[]>([]);
	loaded = $state(false);
	error = $state<string | null>(null);
	private inflight: Promise<void> | null = null;

	/** Skills you made, newest problems first, then by name. The built-in and
	 *  source skills stay in Settings > Skills. */
	mine = $derived(
		this.list
			.filter((a) => isYours(a) && !a.archived_at)
			.sort((a, b) => Number(needsYou(b)) - Number(needsYou(a)) || a.name.localeCompare(b.name))
	);

	/** What the Sites door lists: the sites you set up (`inSitesDoor`). */
	sites = $derived(this.mine.filter(inSitesDoor));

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
