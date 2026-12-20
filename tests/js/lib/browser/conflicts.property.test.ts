import { describe, expect, it } from 'vite-plus/test';
import * as fc from 'fast-check';
import { resolveConflicts } from '@/lib/browser/conflicts';
import type { ConflictDecision } from '@/lib/browser/types-admission';

// Small alphabet so collisions with existing names and "base (n).ext" names are likely.
const nameArb = fc
    .tuple(fc.constantFrom('a', 'a (1)', 'a (2)'), fc.constantFrom('', '.txt'))
    .map(([base, ext]) => base + ext);

const decisionArb: fc.Arbitrary<ConflictDecision> = fc.record({
    action: fc.constantFrom('replace', 'keep_both', 'skip' as const),
    applyToAll: fc.boolean(),
});

const splitName = (name: string) => {
    const dot = name.lastIndexOf('.');
    return dot > 0 ? { base: name.slice(0, dot), ext: name.slice(dot) } : { base: name, ext: '' };
};

describe('conflicts resolution properties', () => {
    // Feature: laranas-drive-parity, Property 65: Conflict resolution applies decisions and keeps names unique
    /** **Validates: Requirements 11.17, 11.18, 11.19** */
    it('applies decisions and keeps names unique', () => {
        return fc.assert(
            fc.property(
                fc.uniqueArray(nameArb, { maxLength: 5 }),
                fc.uniqueArray(nameArb, { maxLength: 5 }),
                fc.array(decisionArb, { maxLength: 6 }),
                (batchNames, existingList, decisions) => {
                    const batch = batchNames.map((name) => ({ name }));
                    const existing = new Set(existingList);
                    const { enqueue, skipped } = resolveConflicts(batch, existing, decisions);

                    // Expected action per conflicting file, mirroring the decision rules.
                    let next = 0;
                    let sticky: ConflictDecision['action'] | null = null;
                    const expected = new Map<string, ConflictDecision['action']>();
                    for (const f of batch) {
                        if (!existing.has(f.name)) continue;
                        let action: ConflictDecision['action'];
                        if (sticky) action = sticky;
                        else {
                            const d = decisions[next++];
                            action = d ? d.action : 'skip';
                            if (d?.applyToAll) sticky = d.action;
                        }
                        expected.set(f.name, action);
                    }

                    const entryFor = (n: string) => enqueue.find((e) => e.file.name === n);
                    for (const f of batch) {
                        const entry = entryFor(f.name);
                        if (!existing.has(f.name)) {
                            expect(entry?.name).toBe(f.name);
                            expect(entry?.replace).toBe(false);
                            continue;
                        }
                        const action = expected.get(f.name);
                        if (action === 'skip') {
                            expect(entry).toBeUndefined();
                            expect(skipped.map((s) => s.name)).toContain(f.name);
                        } else if (action === 'replace') {
                            expect(entry?.replace).toBe(true);
                            expect(entry?.name).toBe(f.name);
                        } else {
                            expect(entry).toBeDefined();
                            expect(entry!.replace).toBe(false);
                            const { base, ext } = splitName(f.name);
                            expect(entry!.name.startsWith(base)).toBe(true);
                            expect(entry!.name.endsWith(ext)).toBe(true);
                            expect(existing.has(entry!.name)).toBe(false);
                            // differs from every other name in the batch and every other enqueued name
                            for (const other of batch) {
                                if (other !== f) expect(entry!.name).not.toBe(other.name);
                            }
                            for (const e of enqueue) {
                                if (e !== entry) expect(entry!.name).not.toBe(e.name);
                            }
                        }
                    }
                },
            ),
            { numRuns: 200 },
        );
    });
});
