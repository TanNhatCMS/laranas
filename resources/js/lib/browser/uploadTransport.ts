/**
 * Real `UploadTransport` for the chunk API (`/api/v1/upload/*`, Requirements 11.1 to 11.13).
 *
 * The queue never sees file bytes. The caller puts the `File` on the init request (`file`); the
 * transport keeps it, with the part size the server chose, under the session id for as long as
 * the transfer can still need it (retry resumes with the same bytes) and drops it on completion.
 */
import { isCsrfFailure, PAGE_EXPIRED_MESSAGE, xsrfToken, type ApiEnvelope } from '../api';
import {
    UploadSessionExpiredError,
    type InitRequest,
    type InitResponse,
    type SessionInfo,
    type UploadTransport,
} from './uploadQueue';

interface Held {
    file: Blob;
    partSize: number;
}

interface InitData {
    session_id: number;
    part_size: number;
    part_count: number;
}

interface StatusData {
    status: string;
    part_size: number;
    part_count: number;
    received_parts: number[];
}

export type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;

export interface HttpUploadTransportOptions {
    fetch?: FetchLike;
    /** CSRF token source; defaults to the XSRF-TOKEN cookie. */
    token?: () => string;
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

export function createHttpUploadTransport(options: HttpUploadTransportOptions = {}): UploadTransport {
    const doFetch: FetchLike = options.fetch ?? ((input, init) => fetch(input, init));
    const token = options.token ?? xsrfToken;
    const held = new Map<string, Held>();

    function headers(extra: Record<string, string> = {}): Record<string, string> {
        return { Accept: 'application/json', 'X-XSRF-TOKEN': token(), ...extra };
    }

    async function postJson<T>(
        path: string,
        body: Record<string, unknown>,
        signal: AbortSignal,
    ): Promise<ApiEnvelope<T>> {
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
        async init(request: InitRequest, signal: AbortSignal): Promise<InitResponse> {
            if (request.folderId === null) throw new Error('Choose a folder to upload into');
            if (!request.file) throw new Error('No file to upload');
            const body: Record<string, unknown> = { folder_id: request.folderId, size: request.size };
            if (request.relativePath) body.relative_path = request.relativePath;
            else body.file_name = request.fileName;
            const json = await postJson<InitData>('/api/v1/upload/init', body, signal);
            const data = json.data;
            if (!data) throw new Error('Unexpected response from the server');
            const sessionId = String(data.session_id);
            held.set(sessionId, { file: request.file, partSize: data.part_size });
            return { sessionId, partCount: data.part_count };
        },

        async getSession(sessionId: string, signal: AbortSignal): Promise<SessionInfo> {
            const json = await postJson<StatusData>('/api/v1/upload/status', { session_id: Number(sessionId) }, signal);
            const data = json.data;
            if (!data) throw new Error('Unexpected response from the server');
            if (data.status === 'expired') {
                held.delete(sessionId);
                return { receivedParts: [], expired: true };
            }
            const entry = held.get(sessionId);
            if (entry) entry.partSize = data.part_size;
            return { receivedParts: data.received_parts };
        },

        async putPart(sessionId: string, index: number, signal: AbortSignal): Promise<void> {
            const { file, partSize } = holding(sessionId);
            const body = file.slice(index * partSize, Math.min(file.size, (index + 1) * partSize));
            const res = await doFetch(
                `/api/v1/upload/part?session_id=${encodeURIComponent(sessionId)}&index=${index}`,
                {
                    method: 'PUT',
                    credentials: 'same-origin',
                    headers: headers({ 'Content-Type': 'application/octet-stream' }),
                    body,
                    signal,
                },
            );
            await readEnvelope(res);
        },

        async complete(sessionId: string, signal: AbortSignal): Promise<void> {
            await postJson('/api/v1/upload/complete', { session_id: Number(sessionId) }, signal);
            held.delete(sessionId);
        },
    };
}
