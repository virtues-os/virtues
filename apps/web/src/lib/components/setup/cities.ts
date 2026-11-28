/**
 * The cities Setup's home field and Settings' location field offer, each
 * with its real IANA zone, so choosing one picks a true zone rather than an
 * offset band's guess.
 *
 * Chosen for coverage, not rank: at least one city in each zone people
 * commonly live in. Public facts only: name, country and zone.
 */
export interface City {
	name: string;
	country: string;
	zone: string;
}

type Row = [string, string, string];

const ROWS: Row[] = [
	// North America
	['Anchorage', 'United States', 'America/Anchorage'],
	['Honolulu', 'United States', 'Pacific/Honolulu'],
	['Vancouver', 'Canada', 'America/Vancouver'],
	['Seattle', 'United States', 'America/Los_Angeles'],
	['Portland', 'United States', 'America/Los_Angeles'],
	['San Francisco', 'United States', 'America/Los_Angeles'],
	['Los Angeles', 'United States', 'America/Los_Angeles'],
	['San Diego', 'United States', 'America/Los_Angeles'],
	['Las Vegas', 'United States', 'America/Los_Angeles'],
	['Phoenix', 'United States', 'America/Phoenix'],
	['Salt Lake City', 'United States', 'America/Denver'],
	['Denver', 'United States', 'America/Denver'],
	['Calgary', 'Canada', 'America/Edmonton'],
	['Edmonton', 'Canada', 'America/Edmonton'],
	['Winnipeg', 'Canada', 'America/Winnipeg'],
	['Minneapolis', 'United States', 'America/Chicago'],
	['Chicago', 'United States', 'America/Chicago'],
	['St. Louis', 'United States', 'America/Chicago'],
	['Kansas City', 'United States', 'America/Chicago'],
	['Dallas', 'United States', 'America/Chicago'],
	['Austin', 'United States', 'America/Chicago'],
	['Houston', 'United States', 'America/Chicago'],
	['New Orleans', 'United States', 'America/Chicago'],
	['Nashville', 'United States', 'America/Chicago'],
	['Detroit', 'United States', 'America/Detroit'],
	['Atlanta', 'United States', 'America/New_York'],
	['Miami', 'United States', 'America/New_York'],
	['Charlotte', 'United States', 'America/New_York'],
	['Washington', 'United States', 'America/New_York'],
	['Philadelphia', 'United States', 'America/New_York'],
	['New York', 'United States', 'America/New_York'],
	['Boston', 'United States', 'America/New_York'],
	['Toronto', 'Canada', 'America/Toronto'],
	['Montreal', 'Canada', 'America/Toronto'],
	['Halifax', 'Canada', 'America/Halifax'],
	["St. John's", 'Canada', 'America/St_Johns'],
	['Monterrey', 'Mexico', 'America/Monterrey'],
	['Guadalajara', 'Mexico', 'America/Mexico_City'],
	['Mexico City', 'Mexico', 'America/Mexico_City'],
	['Guatemala City', 'Guatemala', 'America/Guatemala'],
	['San José', 'Costa Rica', 'America/Costa_Rica'],
	['Panama City', 'Panama', 'America/Panama'],
	['Havana', 'Cuba', 'America/Havana'],
	['San Juan', 'Puerto Rico', 'America/Puerto_Rico'],
	// South America
	['Bogotá', 'Colombia', 'America/Bogota'],
	['Medellín', 'Colombia', 'America/Bogota'],
	['Caracas', 'Venezuela', 'America/Caracas'],
	['Quito', 'Ecuador', 'America/Guayaquil'],
	['Lima', 'Peru', 'America/Lima'],
	['La Paz', 'Bolivia', 'America/La_Paz'],
	['Manaus', 'Brazil', 'America/Manaus'],
	['Recife', 'Brazil', 'America/Recife'],
	['Salvador', 'Brazil', 'America/Bahia'],
	['Brasília', 'Brazil', 'America/Sao_Paulo'],
	['Rio de Janeiro', 'Brazil', 'America/Sao_Paulo'],
	['São Paulo', 'Brazil', 'America/Sao_Paulo'],
	['Asunción', 'Paraguay', 'America/Asuncion'],
	['Montevideo', 'Uruguay', 'America/Montevideo'],
	['Buenos Aires', 'Argentina', 'America/Argentina/Buenos_Aires'],
	['Córdoba', 'Argentina', 'America/Argentina/Cordoba'],
	['Santiago', 'Chile', 'America/Santiago'],
	['Punta Arenas', 'Chile', 'America/Punta_Arenas'],
	// Europe
	['Reykjavík', 'Iceland', 'Atlantic/Reykjavik'],
	['Lisbon', 'Portugal', 'Europe/Lisbon'],
	['Dublin', 'Ireland', 'Europe/Dublin'],
	['Edinburgh', 'United Kingdom', 'Europe/London'],
	['Manchester', 'United Kingdom', 'Europe/London'],
	['London', 'United Kingdom', 'Europe/London'],
	['Madrid', 'Spain', 'Europe/Madrid'],
	['Barcelona', 'Spain', 'Europe/Madrid'],
	['Seville', 'Spain', 'Europe/Madrid'],
	['Paris', 'France', 'Europe/Paris'],
	['Lyon', 'France', 'Europe/Paris'],
	['Marseille', 'France', 'Europe/Paris'],
	['Brussels', 'Belgium', 'Europe/Brussels'],
	['Amsterdam', 'Netherlands', 'Europe/Amsterdam'],
	['Zurich', 'Switzerland', 'Europe/Zurich'],
	['Milan', 'Italy', 'Europe/Rome'],
	['Rome', 'Italy', 'Europe/Rome'],
	['Naples', 'Italy', 'Europe/Rome'],
	['Munich', 'Germany', 'Europe/Berlin'],
	['Frankfurt', 'Germany', 'Europe/Berlin'],
	['Hamburg', 'Germany', 'Europe/Berlin'],
	['Berlin', 'Germany', 'Europe/Berlin'],
	['Copenhagen', 'Denmark', 'Europe/Copenhagen'],
	['Oslo', 'Norway', 'Europe/Oslo'],
	['Stockholm', 'Sweden', 'Europe/Stockholm'],
	['Helsinki', 'Finland', 'Europe/Helsinki'],
	['Vienna', 'Austria', 'Europe/Vienna'],
	['Prague', 'Czechia', 'Europe/Prague'],
	['Warsaw', 'Poland', 'Europe/Warsaw'],
	['Budapest', 'Hungary', 'Europe/Budapest'],
	['Belgrade', 'Serbia', 'Europe/Belgrade'],
	['Athens', 'Greece', 'Europe/Athens'],
	['Bucharest', 'Romania', 'Europe/Bucharest'],
	['Kyiv', 'Ukraine', 'Europe/Kyiv'],
	['Istanbul', 'Türkiye', 'Europe/Istanbul'],
	['Ankara', 'Türkiye', 'Europe/Istanbul'],
	['Moscow', 'Russia', 'Europe/Moscow'],
	['Saint Petersburg', 'Russia', 'Europe/Moscow'],
	// Africa
	['Casablanca', 'Morocco', 'Africa/Casablanca'],
	['Algiers', 'Algeria', 'Africa/Algiers'],
	['Tunis', 'Tunisia', 'Africa/Tunis'],
	['Cairo', 'Egypt', 'Africa/Cairo'],
	['Dakar', 'Senegal', 'Africa/Dakar'],
	['Accra', 'Ghana', 'Africa/Accra'],
	['Lagos', 'Nigeria', 'Africa/Lagos'],
	['Kinshasa', 'DR Congo', 'Africa/Kinshasa'],
	['Khartoum', 'Sudan', 'Africa/Khartoum'],
	['Addis Ababa', 'Ethiopia', 'Africa/Addis_Ababa'],
	['Nairobi', 'Kenya', 'Africa/Nairobi'],
	['Dar es Salaam', 'Tanzania', 'Africa/Dar_es_Salaam'],
	['Luanda', 'Angola', 'Africa/Luanda'],
	['Harare', 'Zimbabwe', 'Africa/Harare'],
	['Johannesburg', 'South Africa', 'Africa/Johannesburg'],
	['Cape Town', 'South Africa', 'Africa/Johannesburg'],
	['Antananarivo', 'Madagascar', 'Indian/Antananarivo'],
	// Middle East and Asia
	['Tel Aviv', 'Israel', 'Asia/Jerusalem'],
	['Beirut', 'Lebanon', 'Asia/Beirut'],
	['Baghdad', 'Iraq', 'Asia/Baghdad'],
	['Riyadh', 'Saudi Arabia', 'Asia/Riyadh'],
	['Tehran', 'Iran', 'Asia/Tehran'],
	['Dubai', 'United Arab Emirates', 'Asia/Dubai'],
	['Doha', 'Qatar', 'Asia/Qatar'],
	['Tashkent', 'Uzbekistan', 'Asia/Tashkent'],
	['Almaty', 'Kazakhstan', 'Asia/Almaty'],
	['Karachi', 'Pakistan', 'Asia/Karachi'],
	['Lahore', 'Pakistan', 'Asia/Karachi'],
	['Delhi', 'India', 'Asia/Kolkata'],
	['Mumbai', 'India', 'Asia/Kolkata'],
	['Bengaluru', 'India', 'Asia/Kolkata'],
	['Chennai', 'India', 'Asia/Kolkata'],
	['Kolkata', 'India', 'Asia/Kolkata'],
	['Kathmandu', 'Nepal', 'Asia/Kathmandu'],
	['Colombo', 'Sri Lanka', 'Asia/Colombo'],
	['Dhaka', 'Bangladesh', 'Asia/Dhaka'],
	['Yangon', 'Myanmar', 'Asia/Yangon'],
	['Bangkok', 'Thailand', 'Asia/Bangkok'],
	['Hanoi', 'Vietnam', 'Asia/Ho_Chi_Minh'],
	['Ho Chi Minh City', 'Vietnam', 'Asia/Ho_Chi_Minh'],
	['Kuala Lumpur', 'Malaysia', 'Asia/Kuala_Lumpur'],
	['Singapore', 'Singapore', 'Asia/Singapore'],
	['Jakarta', 'Indonesia', 'Asia/Jakarta'],
	['Manila', 'Philippines', 'Asia/Manila'],
	['Hong Kong', 'China', 'Asia/Hong_Kong'],
	['Shenzhen', 'China', 'Asia/Shanghai'],
	['Chengdu', 'China', 'Asia/Shanghai'],
	['Shanghai', 'China', 'Asia/Shanghai'],
	['Beijing', 'China', 'Asia/Shanghai'],
	['Taipei', 'Taiwan', 'Asia/Taipei'],
	['Ulaanbaatar', 'Mongolia', 'Asia/Ulaanbaatar'],
	['Seoul', 'South Korea', 'Asia/Seoul'],
	['Osaka', 'Japan', 'Asia/Tokyo'],
	['Tokyo', 'Japan', 'Asia/Tokyo'],
	['Sapporo', 'Japan', 'Asia/Tokyo'],
	['Novosibirsk', 'Russia', 'Asia/Novosibirsk'],
	['Yekaterinburg', 'Russia', 'Asia/Yekaterinburg'],
	['Irkutsk', 'Russia', 'Asia/Irkutsk'],
	['Vladivostok', 'Russia', 'Asia/Vladivostok'],
	// Oceania
	['Perth', 'Australia', 'Australia/Perth'],
	['Darwin', 'Australia', 'Australia/Darwin'],
	['Adelaide', 'Australia', 'Australia/Adelaide'],
	['Brisbane', 'Australia', 'Australia/Brisbane'],
	['Sydney', 'Australia', 'Australia/Sydney'],
	['Melbourne', 'Australia', 'Australia/Melbourne'],
	['Hobart', 'Australia', 'Australia/Hobart'],
	['Port Moresby', 'Papua New Guinea', 'Pacific/Port_Moresby'],
	['Nouméa', 'New Caledonia', 'Pacific/Noumea'],
	['Suva', 'Fiji', 'Pacific/Fiji'],
	['Auckland', 'New Zealand', 'Pacific/Auckland'],
	['Wellington', 'New Zealand', 'Pacific/Auckland'],
	['Christchurch', 'New Zealand', 'Pacific/Auckland'],
	['Apia', 'Samoa', 'Pacific/Apia'],
	['Papeete', 'French Polynesia', 'Pacific/Tahiti'],
];

export const CITIES: City[] = ROWS.map(([name, country, zone]) => ({ name, country, zone }));

/** A zone's last part as words: "America/Chicago" → "Chicago". */
export function zoneLeaf(zone: string): string {
	return zone.split('/').pop()!.replace(/_/g, ' ');
}

/** "Central Time", "Japan Time"; the zone's leaf when the engine has no name. */
export function zoneName(zone: string): string {
	try {
		const n = new Intl.DateTimeFormat('en-US', { timeZone: zone, timeZoneName: 'longGeneric' })
			.formatToParts(new Date())
			.find((p) => p.type === 'timeZoneName')?.value;
		if (n && !n.startsWith('GMT')) return n;
	} catch {
		// An unknown zone falls through to its name.
	}
	return zoneLeaf(zone);
}

/** The city for a zone, if the list has one ("America/Chicago" → Chicago). */
export function cityForZone(zone: string): City | null {
	const leaf = zoneLeaf(zone);
	return CITIES.find((c) => c.zone === zone && c.name === leaf) ?? CITIES.find((c) => c.zone === zone) ?? null;
}
