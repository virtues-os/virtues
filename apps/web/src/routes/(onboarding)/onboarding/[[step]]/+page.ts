import { redirect } from '@sveltejs/kit';
import { renamedStep } from '$lib/components/setup/setup.svelte';
import type { PageLoad } from './$types';

// A step that was renamed (`/onboarding/subscription` is `/onboarding/ai`)
// goes to its new address before the page draws, so a bookmark or a shell
// built before the rename still opens the step.
export const load: PageLoad = ({ params, url }) => {
	const to = renamedStep(params.step);
	if (to) throw redirect(308, `/onboarding/${to}${url.search}`);
};
