/**
 * The "Don't bring…" choices a message, an email or an invite offers in its
 * ⋯ menu and its row menu: from its person (or its sender, when your server
 * does not know them), for its project, and the whole kind. Each is a rule
 * your server keeps (`app_inbox_rules`); Settings lists them.
 */
import type { NewInboxRule, Waiting } from '$lib/api/client';

const WORDS: Record<Waiting['kind'], string> = { message: 'messages', email: 'mail', invite: 'invites' };
const KIND_ALL: Record<Waiting['kind'], string> = {
	message: "Don't bring messages waiting on a reply",
	email: "Don't bring mail waiting on a reply",
	invite: "Don't bring invites",
};

export interface DontBring {
	label: string;
	rule: NewInboxRule;
}

/**
 * The choices for one item, narrowest first. `projectName` names its project,
 * when it has one. Mail you asked to bring offers only its sender: a rule
 * for its project or the whole kind would not keep it out.
 */
export function dontBringChoices(w: Waiting, projectName: string | null): DontBring[] {
	const out: DontBring[] = [];
	const words = WORDS[w.kind];
	if (w.person_id) out.push({ label: `Don't bring ${words} from ${w.who}`, rule: { kind: w.kind, person_id: w.person_id } });
	else if (w.sender) out.push({ label: `Don't bring ${words} from ${w.who}`, rule: { kind: w.kind, sender: w.sender } });
	if (w.brought) return out;
	if (w.project_id && projectName) out.push({ label: `Don't bring ${words} for ${projectName}`, rule: { kind: w.kind, project_id: w.project_id } });
	out.push({ label: KIND_ALL[w.kind], rule: { kind: w.kind } });
	return out;
}
