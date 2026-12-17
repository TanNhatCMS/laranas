import * as fc from 'fast-check';
import { describe, expect, it } from 'vite-plus/test';
import {
    canCancel,
    canRetry,
    createUploadQueue,
    UploadSessionExpiredError,
    type TransferStatus,
    type UploadTransport,
} from '@/lib/browser/uploadQueue';

const statuses: TransferStatus[] = ['queued', 'uploading', 'completed', 'failed', 'expired', 'cancelled'];
const status = fc.constantFrom<TransferStatus>(...statuses);

type Scenario = 'queued' | 'uploading' | 'completed' | 'failed' | 'expired' | 'cancelled';

/** Drives a real queue transfer into the given status. */
async function reach(scenario: Scenario) {
    const never = new Promise<never>(() => {});
    const transport: UploadTransport = {
        init: async () => {
            if (scenario === 'failed') throw new Error('boom');
            if (scenario === 'expired') throw new UploadSessionExpiredError();
            if (scenario === 'uploading' || scenario === 'queued' || scenario === 'cancelled') return never;
            return { sessionId: 's', partCount: 1 };
        },
        getSession: async () => ({ receivedParts: [] }),
        putPart: async () => {},
        complete: async () => {},
    };
    const queue = createUploadQueue({
        transport,
        maxConcurrent: scenario === 'queued' ? 1 : 3,
        beforeUnloadTarget: null,
    });
    if (scenario === 'queued') queue.enqueue({ fileName: 'blocker', size: 1, folderId: null });
    const id = queue.enqueue({ fileName: 'a', size: 1, folderId: null });
    if (scenario === 'cancelled') queue.cancel(id);
    if (['completed', 'failed', 'expired'].includes(scenario)) await queue.idle();
    return { queue, id };
}

describe('upload queue transfer controls', () => {
    // Feature: laranas-drive-parity, Property 63: Transfer controls match transfer status
    // **Validates: Requirements 11.12, 11.13**
    it('Property 63: Transfer controls match transfer status', async () => {
        await fc.assert(
            fc.property(status, (s) => {
                expect(canCancel(s)).toBe(s === 'queued' || s === 'uploading');
                expect(canRetry(s)).toBe(s === 'failed' || s === 'expired');
            }),
            { numRuns: 100 },
        );

        await fc.assert(
            fc.asyncProperty(fc.constantFrom<Scenario>(...statuses), async (scenario) => {
                const { queue, id } = await reach(scenario);
                const t = queue.getTransfers().find((x) => x.id === id)!;
                expect(t.status).toBe(scenario);
                const cancelOffered = canCancel(t.status);
                const retryOffered = canRetry(t.status);
                // Retry first on a copy-free basis: only one action is applied per queue.
                if (retryOffered) expect(queue.retry(id)).toBe(true);
                else if (cancelOffered) expect(queue.cancel(id)).toBe(true);
                else {
                    expect(queue.retry(id)).toBe(false);
                    expect(queue.cancel(id)).toBe(false);
                }
                if (!retryOffered) expect(queue.retry(id)).toBe(false);
                if (!cancelOffered && retryOffered) {
                    // after retry the transfer is queued/uploading so cancel is now valid
                    expect(canCancel(queue.getTransfers().find((x) => x.id === id)!.status)).toBe(true);
                }
            }),
            { numRuns: 100 },
        );
    });
});
