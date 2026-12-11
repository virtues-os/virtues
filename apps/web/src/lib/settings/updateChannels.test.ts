import { describe, expect, it } from 'vitest';
import { noBuildForThisMachine } from './updateChannels';

describe('noBuildForThisMachine', () => {
	it('reads a channel with no build for this computer as nothing to install', () => {
		expect(noBuildForThisMachine('no stable release for this machine found')).toBe(true);
		expect(noBuildForThisMachine('error: prepare failed: no stable release for this machine found')).toBe(true);
		expect(noBuildForThisMachine('no prerelease for this machine found in the latest 30 releases')).toBe(true);
	});

	it('leaves a check that could not run as a failure', () => {
		expect(noBuildForThisMachine('GitHub API returned 503')).toBe(false);
		expect(noBuildForThisMachine('')).toBe(false);
		expect(noBuildForThisMachine(null)).toBe(false);
	});
});
