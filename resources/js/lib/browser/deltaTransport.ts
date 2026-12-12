/**
 * Delta `UploadTransport` (docs/ke-hoach-delta-sync.md, P4/P5): the file is cut with
 * FastCDC, the server answers which chunk hashes it still needs, only those are sent,
 * then a commit assembles the file. Re-uploading a lightly edited file sends only the
 * changed chunks. Same queue contract as the session transport: `partCount` is the number
 * of chunks to send, and resending a chunk is harmless, so a retry resends all of them.
 *
 * `createRoutingTransport` sends small, plain file uploads here and everything else
 * (folder uploads with a relative path, files above `DELTA_MAX_BYTES`, empty files,
 * browsers without `crypto.subtle`) through the session transport.
 */
import { isCsrfFailure, PAGE_EXPIRED_MESSAGE, xsrfToken, type ApiEnvelope } from '../api';
import { chunkFile, DEFAULT_CHUNKER, type ChunkerParams, type ChunkInfo } from './chunker';
import {
    UploadSessionExpiredError,
    type InitRequest,
    type InitResponse,
    type SessionInfo,
    type UploadTransport,
} from './uploadQueue';
import type { FetchLike } from './uploadTransport';

/** The server assembles a commit in memory; larger files go through upload sessions. */
export const DELTA_MAX_BYTES = 64 << 20;

interface Held {
    file: Blob;
    /** Chunks the server asked for, one per hash, in file order. */
    missing: ChunkInfo[];
}

interface NegotiationData {
    negotiation_id: number;
    missing: string[];
}

export interface DeltaUploadTransport extends UploadTransport {
    accepts(request: InitRequest): boolean;
}

export interface DeltaTransportOptions {
    fetch?: FetchLike;
    token?: () => string;
    chunker?: ChunkerParams;
}

async function readEnvelope<T>(res: Response): Promise<ApiEnvelope<T>> {
    if (isCsrfFailure(res)) throw new Error(PAGE_EXPIRED_MESSAGE);
    const json = (await res.json().catch(() => ({}))) as ApiEnvelope<T>;
    if (!res.ok || json.success === false) {
        const message = json.message ?? `HTTP ${res.status}`;
        if (res.status === 404) throw new UploadSessionExpiredError(message);
        throw new Error(message);
    }
    return json;
}

export function createDeltaUploadTransport(options: DeltaTransportOptions = {}): DeltaUploadTransport {
    const doFetch: FetchLike = options.fetch ?? ((input, init) => fetch(input, init));
    const token = options.token ?? xsrfToken;
    const params = options.chunker ?? DEFAULT_CHUNKER;
    const held = new Map<string, Held>();

    function headers(extra: Record<string, string> = {}): Record<string, string> {
        return { Accept: 'application/json', 'X-XSRF-TOKEN': token(), ...extra };
    }

    async function postJson<T>(path: string, body: Record<string, unknown>, signal: AbortSignal) {
        const res = await doFetch(path, {
            method: 'POST',
            credentials: 'same-origin',
            headers: headers({ 'Content-Type': 'application/json' }),
            body: JSON.stringify(body),
            signal,
        });
        return readEnvelope<T>(res);
    }

    function holding(sessionId: string): Held {
        const entry = held.get(sessionId);
        if (!entry) throw new Error('The file for this upload is no longer available');
        return entry;
    }

    return {
        accepts(request: InitRequest): boolean {
            return (
                request.file !== undefined &&
                request.folderId !== null &&
                !request.relativePath &&
                request.size > 0 &&
                request.size <= DELTA_MAX_BYTES &&
                typeof crypto !== 'undefined' &&
                crypto.subtle !== undefined
            );
        },

        async init(request: InitRequest, signal: AbortSignal): Promise<InitResponse> {
            if (request.folderId === null) throw new Error('Choose a folder to upload into');
            if (!request.file) throw new Error('No file to upload');
            const chunks = await chunkFile(request.file, params, signal);
            const json = await postJson<NegotiationData>(
                '/api/v1/chunk-negotiations',
                {
                    folder_id: request.folderId,
                    name: request.fileName,
                    size: request.size,
                    chunks: chunks.map(({ hash, size }) => ({ hash, size })),
                },
                signal,
            );
            const data = json.data;
            if (!data) throw new Error('Unexpected response from the server');
            const wanted = new Set(data.missing);
            const missing: ChunkInfo[] = [];
            for (const chunk of chunks) {
                if (wanted.delete(chunk.hash)) missing.push(chunk);
            }
            const sessionId = String(data.negotiation_id);
            held.set(sessionId, { file: request.file, missing });
            return { sessionId, partCount: missing.length };
        },

        async getSession(sessionId: string): Promise<SessionInfo> {
            // Negotiations have no status call; resending a chunk is harmless.
            holding(sessionId);
            return { receivedParts: [] };
        },

        async putPart(sessionId: string, index: number, signal: AbortSignal): Promise<void> {
            const { file, missing } = holding(sessionId);
            const chunk = missing[index];
            if (!chunk) throw new Error(`No chunk ${index} in this upload`);
            const res = await doFetch(`/api/v1/chunks?hash=${chunk.hash}`, {
                method: 'PUT',
                credentials: 'same-origin',
                headers: headers({ 'Content-Type': 'application/octet-stream' }),
                body: file.slice(chunk.offset, chunk.offset + chunk.size),
                signal,
            });
            await readEnvelope(res);
        },

        async complete(sessionId: string, signal: AbortSignal): Promise<void> {
            await postJson('/api/v1/file-commits', { negotiation_id: Number(sessionId) }, signal);
            held.delete(sessionId);
        },
    };
}

const DELTA = 'd:';
const SESSION = 's:';

/** Picks the delta transport when it accepts the upload, the session transport otherwise. */
export function createRoutingTransport(delta: DeltaUploadTransport, sessions: UploadTransport): UploadTransport {
    function route(sessionId: string): [UploadTransport, string] {
        if (sessionId.startsWith(DELTA)) return [delta, sessionId.slice(DELTA.length)];
        if (sessionId.startsWith(SESSION)) return [sessions, sessionId.slice(SESSION.length)];
        throw new Error(`Unknown upload id ${sessionId}`);
    }
    return {
        async init(request, signal) {
            const [transport, prefix] = delta.accepts(request) ? [delta, DELTA] : [sessions, SESSION];
            const started = await transport.init(request, signal);
            return { ...started, sessionId: prefix + started.sessionId };
        },
        getSession(sessionId, signal) {
            const [transport, id] = route(sessionId);
            return transport.getSession(id, signal);
        },
        putPart(sessionId, index, signal) {
            const [transport, id] = route(sessionId);
            return transport.putPart(id, index, signal);
        },
        complete(sessionId, signal) {
            const [transport, id] = route(sessionId);
            return transport.complete(id, signal);
        },
    };
}
