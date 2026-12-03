import fc from 'fast-check';
import { describe, expect, it } from 'vitest';

import { summariseBulk } from './bulk';
import type { BulkItemResult } from './types-admission';

// Feature: laranas-drive-parity, Property 68: Bulk results split into applied items and listed failures
// **Validates: Requirements 18.17**
describe('bulk results property', () => {
    const resultsArb = fc
        .uniqueArray(fc.integer({ min: 1, max: 10_000 }), { maxLength: 40 })
        .chain((ids) =>
            fc.tuple(
                ...ids.map((id) =>
                    fc.record({
                        id: fc.constant(id),
                        name: fc.string({ minLength: 1, maxLength: 12 }),
                        ok: fc.boolean(),
                        reason: fc.option(fc.string({ minLength: 1, maxLength: 20 }), { nil: undefined }),
                    }),
                ),
            ),
        ) as fc.Arbitrary<BulkItemResult[]>;

    it('splits into disjoint applied and failures covering the selection', () => {
        fc.assert(
            fc.property(resultsArb, (results) => {
                const { applied, failures } = summariseBulk(results);
                const okIds = results.filter((r) => r.ok).map((r) => r.id);
                const badIds = results.filter((r) => !r.ok).map((r) => r.id);

                expect(applied.map((a) => a.id)).toEqual(okIds);
                expect(failures.map((f) => f.id)).toEqual(badIds);

                const appliedSet = new Set(applied.map((a) => a.id));
                expect(failures.some((f) => appliedSet.has(f.id))).toBe(false);
                expect(applied.length + failures.length).toBe(results.length);

                for (const f of failures) {
                    const src = results.find((r) => r.id === f.id)!;
                    expect(f.name).toBe(src.name);
                    expect(f.reason).toBe(src.reason ?? 'Unknown error');
                }
            }),
            { numRuns: 100 },
        );
    });
});
