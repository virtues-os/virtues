/** What each kind of server build is, in the words Settings › Updates and
 *  Setup's install on this Mac both show. The names sent to the server and
 *  the app are `stable` and `prerelease` (cli/channel.rs). */
export const RELEASED = 'Releases that have been tested.';
export const BETA = 'Builds before they’re released, for testing. They can break.';

/** Whether an update check ended because the channel has no build for this
 *  kind of computer (cli/upgrade.rs: "no stable release for this machine
 *  found", "no prerelease for this machine found in the latest 30
 *  releases"). That is an answer, with nothing to install; a check that
 *  could not run is a failure. */
export function noBuildForThisMachine(checkError: string | null | undefined): boolean {
	return !!checkError && /\bno (stable release|prerelease) for this machine found\b/i.test(checkError);
}
