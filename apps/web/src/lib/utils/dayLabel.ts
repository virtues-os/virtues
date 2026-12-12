/**
 * The day something happened, as a label: "Today", "Yesterday", a weekday
 * within the week, then a date. The sidebar's Earlier, the Browser's history
 * and Changed lately on the Settings page group rows under it.
 *
 * It has a module of its own so the sidebar, which is on screen at the first
 * paint, does not load the Settings page's wording with it.
 */
export function dayLabel(iso: string, now: Date = new Date()): string {
	const then = new Date(iso);
	const startOf = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
	const days = Math.round((startOf(now) - startOf(then)) / 86_400_000);
	if (days <= 0) return 'Today';
	if (days === 1) return 'Yesterday';
	if (days < 7) return then.toLocaleDateString(undefined, { weekday: 'long' });
	return then.toLocaleDateString(undefined, {
		month: 'long',
		day: 'numeric',
		...(then.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
	});
}
