import * as fc from 'fast-check';
import { describe, expect, it } from 'vite-plus/test';
import { nextSort, type SortColumn, type SortState } from '@/lib/browser/sort';

const column = fc.constantFrom<SortColumn>('name', 'size', 'modified');
const state: fc.Arbitrary<SortState> = fc.record({
    column,
    direction: fc.constantFrom<'asc' | 'desc'>('asc', 'desc'),
});

describe('sort toggle', () => {
    // Feature: laranas-drive-parity, Property 58: Selecting a sort header toggles direction
    // **Validates: Requirements 18.3**
    it('Property 58: Selecting a sort header toggles direction', () => {
        return fc.assert(
            fc.property(state, column, (s, c) => {
                const next = nextSort(s, c);
                expect(next.column).toBe(c);
                if (c !== s.column) {
                    expect(next.direction).toBe('asc');
                } else {
                    expect(next.direction).not.toBe(s.direction);
                    expect(nextSort(next, c)).toEqual(s);
                }
            }),
            { numRuns: 100 },
        );
    });
});
