import fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import { createUploadQueue, missingParts, type UploadTransport } from './uploadQueue';

describe('upload retry parts', () => {
    // Feature: laranas-drive-parity, Property 66: Retry sends exactly the missing parts
    // **Validates: Requirements 11.13**
    it('Property 66: Retry sends exactly the missing parts (pure)', () => {
        fc.assert(
            fc.property(
                fc.integer({ min: 0, max: 60 }),
                fc.array(fc.integer({ min: -5, max: 70 })),
                (count, received) => {
                    const sent = missingParts(count, received);
                    const have = new Set(received);
                    const expected = Array.from({ length: count }, (_, i) => i).filter((i) => !have.has(i));
                    expect(sent).toEqual(expected);
                    if (expected.length === 0) expect(sent).toHaveLength(0);
                },
            ),
            { numRuns: 100 },
        );
    });

    // Feature: laranas-drive-parity, Property 66: Retry sends exactly the missing parts
    // **Validates: Requirements 11.13**
    it('Property 66: Retry sends exactly the missing parts (queue)', async () => {
        await fc.assert(
            fc.asyncProperty(
                fc.integer({ min: 1, max: 20 }),
                fc.uniqueArray(fc.integer({ min: 0, max: 19 })),
                fc.nat(),
                async (count, initial, failPick) => {
                    const server = new Set(initial.filter((i) => i < count));
                    const missingBefore = missingParts(count, [...server]);
                    // Fail on one of the missing parts (or none when complete).
                    const failAt = missingBefore.length > 0 ? missingBefore[failPick % missingBefore.length] : -1;
                    let failing = true;
                    let sent: number[] = [];
                    const transport: UploadTransport = {
                        init: async () => ({ sessionId: 's', partCount: count }),
                        getSession: async () => ({ receivedParts: [...server] }),
                        putPart: async (_s, index) => {
                            if (failing && index === failAt) throw new Error('network');
                            sent.push(index);
                            server.add(index);
                        },
                        complete: async () => {
                            if (failing) throw new Error('network');
                        },
                    };
                    const queue = createUploadQueue({ transport, beforeUnloadTarget: null });
                    const id = queue.enqueue({ fileName: 'a.bin', size: 1, folderId: null });
                    await queue.idle();
                    expect(queue.getTransfers()[0].status).toBe('failed');

                    const heldAtRetry = [...server];
                    failing = false;
                    sent = [];
                    expect(queue.retry(id)).toBe(true);
                    await queue.idle();

                    const expected = Array.from({ length: count }, (_, i) => i).filter(
                        (i) => !heldAtRetry.includes(i),
                    );
                    expect(sent).toEqual(expected);
                    expect(queue.getTransfers()[0].status).toBe('completed');
                },
            ),
            { numRuns: 100 },
        );
    });
});
