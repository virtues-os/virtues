/**
 * The words and icons behind a project's mark when you have not picked one
 * (icon.svelte.ts). Each word of a project's name is matched against the
 * lists below, and the first word that matches picks the icon ("Marathon in
 * April" wears a runner's pulse, "Nick's dinner" a bowl). A name with no match
 * gets an icon from a calm pool, picked by the project's id, so every project
 * looks different and keeps the same icon from one day to the next.
 *
 * Loaded just after the first paint, with the Myna icons the first paint does
 * not draw (icons.ts): this table and the sixty icons it names cost about
 * 10KB gzipped, and nothing on the first paint needs them. The names are
 * written out in full so scripts/myna-icons.mjs bundles them. None of them is
 * a door's glyph (Create, Inbox, Tasks, Pages, Wiki, Bookmarks) or the Projects
 * glyph, so a project is never mistaken for a place.
 */

/** Icon, then the words in a project's name that pick it. Earlier rows win a tie. */
const KEYWORDS: [icon: string, words: string[]][] = [
	['mynaui:activity', ['run', 'runner', 'running', 'marathon', 'race', '5k', '10k', 'training', 'fitness', 'workout', 'gym', 'exercise', 'cardio', 'triathlon']],
	['mynaui:bike', ['bike', 'cycling', 'cycle', 'ride']],
	['mynaui:waves', ['swim', 'swimming', 'surf', 'surfing', 'beach', 'ocean', 'sea', 'lake']],
	['mynaui:mountain', ['hike', 'hiking', 'climb', 'climbing', 'ski', 'skiing', 'trek', 'mountain', 'mountains', 'trail']],
	['mynaui:tent', ['camping', 'camp', 'outdoors']],
	['mynaui:truck', ['move', 'moving', 'movers', 'relocation', 'relocate']],
	['mynaui:home', ['home', 'house', 'apartment', 'flat', 'rent', 'mortgage', 'landlord', 'lease', 'renovation', 'renovate', 'remodel']],
	['mynaui:sofa', ['furniture', 'decor', 'interior', 'room']],
	['mynaui:shovel', ['garden', 'gardening', 'yard', 'landscaping']],
	['mynaui:leaf', ['plant', 'plants', 'nature', 'compost']],
	['mynaui:bowl', ['dinner', 'lunch', 'breakfast', 'brunch', 'meal', 'meals', 'food', 'cook', 'cooking', 'recipe', 'recipes', 'kitchen', 'diet', 'nutrition', 'potluck']],
	['mynaui:coffee', ['coffee', 'cafe', 'tea']],
	['mynaui:cake', ['birthday', 'anniversary', 'celebration', 'party']],
	['mynaui:gift', ['gift', 'gifts', 'present', 'presents', 'christmas']],
	['mynaui:heart', ['love', 'relationship', 'dating', 'partner', 'wedding', 'marriage', 'honeymoon']],
	['mynaui:baby', ['baby', 'pregnancy', 'newborn', 'parenting', 'kid', 'kids', 'child', 'children', 'son', 'daughter', 'nursery']],
	['mynaui:users', ['family', 'friend', 'friends', 'team', 'people', 'hiring', 'community', 'group', 'reunion']],
	['mynaui:tree', ['genealogy', 'ancestry', 'forest']],
	['mynaui:briefcase', ['work', 'job', 'jobs', 'career', 'interview', 'interviews', 'promotion', 'resume', 'client', 'clients', 'consulting', 'freelance', 'business']],
	['mynaui:rocket', ['launch', 'startup', 'product', 'release', 'fundraise', 'fundraising', 'pitch', 'investor', 'investors', 'seed']],
	['mynaui:presentation', ['talk', 'speech', 'presentation', 'slides', 'deck', 'keynote', 'workshop', 'lecture']],
	['mynaui:target', ['goal', 'goals', 'okr', 'okrs', 'resolution', 'resolutions', 'focus']],
	['mynaui:dollar', ['money', 'budget', 'finance', 'finances', 'savings', 'invest', 'investing', 'salary', 'debt', 'loan', 'expenses', 'bills']],
	['mynaui:bank', ['bank', 'tax', 'taxes', 'accounting', 'retirement', 'pension']],
	['mynaui:chart-line', ['stocks', 'metrics', 'analytics', 'data', 'numbers', 'stats']],
	['mynaui:scale', ['weight', 'legal', 'lawyer', 'court', 'contract', 'contracts', 'lawsuit']],
	['mynaui:shield', ['insurance', 'security', 'privacy', 'warranty']],
	['mynaui:cart', ['shopping', 'groceries', 'grocery', 'buy', 'buying', 'purchase']],
	['mynaui:store', ['store', 'shop', 'sell', 'selling', 'etsy', 'ecommerce']],
	['mynaui:package', ['package', 'packages', 'shipping', 'delivery', 'order', 'orders', 'returns']],
	['mynaui:plane', ['travel', 'trip', 'trips', 'flight', 'flights', 'vacation', 'holiday', 'holidays', 'abroad', 'visa', 'tour']],
	['mynaui:luggage', ['packing', 'luggage', 'suitcase']],
	['mynaui:map', ['roadtrip', 'itinerary', 'route', 'map']],
	['mynaui:train', ['commute', 'train']],
	['mynaui:boat', ['sailing', 'boat', 'cruise']],
	['mynaui:earth', ['language', 'spanish', 'french', 'german', 'italian', 'japanese', 'mandarin', 'climate', 'world']],
	['mynaui:graduation-cap', ['school', 'university', 'college', 'degree', 'course', 'courses', 'class', 'classes', 'study', 'studying', 'exam', 'exams', 'thesis', 'phd', 'learn', 'learning', 'homework']],
	['mynaui:atom', ['research', 'science', 'physics', 'chemistry', 'biology', 'consciousness', 'ai', 'paper', 'papers', 'experiment']],
	['mynaui:book', ['book', 'books', 'reading', 'read', 'novel', 'library', 'literature', 'bookclub']],
	['mynaui:pen', ['writing', 'write', 'essay', 'essays', 'blog', 'journal', 'journaling', 'poetry', 'poem', 'poems', 'article', 'draft', 'newsletter', 'memoir']],
	['mynaui:code', ['code', 'coding', 'programming', 'app', 'software', 'website', 'site', 'api', 'dev']],
	['mynaui:microchip', ['computer', 'hardware', 'server', 'electronics']],
	['mynaui:music', ['music', 'song', 'songs', 'album', 'band', 'guitar', 'piano', 'choir', 'singing', 'drums', 'violin']],
	['mynaui:headphones', ['podcast', 'podcasts', 'audiobook']],
	['mynaui:camera', ['photo', 'photos', 'photography', 'pictures', 'camera']],
	['mynaui:film', ['film', 'films', 'movie', 'movies', 'video', 'videos', 'documentary']],
	['mynaui:paint', ['art', 'painting', 'paint', 'drawing', 'design', 'sketch', 'sketching', 'illustration']],
	['mynaui:ticket', ['concert', 'concerts', 'tickets', 'festival', 'theater', 'theatre', 'show']],
	['mynaui:controller', ['game', 'games', 'gaming']],
	['mynaui:puzzle', ['puzzle', 'puzzles', 'chess']],
	['mynaui:wrench', ['car', 'repair', 'repairs', 'maintenance', 'fix', 'garage', 'mechanic']],
	['mynaui:briefcase-medical', ['doctor', 'medical', 'dentist', 'surgery', 'hospital', 'clinic', 'prescription', 'medication']],
	['mynaui:moon', ['sleep', 'bedtime', 'night']],
	['mynaui:sprout', ['habit', 'habits', 'growth', 'grow', 'recovery', 'sober', 'sobriety', 'meditation', 'mindfulness', 'therapy', 'wellbeing', 'wellness', 'health']],
	['mynaui:calendar', ['event', 'events', 'schedule', 'planning', 'conference', 'meetup', 'appointments']],
	['mynaui:mail', ['email', 'inbox', 'letters', 'mail']],
	['mynaui:telephone', ['call', 'calls', 'phone']],
	['mynaui:snowflake', ['winter']],
	['mynaui:sun', ['summer', 'spring']],
	['mynaui:baseball', ['baseball', 'softball', 'tennis', 'soccer', 'football', 'basketball', 'golf', 'sports']],
];

