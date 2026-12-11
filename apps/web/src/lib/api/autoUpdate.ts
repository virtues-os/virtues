/**
 * Automatic updates - the nightly pass (`virtues auto-update`, api/updates.rs).
 *
 * Rides the existing update endpoints: `GET /api/system/update` carries
 * `auto_update`, and `PUT /api/system/update/channel` takes `auto_update`
 * beside `channel`.
 */

import { apiSend } from '$lib/api/client';

/** The server's storage was too full to take a release (`NoSpace` in cli/update.rs). */
export interface NoSpace {
	/** The folder that is out of space. */
	path: string;
	need_mb: number;
	free_mb: number;
	/** The largest usual space users on that disk, largest first. Absent on older servers. */
	using?: { path: string; mb: number; what: string }[];
}

export interface AutoUpdateInstall {
	at: string;
	from: string;
	/** Release slot, `<tag>-<sha7>`. */
	to: string;
	ok: boolean;
	error: string | null;
	/** Absent on a server older than this field. */
	no_space?: NoSpace | null;
}

/** The last `virtues update` that failed, by hand or from the Install button. */
export interface UpdateFailed {
	at: string;
	error: string;
	no_space: NoSpace | null;
}

export interface AutoUpdateStatus {
	enabled: boolean;
	/** Local hour the nightly pass starts. */
	hour: number;
	checked_at: string | null;
	install: AutoUpdateInstall | null;
	/** Why the last pass stopped short, when it did. */
	problem: string | null;
	/** Absent on a server older than this field. */
	update_failed?: UpdateFailed | null;
	/** The same record under its old name, which every server that records
	 *  failures sends. */
	upgrade_failed?: UpdateFailed | null;
}

/** Absent on a server that predates automatic updates. */
export function autoUpdateOf(status: object | null): AutoUpdateStatus | null {
	return (status as { auto_update?: AutoUpdateStatus } | null)?.auto_update ?? null;
}

/** The command that updates this server by hand. A server from before the
 *  command was renamed sends nothing and only knows `virtues upgrade`. The
 *  iPhone app carries its own copy of this page, so it can be newer than the
 *  server it shows. */
export function updateCommandOf(status: object | null): string {
	return (status as { update_command?: string } | null)?.update_command ?? 'virtues upgrade';
}

/** A refusal throws the server's own reason, e.g. a state root it can't write. */
export async function setAutoUpdate(enabled: boolean): Promise<AutoUpdateStatus> {
	const body = await apiSend<{ auto_update?: AutoUpdateStatus }>('PUT', '/system/update/channel', {
		auto_update: enabled
	});
	if (!body?.auto_update) {
		throw new Error("Your server didn't say whether automatic updates are on. Try again.");
	}
	return body.auto_update;
}
