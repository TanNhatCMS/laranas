import * as fc from 'fast-check';
import { describe, expect, test } from 'vite-plus/test';
import { sortItems, type SortableItem, type SortColumn } from '@/lib/browser/sort';

// Validates: Requirements 18.3, 18.4

const itemArb = fc
    .record({
        name: fc.string({ maxLength: 12 }),
        ts: fc.integer({ min: 0, max: 4_102_444_800_000 }),
        size: fc.option(fc.integer({ min: 0, max: 1_000_000 }), { nil: undefined }),
    })
    .map(({ name, ts, size }): Omit<SortableItem, 'id'> => {
        const base = { name, updated_at: new Date(ts).toISOString() };
        return size === undefined ? base : { ...base, size };
    });

const listArb = fc
    .array(itemArb, { maxLength: 30 })
    .map((arr) => arr.map((it, i): SortableItem => ({ ...it, id: i + 1 })));

const isFolder = (i: SortableItem) => i.size === undefined;

function cmp(a: SortableItem, b: SortableItem, column: SortColumn): number {
    switch (column) {
        case 'size':
            return (a.size ?? 0) - (b.size ?? 0);
        case 'modified':
            return Date.parse(a.updated_at) - Date.parse(b.updated_at);
        default:
            return a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' });
    }
}

describe('sort order properties', () => {
    // Feature: laranas-drive-parity, Property 57: Sorting lists folders first and orders by the chosen column
    test('Feature: laranas-drive-parity, Property 57: Sorting lists folders first and orders by the chosen column', () => {
        return fc.assert(
            fc.property(
                listArb,
                fc.constantFrom<SortColumn>('name', 'size', 'modified'),
                fc.constantFrom<'asc' | 'desc'>('asc', 'desc'),
                (items, column, direction) => {
                    const input = items.map((i) => ({ ...i }));
                    const out = sortItems(items, column, direction);

                    // input not mutated
                    expect(items).toEqual(input);

                    // permutation
                    expect(out).toHaveLength(items.length);
                    expect(out.map((i) => i.id).sort((a, b) => a - b)).toEqual(
                        items.map((i) => i.id).sort((a, b) => a - b),
                    );

                    // folders precede files
                    const firstFile = out.findIndex((i) => !isFolder(i));
                    if (firstFile >= 0) {
                        expect(out.slice(firstFile).every((i) => !isFolder(i))).toBe(true);
                    }

                    // ordered by column within each group
                    const sign = direction === 'asc' ? 1 : -1;
                    for (let k = 1; k < out.length; k++) {
                        if (isFolder(out[k - 1]) === isFolder(out[k])) {
                            expect(sign * cmp(out[k - 1], out[k], column)).toBeLessThanOrEqual(0);
                        }
                    }
                },
            ),
            { numRuns: 100 },
        );
    });
});