/**
 * Icons for names that match nothing: calm, general marks with no meaning
 * a name could contradict.
 */
const POOL = [
	'mynaui:compass',
	'mynaui:star',
	'mynaui:leaf',
	'mynaui:sprout',
	'mynaui:mountain',
	'mynaui:anchor',
	'mynaui:sun',
	'mynaui:moon-star',
	'mynaui:flower',
	'mynaui:planet',
	'mynaui:diamond',
	'mynaui:puzzle',
	'mynaui:shell',
	'mynaui:waves',
	'mynaui:tree',
	'mynaui:lamp',
	'mynaui:rocket',
	'mynaui:flag',
	'mynaui:target',
	'mynaui:key',
	'mynaui:campfire',
	'mynaui:rainbow',
	'mynaui:shooting-star',
	'mynaui:atom',
];

const BY_WORD = new Map<string, string>();
for (const [icon, words] of KEYWORDS) {
	for (const word of words) if (!BY_WORD.has(word)) BY_WORD.set(word, icon);
}

/** The word as written, then with a plural or verb ending taken off. */
function forms(word: string): string[] {
	const out = [word];
	if (word.endsWith('ies')) out.push(`${word.slice(0, -3)}y`);
	if (word.endsWith('es')) out.push(word.slice(0, -2));
	if (word.endsWith('s')) out.push(word.slice(0, -1));
	if (word.endsWith('ing')) out.push(word.slice(0, -3), `${word.slice(0, -3)}e`);
	if (word.endsWith('ed')) out.push(word.slice(0, -2), word.slice(0, -1));
	return out;
}

/** The icon the first matching word in a name picks, or null. */
export function iconForName(name: string): string | null {
	const words = name
		.toLowerCase()
		.replace(/['’]s\b/g, '')
		.split(/[^a-z0-9]+/)
		.filter(Boolean);
	for (const word of words) {
		for (const form of forms(word)) {
			const icon = BY_WORD.get(form);
			if (icon) return icon;
		}
	}
	return null;
}

/** FNV-1a, so one id always lands on the same pool icon. */
function hash(text: string): number {
	let h = 0x811c9dc5;
	for (let i = 0; i < text.length; i++) {
		h ^= text.charCodeAt(i);
		h = Math.imul(h, 0x01000193);
	}
	return h >>> 0;
}

/** An icon from the pool for a name that matches nothing, the same for one id every time. */
export function poolIcon(id: string): string {
	return POOL[hash(id) % POOL.length];
}
