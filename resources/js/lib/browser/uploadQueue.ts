/**
 * Upload queue: transfer state machine for chunked uploads (Requirements
 * 11.11 to 11.16). Framework free. A queue instance holds its state in a
 * closure; `getUploadQueue()` exposes one module-level instance so a
 * persistent layout can share it across Inertia page visits.
 *
 * Statuses: queued -> uploading -> completed | failed | expired.
 * `cancelled` is a client-only terminal status (not in the server set).
 * The network is reached only through the injected `UploadTransport`.
 */

export type TransferStatus = 'queued' | 'uploading' | 'completed' | 'failed' | 'expired' | 'cancelled';

export const MAX_CONCURRENT_UPLOADS = 3;

export interface InitRequest {
    fileName: string;
    size: number;
    folderId: number | null;
    /** Relative path for folder uploads (Requirement 11.8). */
    relativePath?: string;
    /** True when the upload replaces an existing file (Requirement 11.19). */
    replace?: boolean;
    /** File bytes; held client-side by the transport, never sent through the queue. */
    file?: Blob;
}

export interface InitResponse {
    sessionId: string;
    partCount: number;
}

export interface SessionInfo {
    /** Zero-based indexes of the parts the server already holds. */
    receivedParts: readonly number[];
    /** Server reports the session as expired (24 h limit). */
    expired?: boolean;
}

/** Server API used by the queue; the real implementation arrives with task 11. */
export interface UploadTransport {
    init(request: InitRequest, signal: AbortSignal): Promise<InitResponse>;
    getSession(sessionId: string, signal: AbortSignal): Promise<SessionInfo>;
    putPart(sessionId: string, index: number, signal: AbortSignal): Promise<void>;
    complete(sessionId: string, signal: AbortSignal): Promise<void>;
}

/** Transport implementations throw this when the server says the session expired. */
export class UploadSessionExpiredError extends Error {
    readonly expired = true;
    constructor(message = 'Upload session expired') {
        super(message);
        this.name = 'UploadSessionExpiredError';
    }
}

export interface EnqueueInput extends InitRequest {
    /** Display name of the target folder. */
    folderName?: string;
}

export interface Transfer {
    id: number;
    request: EnqueueInput;
    status: TransferStatus;
    /** 0 to 100. */
    progress: number;
    error: string | null;
    sessionId: string | null;
    partCount: number;
    receivedParts: readonly number[];
}

export interface BeforeUnloadTarget {
    addEventListener(type: 'beforeunload', listener: (event: BeforeUnloadEvent) => void): void;
    removeEventListener(type: 'beforeunload', listener: (event: BeforeUnloadEvent) => void): void;
}

export interface UploadQueueOptions {
    transport: UploadTransport;
    maxConcurrent?: number;
    /** Where the beforeunload guard is registered; defaults to `window` when present. */
    beforeUnloadTarget?: BeforeUnloadTarget | null;
}

export interface UploadQueue {
    enqueue(input: EnqueueInput): number;
    cancel(id: number): boolean;
    retry(id: number): boolean;
    /** Stable array reference until the state changes (useSyncExternalStore friendly). */
    getTransfers(): readonly Transfer[];
    subscribe(listener: () => void): () => void;
    hasUploading(): boolean;
    /** Resolves when no transfer is queued or uploading. */
    idle(): Promise<void>;
}

const TERMINAL: readonly TransferStatus[] = ['completed', 'failed', 'expired', 'cancelled'];

export function isTerminal(status: TransferStatus): boolean {
    return TERMINAL.includes(status);
}

export function canCancel(status: TransferStatus): boolean {
    return status === 'queued' || status === 'uploading';
}

export function canRetry(status: TransferStatus): boolean {
    return status === 'failed' || status === 'expired';
}

/** Indexes in `0..count-1` not present in `received`, ascending, deduplicated. */
export function missingParts(count: number, received: readonly number[]): number[] {
    const have = new Set(received);
    const out: number[] = [];
    for (let i = 0; i < count; i += 1) {
        if (!have.has(i)) out.push(i);
    }
    return out;
}

/** Whether any transfer is `uploading`; drives the beforeunload guard (11.16). */
export function anyUploading(transfers: readonly Pick<Transfer, 'status'>[]): boolean {
    return transfers.some((t) => t.status === 'uploading');
}

function percent(received: number, count: number): number {
    if (count <= 0) return 100;
    return Math.min(100, Math.floor((received / count) * 100));
}

function isExpiredError(error: unknown): boolean {
    return typeof error === 'object' && error !== null && (error as { expired?: unknown }).expired === true;
}

function errorMessage(error: unknown): string {
    return error instanceof Error && error.message !== '' ? error.message : 'Upload failed';
}

