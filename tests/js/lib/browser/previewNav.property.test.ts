import * as fc from 'fast-check';
import { describe, expect, test } from 'vite-plus/test';
import { stepPreview } from '@/lib/browser/previewNav';
import { sortItems, type SortableItem } from '@/lib/browser/sort';

// Feature: laranas-drive-parity, Property 72: Preview navigation steps through the current folder's files
// **Validates: Requirements 10.9**

const itemArb = fc.record({
    name: fc.string({ maxLength: 12 }),
    ts: fc.integer({ min: 0, max: 4_102_444_800_000 }),
    size: fc.option(fc.integer({ min: 0, max: 1_000_000 }), { nil: undefined }),
});

const scenarioArb = fc
    .record({
        items: fc.array(itemArb, { maxLength: 30 }),
        column: fc.constantFrom('name', 'size', 'modified' as const),
        direction: fc.constantFrom('asc', 'desc' as const),
        pick: fc.nat(),
    })
    .map(({ items, column, direction, pick }) => {
        const list = items.map((it, i): SortableItem => {
            const base = { id: i + 1, name: it.name, updated_at: new Date(it.ts).toISOString() };
            return it.size === undefined ? base : { ...base, size: it.size };
        });
        const files = sortItems(list, column as 'name' | 'size' | 'modified', direction as 'asc' | 'desc')
            .filter((i) => i.size !== undefined)
            .map((i) => ({ id: i.id }));
        return { files, pick };
    })
    .filter(({ files }) => files.length > 0);

describe('Property 72: preview navigation', () => {
    test('next/previous step through sorted files, round-trip, and clamp at ends', () => {
        return fc.assert(
            fc.property(scenarioArb, ({ files, pick }) => {
                const i = pick % files.length;
                const id = files[i].id;
                const next = stepPreview(files, id, 'next');
                const prev = stepPreview(files, id, 'previous');

                expect(next).toBe(files[Math.min(i + 1, files.length - 1)].id);
                expect(prev).toBe(files[Math.max(i - 1, 0)].id);
                expect(files.some((f) => f.id === next)).toBe(true);
                expect(files.some((f) => f.id === prev)).toBe(true);

                if (i < files.length - 1) {
                    expect(stepPreview(files, next!, 'previous')).toBe(id);
                }
                if (i > 0) {
                    expect(stepPreview(files, prev!, 'next')).toBe(id);
                }
                if (i === files.length - 1) expect(next).toBe(id);
                if (i === 0) expect(prev).toBe(id);
            }),
            { numRuns: 200 },
        );
    });
});
