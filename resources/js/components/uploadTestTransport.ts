import type { UploadTransport } from '../lib/browser/uploadQueue';

/** Test transport whose single part upload stays pending until `release` is called. */
export function gatedTransport() {
    const pending: Array<{ sessionId: string; resolve: () => void }> = [];
    const transport: UploadTransport = {
        init: async () => ({ sessionId: `s${pending.length}-${Math.random()}`, partCount: 1 }),
        getSession: async () => ({ receivedParts: [] }),
        putPart: (sessionId) => new Promise<void>((resolve) => pending.push({ sessionId, resolve })),
        complete: async () => undefined,
    };
    return {
        transport,
        pendingCount: () => pending.length,
        /** Finishes the oldest pending part upload. */
        release: () => pending.shift()?.resolve(),
    };
}

/** Lets queued promise callbacks run. */
export const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
