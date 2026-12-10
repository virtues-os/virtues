/**
 * What the row under the newest reply (ReplyFoot.svelte) reads from that
 * reply's parts: the next steps the assistant offered, the words to copy or
 * keep, and whether the reply can be asked for again.
 */

import { isShowOutput } from "$lib/components/chat/show/show";
import { toolName, type ToolPart } from "./toolPresentation";

export interface NextSteps {
	/** The pills' labels, the main one first. */
	options: string[];
	/**
	 * The question the labels answer, from a server whose `show` still sends
	 * one: its labels can be "Yes" and "Not now", which say nothing alone.
	 * TODO(2026-12-10): drop `question` once every supported server release
	 * sends next steps without a title (tools/show.rs).
	 */
	question: string | null;
}

/** The next steps a reply ends with, from its `show` choices call. */
export function nextSteps(parts: unknown[]): NextSteps | null {
	for (const part of [...(parts as ToolPart[])].reverse()) {
		if (part.type !== "tool-show" || part.state !== "output-available") continue;
		const out = part.output;
		if (!isShowOutput(out) || out.kind !== "choices") continue;
		const options = (out.options ?? []).filter((o) => typeof o === "string" && o.trim());
		if (options.length === 0) return null;
		return { options, question: out.title?.trim() || null };
	}
	return null;
}

/** The reply's own words, as the markdown the assistant wrote. */
export function replyMarkdown(parts: unknown[]): string {
	return (parts as { type: string; text?: string }[])
		.filter((p) => p.type === "text" && p.text)
		.map((p) => p.text)
		.join("\n\n")
		.trim();
}

/**
 * Tools that only read or think. Asking for a reply again runs the turn
 * again, tools included, so a reply that used any other tool (sent a
 * message, wrote a page, made a task, drove a browser) is not offered Try
 * again. A tool missing from this list is treated as one that writes.
 */
export const REPEATABLE_TOOLS = new Set([
	"think",
	"sql_query",
	"semantic_search",
	"web_search",
	"show",
	"use_skill",
	"get_page_content",
	"get_project_item",
	"read_asset",
	"offer_skill",
]);

/** Whether running this reply's turn again would repeat nothing but reading. */
export function canTryAgain(parts: unknown[]): boolean {
	return (parts as ToolPart[]).every((part) => {
		const isTool = part.type?.startsWith("tool-") || part.type === "dynamic-tool";
		return !isTool || REPEATABLE_TOOLS.has(toolName(part));
	});
}
