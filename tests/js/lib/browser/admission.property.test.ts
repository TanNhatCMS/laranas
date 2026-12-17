import { describe, expect, it } from 'vite-plus/test';
import * as fc from 'fast-check';
import { admitBatch } from '@/lib/browser/admission';

// Feature: laranas-drive-parity, Property 64: Batch admission partitions files and keeps valid ones
// **Validates: Requirements 8.9, 11.20**

const exts = ['.png', '.txt', '.pdf', ''];
const mimes = ['image/png', 'text/plain', 'application/pdf', 'video/mp4'];
const typeTokens = ['image/*', 'text/plain', '.pdf', '.png', 'video/*'];

const fileArb = fc.record({
    base: fc.constantFrom('a', 'b', 'c'),
    ext: fc.constantFrom(...exts),
    type: fc.constantFrom(...mimes),
    size: fc.integer({ min: 0, max: 1000 }),
});

const batchArb = fc
    .array(fileArb, { maxLength: 30 })
    .map((fs) => fs.map((f, i) => ({ id: i, name: f.base + f.ext, type: f.type, size: f.size })));

const typesArb = fc.option(fc.array(fc.constantFrom(...typeTokens), { maxLength: 4 }), { nil: null });

function allowed(f: { name: string; type: string }, types: readonly string[] | null): boolean {
    if (!types || types.length === 0) return true;
    const dot = f.name.lastIndexOf('.');
    const ext = dot >= 0 ? f.name.slice(dot) : '';
    return types.some((t) =>
        t.startsWith('.') ? ext === t : t.endsWith('/*') ? f.type.startsWith(t.slice(0, -1)) : f.type === t,
    );
}

describe('admitBatch properties', () => {
    it('partitions every file exactly once, bounds quota, and keeps valid files', () => {
        return fc.assert(
            fc.property(
                batchArb,
                fc.integer({ min: 0, max: 5000 }),
                fc.integer({ min: 0, max: 1200 }),
                typesArb,
                (files, quota, maxSingle, types) => {
                    const { accepted, rejected } = admitBatch(files, quota, maxSingle, types);

                    const ids = [...accepted.map((f) => f.id), ...rejected.map((r) => r.file.id)].sort((a, b) => a - b);
                    expect(ids).toEqual(files.map((f) => f.id));

                    for (const r of rejected) expect(r.reason).toBeTruthy();
                    expect(accepted.reduce((s, f) => s + f.size, 0)).toBeLessThanOrEqual(quota);

                    // Reference model: in-order greedy admission.
                    let total = 0;
                    const expected: number[] = [];
                    for (const f of files) {
                        if (allowed(f, types) && f.size <= maxSingle && total + f.size <= quota) {
                            total += f.size;
                            expected.push(f.id);
                        }
                    }
                    expect(accepted.map((f) => f.id)).toEqual(expected);
                },
            ),
            { numRuns: 200 },
        );
    });
});
