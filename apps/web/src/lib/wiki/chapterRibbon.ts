/**
 * The chapters of a life as one band, each chapter as wide as its years.
 * The chapters room (ChaptersSection) and the wiki's front page (WikiFront)
 * both draw it.
 */
import type { ChapterApi } from './api';

/** The painting's hues, in an order that keeps neighbors apart. */
const HUES = ['yellow', 'emerald', 'indigo', 'rose', 'violet', 'orange', 'cyan', 'pink', 'purple'];

export interface RibbonSegment {
	id: string;
	/** The chapter's name with a capital first letter; empty for an unnamed stretch. */
	label: string;
	/** "2017 - 2022", or "2022 - now" for the chapter still going. */
	span: string;
	/** Its part of the whole band, 0 to 1. */
	share: number;
	/** A `--cat-<hue>` token name. */
	hue: string;
	named: boolean;
	ch: ChapterApi;
}

/** The owner's words with a capital first letter, for display only. */
export function shown(s: string | null | undefined): string {
	const t = (s ?? '').trim();
	return t ? t.charAt(0).toUpperCase() + t.slice(1) : '';
}

export function chapterStartMs(ch: ChapterApi): number {
	return new Date(ch.started_at).getTime();
}

export function chapterEndMs(ch: ChapterApi, nowMs: number): number {
	return ch.ended_at ? new Date(ch.ended_at).getTime() : nowMs;
}

export function chapterSpan(ch: ChapterApi): string {
	return `${ch.started_at.slice(0, 4)} - ${ch.ended_at ? ch.ended_at.slice(0, 4) : 'now'}`;
}

/** The band's segments, in the chapters' own order (oldest first). */
export function chapterRibbon(chapters: ChapterApi[], nowMs: number): RibbonSegment[] {
	if (!chapters.length) return [];
	const first = chapterStartMs(chapters[0]);
	const last = chapterEndMs(chapters[chapters.length - 1], nowMs);
	const total = Math.max(1, last - first);
	return chapters.map((ch, i) => ({
		id: ch.id,
		label: shown(ch.title),
		span: chapterSpan(ch),
		share: (chapterEndMs(ch, nowMs) - chapterStartMs(ch)) / total,
		hue: HUES[i % HUES.length],
		named: !!ch.title,
		ch,
	}));
}
