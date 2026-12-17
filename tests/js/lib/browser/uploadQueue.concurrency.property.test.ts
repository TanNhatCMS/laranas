import * as fc from 'fast-check';
import { describe, expect, it } from 'vite-plus/test';
import {
    MAX_CONCURRENT_UPLOADS,
    createUploadQueue,
    type InitRequest,
    type InitResponse,
    type TransferStatus,
    type UploadTransport,
} from '@/lib/browser/uploadQueue';

// Feature: laranas-drive-parity, Property 62: Upload queue never exceeds three concurrent transfers
// For all sequences of enqueue, finish, fail and cancel events, the number of `uploading` transfers is never
// greater than 3, a transfer starts only when a slot is free, queued transfers start in enqueue order, and every
// enqueued transfer ends in exactly one of the states queued, uploading, completed, failed, expired or cancelled.
// **Validates: Requirements 11.11, 11.15**

type Event =
    | { kind: 'enqueue' }
    | { kind: 'finish'; pick: number }
    | { kind: 'fail'; pick: number }
    | { kind: 'cancel'; pick: number };

const eventArb: fc.Arbitrary<Event> = fc.oneof(
    { weight: 4, arbitrary: fc.constant<Event>({ kind: 'enqueue' }) },
    { weight: 2, arbitrary: fc.nat(50).map((pick): Event => ({ kind: 'finish', pick })) },
    { weight: 2, arbitrary: fc.nat(50).map((pick): Event => ({ kind: 'fail', pick })) },
    { weight: 2, arbitrary: fc.nat(50).map((pick): Event => ({ kind: 'cancel', pick })) },
);

const ALL: readonly TransferStatus[] = ['queued', 'uploading', 'completed', 'failed', 'expired', 'cancelled'];
const flush = async (): Promise<void> => {
    for (let i = 0; i < 30; i += 1) await Promise.resolve();
};

interface Pending {
    resolve: (r: InitResponse) => void;
    reject: (e: Error) => void;
    signal: AbortSignal;
    done: boolean;
}

describe('uploadQueue concurrency (property)', () => {
    it('never exceeds 3 uploading, starts in enqueue order, and ends in a valid state', async () => {
        await fc.assert(
            fc.asyncProperty(fc.array(eventArb, { minLength: 1, maxLength: 40 }), async (events) => {
                const pending: Pending[] = [];
                const startOrder: number[] = [];
                const transport: UploadTransport = {
                    init(request: InitRequest, signal: AbortSignal) {
                        startOrder.push(Number(request.fileName));
                        return new Promise<InitResponse>((resolve, reject) => {
                            pending.push({ resolve, reject, signal, done: false });
                        });
                    },
                    getSession: () => Promise.resolve({ receivedParts: [] }),
                    putPart: () => Promise.resolve(),
                    complete: () => Promise.resolve(),
                };
                const queue = createUploadQueue({ transport, beforeUnloadTarget: null });

                let maxSeen = 0;
                let violation: string | null = null;
                let prevUploading = new Set<number>();
                queue.subscribe(() => {
                    const transfers = queue.getTransfers();
                    const uploading = transfers.filter((t) => t.status === 'uploading');
                    maxSeen = Math.max(maxSeen, uploading.length);
                    if (uploading.length > MAX_CONCURRENT_UPLOADS) violation = 'more than 3 uploading';
                    const now = new Set(uploading.map((t) => t.id));
                    const started = [...now].filter((id) => !prevUploading.has(id));
                    // A start never leaves more than 3 uploading (a slot was free).
                    if (started.length > 0 && now.size > MAX_CONCURRENT_UPLOADS)
                        violation = 'started without free slot';
                    prevUploading = now;
                });

                let enqueued = 0;
                const live = () => pending.filter((p) => !p.done && !p.signal.aborted);
                for (const event of events) {
                    if (event.kind === 'enqueue') {
                        queue.enqueue({ fileName: String(enqueued), size: 1, folderId: null });
                        enqueued += 1;
                    } else if (event.kind === 'cancel') {
                        const transfers = queue.getTransfers();
                        if (transfers.length > 0) queue.cancel(transfers[event.pick % transfers.length].id);
                    } else {
                        const open = live();
                        if (open.length > 0) {
                            const p = open[event.pick % open.length];
                            p.done = true;
                            if (event.kind === 'finish') p.resolve({ sessionId: 's', partCount: 0 });
                            else p.reject(new Error('boom'));
                        }
                    }
                    await flush();
                    const uploading = queue.getTransfers().filter((t) => t.status === 'uploading').length;
                    expect(uploading).toBeLessThanOrEqual(MAX_CONCURRENT_UPLOADS);
                    // Slot free means no transfer may stay queued.
                    const queued = queue.getTransfers().some((t) => t.status === 'queued');
                    if (queued) expect(uploading).toBe(MAX_CONCURRENT_UPLOADS);
                }

                // Drain: finish everything still open.
                for (let guard = 0; guard < 100 && live().length > 0; guard += 1) {
                    const p = live()[0];
                    p.done = true;
                    p.resolve({ sessionId: 's', partCount: 0 });
                    await flush();
                }
                await flush();

                expect(violation).toBeNull();
                expect(maxSeen).toBeLessThanOrEqual(MAX_CONCURRENT_UPLOADS);
                // Queued transfers start in enqueue order.
                expect(startOrder).toEqual([...startOrder].sort((a, b) => a - b));
                expect(new Set(startOrder).size).toBe(startOrder.length);
                // Every enqueued transfer has exactly one valid state.
                const transfers = queue.getTransfers();
                expect(transfers).toHaveLength(enqueued);
                for (const t of transfers) {
                    expect(ALL.filter((s) => s === t.status)).toHaveLength(1);
                    expect(['completed', 'failed', 'cancelled']).toContain(t.status);
                }
            }),
            { numRuns: 100 },
        );
    });
});
