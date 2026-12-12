/**
 * `UploadTransport` for the public file-request endpoint (Requirements 14.4, 14.5, 14.7).
 *
 * The endpoint takes the whole file in one multipart request (`token` + `files[]`), so every
 * transfer has exactly one part and no server session. HTTP 413 and 410 get fixed messages.
 */
import { isCsrfFailure, PAGE_EXPIRED_MESSAGE, xsrfToken, type ApiEnvelope } from '../api';
import type { InitRequest, InitResponse, SessionInfo, UploadTransport } from './uploadQueue';

export const FILE_REQUEST_UPLOAD_PATH = '/api/v1/file-requests/upload';
export const QUOTA_MESSAGE = 'The owner of this link has run out of storage space, so the file cannot be uploaded.';
export const EXPIRED_MESSAGE = 'This file request link has expired.';

export type FetchLike = (input: string, init?: RequestInit) => Promise<Response>;

export interface FileRequestTransportOptions {
    fetch?: FetchLike;
    token?: () => string;
    /** Called with the HTTP status of every rejected upload, for page-level messages. */
    onRejected?: (status: number) => void;
}

/** Message shown for a rejected upload. */
export function rejectionMessage(status: number, serverMessage?: string): string {
    if (status === 413) return QUOTA_MESSAGE;
    if (status === 410) return EXPIRED_MESSAGE;
    return serverMessage && serverMessage !== '' ? serverMessage : `Upload failed (HTTP ${status})`;
}

export function createFileRequestTransport(
    requestToken: string,
    options: FileRequestTransportOptions = {},
): UploadTransport {
    const doFetch: FetchLike = options.fetch ?? ((input, init) => fetch(input, init));
    const csrf = options.token ?? xsrfToken;
    const held = new Map<string, Blob & { name?: string }>();
    let next = 1;

    return {
        async init(request: InitRequest): Promise<InitResponse> {
            if (!request.file) throw new Error('No file to upload');
            const sessionId = `fr-${next}`;
            next += 1;
            held.set(sessionId, request.file);
            return { sessionId, partCount: 1 };
        },

        async getSession(): Promise<SessionInfo> {
            return { receivedParts: [] };
        },

        async putPart(sessionId: string, _index: number, signal: AbortSignal): Promise<void> {
            const file = held.get(sessionId);
            if (!file) throw new Error('The file for this upload is no longer available');
            const form = new FormData();
            form.append('token', requestToken);
            form.append('files[]', file, file.name ?? 'file');
            const res = await doFetch(FILE_REQUEST_UPLOAD_PATH, {
                method: 'POST',
                credentials: 'same-origin',
                headers: { Accept: 'application/json', 'X-XSRF-TOKEN': csrf() },
                body: form,
                signal,
            });
            if (isCsrfFailure(res)) {
                options.onRejected?.(res.status);
                throw new Error(PAGE_EXPIRED_MESSAGE);
            }
            const json = (await res.json().catch(() => ({}))) as ApiEnvelope;
            if (!res.ok || json.success === false) {
                options.onRejected?.(res.status);
                throw new Error(rejectionMessage(res.status, json.message));
            }
        },

        async complete(sessionId: string): Promise<void> {
            held.delete(sessionId);
        },
    };
}
