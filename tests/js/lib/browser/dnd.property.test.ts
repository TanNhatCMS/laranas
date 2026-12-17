import { describe, it, expect } from 'vite-plus/test';
import * as fc from 'fast-check';
import { validateDrop } from '@/lib/browser/dnd';
import type { BrowserItem } from '@/lib/browser/types-actions';

// Folder i (i >= 1) has parent in [0, i-1]; folder 0 is the root.
const treeArb = fc
    .integer({ min: 2, max: 12 })
    .chain((n) =>
        fc.tuple(
            fc.tuple(...Array.from({ length: n - 1 }, (_, i) => fc.integer({ min: 0, max: i }))),
            fc.uniqueArray(fc.integer({ min: 0, max: n - 1 }), { minLength: 1, maxLength: n }),
            fc.integer({ min: 0, max: n - 1 }),
            fc.boolean(),
        ),
    );

const key = (i: number) => `folder:${i}`;

describe('dnd property tests', () => {
    it('Property 61: Invalid drops are rejected and valid drops are accepted', () => {
        // Feature: laranas-drive-parity, Property 61: Invalid drops are rejected and valid drops are accepted
        return fc.assert(
            fc.property(treeArb, ([parentsTail, draggedIdx, targetIdx, canEdit]) => {
                const parents = [-1, ...parentsTail];
                const ancestry: number[] = [];
                for (let p = parents[targetIdx]; p !== -1; p = parents[p]) ancestry.push(p);

                const dragged: BrowserItem[] = draggedIdx.map((i) => ({
                    key: key(i),
                    id: i,
                    kind: 'folder',
                    name: `f${i}`,
                    permissions: { canEdit: true, canDownload: true },
                }));
                const before = JSON.stringify({ parents, dragged });

                const result = validateDrop(dragged, { key: key(targetIdx), canEdit }, ancestry.map(key));

                const targetDragged = draggedIdx.includes(targetIdx);
                const inDraggedFolder = ancestry.some((a) => draggedIdx.includes(a));
                const expectOk = !targetDragged && !inDraggedFolder && canEdit;

                expect(result.ok).toBe(expectOk);
                // A rejected drop changes nothing: inputs are untouched.
                expect(JSON.stringify({ parents, dragged })).toBe(before);
            }),
            { numRuns: 200 },
        );
    });
});
