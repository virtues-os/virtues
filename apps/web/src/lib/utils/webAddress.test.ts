import { describe, expect, it } from 'vitest';
import { addressFor, addressParts, searchAddress, siteAddress } from './webAddress';

describe('siteAddress', () => {
	it('reads a bare site as an address', () => {
		expect(siteAddress('virtues.com')).toBe('https://virtues.com');
		expect(siteAddress(' docs.example.org/guide ')).toBe('https://docs.example.org/guide');
		expect(siteAddress('localhost:5173')).toBe('http://localhost:5173');
		expect(siteAddress('https://example.com/a?b=1')).toBe('https://example.com/a?b=1');
	});

	it('reads the forms a composer sends an address in', () => {
		expect(siteAddress('[virtues.com](https://virtues.com)')).toBe('https://virtues.com');
		expect(siteAddress('<https://virtues.com>')).toBe('https://virtues.com');
		expect(siteAddress('virtues\\.com')).toBe('https://virtues.com');
		expect(siteAddress('[a link](https://example.com) and words')).toBeNull();
	});

	it('leaves words and file names as words', () => {
		expect(siteAddress('what is virtues.com')).toBeNull();
		expect(siteAddress('node.js')).toBeNull();
		expect(siteAddress('notes.txt')).toBeNull();
		expect(siteAddress('3.14')).toBeNull();
		expect(siteAddress('install.sh')).toBeNull();
		expect(siteAddress('hello')).toBeNull();
	});
});

describe('addressFor', () => {
	it('searches for anything that is not an address', () => {
		expect(addressFor('garden planning')).toBe('https://duckduckgo.com/?q=garden%20planning');
		expect(addressFor('virtues.com')).toBe('https://virtues.com');
	});
});

describe('searchAddress', () => {
	it('searches even for words that read as an address', () => {
		expect(searchAddress(' example.com ')).toBe('https://duckduckgo.com/?q=example.com');
	});
});

describe('addressParts', () => {
	it('splits an address around its site', () => {
		expect(addressParts('https://www.shop.example.com/shoes?size=9')).toEqual({
			lead: 'https://www.',
			host: 'shop.example.com',
			rest: '/shoes?size=9',
		});
		expect(addressParts('https://example.com')).toEqual({ lead: 'https://', host: 'example.com', rest: '' });
	});

	it('splits a typed site with no scheme', () => {
		expect(addressParts('shop.example.com/shoes')).toEqual({ lead: '', host: 'shop.example.com', rest: '/shoes' });
		expect(addressParts('sho')).toEqual({ lead: '', host: 'sho', rest: '' });
	});

	it('keeps words whole', () => {
		expect(addressParts('trail shoes for wet days')).toEqual({ lead: '', host: 'trail shoes for wet days', rest: '' });
	});
});