export function createUploadQueue(options: UploadQueueOptions): UploadQueue {
    const { transport } = options;
    const max = Math.max(1, options.maxConcurrent ?? MAX_CONCURRENT_UPLOADS);
    const target: BeforeUnloadTarget | null =
        options.beforeUnloadTarget !== undefined
            ? options.beforeUnloadTarget
            : typeof window !== 'undefined'
              ? (window as unknown as BeforeUnloadTarget)
              : null;

    let nextId = 1;
    let snapshot: readonly Transfer[] = [];
    /** FIFO of queued transfer ids. */
    let waiting: number[] = [];
    const controllers = new Map<number, AbortController>();
    const listeners = new Set<() => void>();
    let idleWaiters: Array<() => void> = [];
    let guardActive = false;

    const guard = (event: BeforeUnloadEvent): void => {
        event.preventDefault();
        // Legacy browsers need returnValue to show the prompt.
        event.returnValue = '';
    };

    function syncGuard(): void {
        const want = anyUploading(snapshot);
        if (!target || want === guardActive) return;
        if (want) target.addEventListener('beforeunload', guard);
        else target.removeEventListener('beforeunload', guard);
        guardActive = want;
    }

    function commit(next: readonly Transfer[]): void {
        snapshot = next;
        syncGuard();
        listeners.forEach((l) => l());
        if (!snapshot.some((t) => t.status === 'queued' || t.status === 'uploading')) {
            const waiters = idleWaiters;
            idleWaiters = [];
            waiters.forEach((w) => w());
        }
    }

    function patch(id: number, changes: Partial<Transfer>): void {
        commit(snapshot.map((t) => (t.id === id ? { ...t, ...changes } : t)));
    }

    function find(id: number): Transfer | undefined {
        return snapshot.find((t) => t.id === id);
    }

    function pump(): void {
        while (waiting.length > 0 && snapshot.filter((t) => t.status === 'uploading').length < max) {
            const id = waiting.shift() as number;
            const t = find(id);
            if (!t || t.status !== 'queued') continue;
            const controller = new AbortController();
            controllers.set(id, controller);
            patch(id, { status: 'uploading', error: null });
            void run(id, controller);
        }
    }

    /** Applies a change only while this run still owns the transfer. */
    function ownsRun(id: number, controller: AbortController): boolean {
        return controllers.get(id) === controller && !controller.signal.aborted;
    }

    async function run(id: number, controller: AbortController): Promise<void> {
        const { signal } = controller;
        try {
            const start = find(id);
            if (!start) return;
            let sessionId = start.sessionId;
            let partCount = start.partCount;
            if (sessionId === null) {
                const { folderName: _ignored, ...request } = start.request;
                void _ignored;
                const init = await transport.init(request, signal);
                if (!ownsRun(id, controller)) return;
                sessionId = init.sessionId;
                partCount = init.partCount;
                patch(id, { sessionId, partCount });
            }
            const info = await transport.getSession(sessionId, signal);
            if (!ownsRun(id, controller)) return;
            if (info.expired) throw new UploadSessionExpiredError();
            const received = new Set(info.receivedParts);
            patch(id, { receivedParts: [...received], progress: percent(received.size, partCount) });
            for (const index of missingParts(partCount, [...received])) {
                await transport.putPart(sessionId, index, signal);
                if (!ownsRun(id, controller)) return;
                received.add(index);
                patch(id, { receivedParts: [...received], progress: percent(received.size, partCount) });
            }
            await transport.complete(sessionId, signal);
            if (!ownsRun(id, controller)) return;
            patch(id, { status: 'completed', progress: 100, error: null });
        } catch (error) {
            if (!ownsRun(id, controller)) return;
            if (isExpiredError(error)) {
                patch(id, { status: 'expired', error: errorMessage(error) });
            } else {
                patch(id, { status: 'failed', error: errorMessage(error) });
            }
        } finally {
            if (controllers.get(id) === controller) controllers.delete(id);
            pump();
        }
    }

    return {
        enqueue(input) {
            const id = nextId;
            nextId += 1;
            const transfer: Transfer = {
                id,
                request: input,
                status: 'queued',
                progress: 0,
                error: null,
                sessionId: null,
                partCount: 0,
                receivedParts: [],
            };
            waiting.push(id);
            commit([...snapshot, transfer]);
            pump();
            return id;
        },

        cancel(id) {
            const t = find(id);
            if (!t || !canCancel(t.status)) return false;
            waiting = waiting.filter((w) => w !== id);
            const controller = controllers.get(id);
            controllers.delete(id);
            patch(id, { status: 'cancelled', error: null });
            controller?.abort();
            pump();
            return true;
        },

        retry(id) {
            const t = find(id);
            if (!t || !canRetry(t.status)) return false;
            // Expired sessions cannot be resumed: start a new one.
            const changes: Partial<Transfer> =
                t.status === 'expired'
                    ? { status: 'queued', error: null, sessionId: null, partCount: 0, receivedParts: [], progress: 0 }
                    : { status: 'queued', error: null };
            waiting.push(id);
            patch(id, changes);
            pump();
            return true;
        },

        getTransfers: () => snapshot,

        subscribe(listener) {
            listeners.add(listener);
            return () => {
                listeners.delete(listener);
            };
        },

        hasUploading: () => anyUploading(snapshot),

        idle() {
            if (!snapshot.some((t) => t.status === 'queued' || t.status === 'uploading')) {
                return Promise.resolve();
            }
            return new Promise<void>((resolve) => {
                idleWaiters.push(resolve);
            });
        },
    };
}

let shared: UploadQueue | null = null;

/** Configure the module-level queue once (the transport arrives with task 11). */
export function configureUploadQueue(options: UploadQueueOptions): UploadQueue {
    shared = createUploadQueue(options);
    return shared;
}

/** The module-level queue; throws when `configureUploadQueue` was not called. */
export function getUploadQueue(): UploadQueue {
    if (!shared) throw new Error('Upload queue is not configured');
    return shared;
}
