/**
 * The mark each source and featured tool shows on the Sources page, and the
 * mark of each AI assistant whose chats Setup's Chats step brings in.
 *
 * A brand mark keeps its brand's color, because the mark is how people find a
 * service in a list. Marks that are black in their own brand (Notion, X) use
 * the text ink, so they stay visible in Dark (Notion, X, GitHub, Amazon, Slack). Sources without a brand mark
 * (devices, banks, past chats) fall back to the catalog's own icon in ink.
 *
 * The marks register here rather than in lib/icons.ts, so they load with the
 * Sources page instead of before the app's first paint. Notion is registered
 * there already, because pages outside Sources use it.
 */

import { addIcon } from '@iconify/svelte';
import siAmazon from '@iconify-icons/simple-icons/amazon';
import siDiscord from '@iconify-icons/simple-icons/discord';
import siGithub from '@iconify-icons/simple-icons/github';
import siGoogle from '@iconify-icons/simple-icons/google';
import siInstagram from '@iconify-icons/simple-icons/instagram';
import siClaude from '@iconify-icons/simple-icons/claude';
import siLinear from '@iconify-icons/simple-icons/linear';
import siOutlook from '@iconify-icons/simple-icons/microsoftoutlook';
import siOpenai from '@iconify-icons/simple-icons/openai';
import siSlack from '@iconify-icons/simple-icons/slack';
import siSpotify from '@iconify-icons/simple-icons/spotify';
import siStrava from '@iconify-icons/simple-icons/strava';
import siTodoist from '@iconify-icons/simple-icons/todoist';
import siX from '@iconify-icons/simple-icons/x';
import siYoutube from '@iconify-icons/simple-icons/youtube';
import { hermesAgentMark, openclawMark } from './agent-marks';

addIcon('simple-icons:amazon', siAmazon);
addIcon('simple-icons:claude', siClaude);
addIcon('simple-icons:discord', siDiscord);
addIcon('simple-icons:github', siGithub);
addIcon('simple-icons:google', siGoogle);
addIcon('simple-icons:instagram', siInstagram);
addIcon('simple-icons:linear', siLinear);
addIcon('simple-icons:microsoftoutlook', siOutlook);
addIcon('simple-icons:openai', siOpenai);
addIcon('simple-icons:slack', siSlack);
addIcon('simple-icons:spotify', siSpotify);
addIcon('simple-icons:strava', siStrava);
addIcon('simple-icons:todoist', siTodoist);
addIcon('simple-icons:x', siX);
addIcon('simple-icons:youtube', siYoutube);
addIcon('brand:hermes-agent', hermesAgentMark);
addIcon('brand:openclaw', openclawMark);

export interface Mark {
	icon: string;
	/** A CSS color. Absent means the text ink. */
	color?: string;
	/** A featured tool's line, used in place of the registry's description,
	 *  which is written by the publisher and often reads like an ad. */
	about?: string;
}

const SOURCE_MARKS: Record<string, Mark> = {
	amazon: { icon: 'simple-icons:amazon' },
	discord: { icon: 'simple-icons:discord', color: '#5865F2' },
	github: { icon: 'simple-icons:github' },
	google: { icon: 'simple-icons:google', color: '#4285F4' },
	instagram: { icon: 'simple-icons:instagram', color: '#E4405F' },
	notion: { icon: 'simple-icons:notion' },
	outlook: { icon: 'simple-icons:microsoftoutlook', color: '#0078D4' },
	slack: { icon: 'simple-icons:slack' },
	spotify: { icon: 'simple-icons:spotify', color: '#1DB954' },
	strava: { icon: 'simple-icons:strava', color: '#FC4C02' },
	x: { icon: 'simple-icons:x' },
	youtube: { icon: 'simple-icons:youtube', color: '#FF0000' }
};

/** Featured MCP servers, by registry name (`tools/connection_registry.rs`). */
const TOOL_MARKS: Record<string, Mark> = {
	'net.todoist/mcp': { icon: 'simple-icons:todoist', color: '#E44332', about: 'Adds and finishes tasks for you' },
	'app.linear/linear': { icon: 'simple-icons:linear', color: '#5E6AD2', about: 'Reads and files issues for you' }
};

/** The AI assistants on Setup's Chats step, by the provider the chat import
 *  writes. Hermes Agent and OpenClaw are not in Simple Icons; their marks
 *  come from their own projects (agent-marks.ts). OpenClaw's lobster keeps
 *  its own colors. */
const CHAT_MARKS: Record<string, Mark> = {
	chatgpt: { icon: 'simple-icons:openai' },
	claude: { icon: 'simple-icons:claude', color: '#D97757' },
	hermes: { icon: 'brand:hermes-agent' },
	openclaw: { icon: 'brand:openclaw' }
};

export function chatMark(provider: string): Mark {
	return CHAT_MARKS[provider] ?? { icon: 'mynaui:chat' };
}

export function sourceMark(id: string, catalogIcon: string | null): Mark {
	return SOURCE_MARKS[id] ?? { icon: catalogIcon ?? 'mynaui:power' };
}

export function toolMark(registry: string | null): Mark {
	return (registry && TOOL_MARKS[registry]) || { icon: 'mynaui:link' };
}
