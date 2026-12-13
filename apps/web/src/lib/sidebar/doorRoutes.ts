/**
 * Where each sidebar door opens. The doors themselves, their names and
 * glyphs, are `sidebarDoors`; the top strip (TabStrip) shows them as tabs at
 * these routes.
 *
 * TODO(2026-12-12): migrate SidebarRail's `DOORS` map and newActions'
 * `PLACES` routes onto this one. Both files held other uncommitted work when
 * this was written.
 */
import type { DoorId } from '$lib/stores/sidebarDoors.svelte';
import { SKILLS_ROUTE } from '$lib/skills/routes';

export const DOOR_ROUTES: Readonly<Record<DoorId, string>> = {
	threads: '/inbox',
	wiki: '/wiki',
	skills: SKILLS_ROUTE,
};
