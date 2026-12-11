/**
 * The skills list, held once for every surface that shows it: the Skills
 * page, the Server tasks page in Settings, a skill's own page and the
 * sidebar's Recents. One copy, so no two of them disagree about whether
 * something is broken.
 */
import { listSkills, type Skill } from '$lib/api/client';
import { needsYou } from '$lib/skills/standing';
import { cameWithServer, inYours } from '$lib/skills/kind';

class SkillsStore {
	list = $state<Skill[]>([]);
	loaded = $state(false);
	error = $state<string | null>(null);
	private inflight: Promise<void> | null = null;

	/** What you set up (`inYours`), the ones that need you first, then by name. */
	mine = $derived(
		this.list
			.filter(inYours)
			.sort((a, b) => Number(needsYou(b)) - Number(needsYou(a)) || a.name.localeCompare(b.name))
	);

	/** The sites among them, which Recents lists. */
	sites = $derived(this.mine.filter((a) => a.kind === 'site'));

	/** The skills that came with your server (`cameWithServer`), by name. */
	shipped = $derived(this.list.filter(cameWithServer).sort((a, b) => a.name.localeCompare(b.name)));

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
