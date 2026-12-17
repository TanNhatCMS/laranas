import * as fc from 'fast-check';
import { describe, expect, it } from 'vite-plus/test';
import { browserHistoryState, browserUrl, buildFilterChips, filtersToQuery, removeFilter } from '@/lib/browser/filters';
import type { BrowserFilters, FilterKey } from '@/lib/browser/types-admission';

// Feature: laranas-drive-parity, Property 70: Active filters and chips agree, and search text stays out of the URL
// **Validates: Requirements 13.8, 13.9**

const val = fc.stringMatching(/^[a-z0-9]{1,8}$/);
const date = fc.stringMatching(/^20[0-9]{2}-0[1-9]-1[0-9]$/);
const opt = <T>(a: fc.Arbitrary<T>) => fc.option(a, { nil: undefined });

const filtersArb: fc.Arbitrary<BrowserFilters> = fc
    .record({ type: opt(val), dateFrom: opt(date), dateTo: opt(date), owner: opt(val) })
    .map((f) => {
        const out: BrowserFilters = {};
        if (f.type) out.type = f.type;
        if (f.dateFrom) out.dateFrom = f.dateFrom;
        if (f.dateTo) out.dateTo = f.dateTo;
        if (f.owner) out.owner = f.owner;
        return out;
    });

function activeKeys(f: BrowserFilters): FilterKey[] {
    const keys: FilterKey[] = [];
    if (f.type) keys.push('type');
    if (f.dateFrom || f.dateTo) keys.push('date');
    if (f.owner) keys.push('owner');
    return keys;
}

describe('Property 70: filter chips and search URL', () => {
    it('chips correspond one to one with active filters; removing a chip removes exactly that filter', () => {
        return fc.assert(
            fc.property(filtersArb, (filters) => {
                const chips = buildFilterChips(filters);
                expect(chips.map((c) => c.key)).toEqual(activeKeys(filters));
                expect(new Set(chips.map((c) => c.key)).size).toBe(chips.length);

                for (const chip of chips) {
                    const next = removeFilter(filters, chip.key);
                    expect(buildFilterChips(next).map((c) => c.key)).toEqual(
                        activeKeys(filters).filter((k) => k !== chip.key),
                    );
                    // Other filters are untouched.
                    if (chip.key !== 'type') expect(next.type).toBe(filters.type);
                    if (chip.key !== 'owner') expect(next.owner).toBe(filters.owner);
                    if (chip.key !== 'date') {
                        expect(next.dateFrom).toBe(filters.dateFrom);
                        expect(next.dateTo).toBe(filters.dateTo);
                    }
                }
            }),
            { numRuns: 100 },
        );
    });

    it('URL and history state never contain the search string', () => {
        return fc.assert(
            fc.property(filtersArb, fc.string({ minLength: 1, maxLength: 20 }), (filters, raw) => {
                // Marker prefix with uppercase characters, which filter values and URL keys never contain.
                const search = `Q~${raw}`;
                const url = browserUrl('/drive/folders/12', filters, search);
                const state = JSON.stringify(browserHistoryState(filters, search));
                for (const hay of [url, state]) {
                    expect(hay).not.toContain(search);
                    expect(hay).not.toContain(encodeURIComponent(search));
                    expect(hay).not.toContain('Q~');
                }
                // Identical to the URL produced without any search text.
                expect(url).toBe(`/drive/folders/12${filtersToQuery(filters)}`);
                expect(url).toBe(browserUrl('/drive/folders/12', filters));
                expect(state).toBe(JSON.stringify(browserHistoryState(filters)));
            }),
            { numRuns: 100 },
        );
    });
});
