/**
 * Long-poll of the server change log (docs/ke-hoach-delta-sync.md, P5): start at the
 * current cursor, then ask `POST /api/v1/changes` for rows after it, letting the server
 * hold the request up to `wait` seconds when nothing changed. Framework free; the React
 * side is `useChangeFeed`.
 */
import { isCsrfFailure, PAGE_EXPIRED_MESSAGE, xsrfToken, type ApiEnvelope } from '../api';
import type { FetchLike } from './uploadTransport';

export interface Change {
    id: number;
    folder_id: number;
    previous_folder_id: number | null;
    /** Parent of a changed folder (null for files: `folder_id` is their folder). */
    parent_folder_id: number | null;
    item_type: 'file' | 'folder';
    item_id: number;
    action: string;
    version: number | null;
    actor_id: number | null;
}

interface ChangesData {
    changes: Change[];
    next_cursor: number;
    has_more: boolean;
}

/** Seconds the server may hold a request; below the server's idle timeout. */
export const LONG_POLL_SECONDS = 25;
const RETRY_MS = 5000;

class CursorExpiredError extends Error {}

/** True when `change` alters what a listing of `folderId` shows. */
export function touchesFolder(change: Change, folderId: number): boolean {
    return (
        change.folder_id === folderId || change.previous_folder_id === folderId || change.parent_folder_id === folderId
    );
}

export interface FollowOptions {
    signal: AbortSignal;
    onChanges: (changes: Change[]) => void;
    /** The cursor fell behind the pruned log (HTTP 410): changes were lost, reload everything. */
    onExpired?: () => void;
    fetch?: FetchLike;
    token?: () => string;
    wait?: number;
    retryMs?: number;
}

function sleep(ms: number, signal: AbortSignal): Promise<void> {
    return new Promise((resolve) => {
        const timer = setTimeout(resolve, ms);
        signal.addEventListener('abort', () => {
            clearTimeout(timer);
            resolve();
        });
    });
}

/**
 * Follows the change log until `signal` aborts; network errors retry after `retryMs`. An
 * expired cursor restarts from the current one after `onExpired`.
 */
export async function followChanges(options: FollowOptions): Promise<void> {
    const { signal, onChanges } = options;
    const doFetch: FetchLike = options.fetch ?? ((input, init) => fetch(input, init));
    const token = options.token ?? xsrfToken;
    const wait = options.wait ?? LONG_POLL_SECONDS;
    const retryMs = options.retryMs ?? RETRY_MS;

    async function post<T>(path: string, body: Record<string, unknown>): Promise<T> {
        const res = await doFetch(path, {
            method: 'POST',
            credentials: 'same-origin',
            headers: {
                'Content-Type': 'application/json',
                Accept: 'application/json',
                'X-XSRF-TOKEN': token(),
            },
            body: JSON.stringify(body),
            signal,
        });
        if (isCsrfFailure(res)) throw new Error(PAGE_EXPIRED_MESSAGE);
        if (res.status === 410) throw new CursorExpiredError();
        const json = (await res.json()) as ApiEnvelope<T>;
        if (!res.ok || !json.success || !json.data) throw new Error(json.message ?? `HTTP ${res.status}`);
        return json.data;
    }

    let cursor: number | null = null;
    while (!signal.aborted) {
        try {
            if (cursor === null) {
                cursor = (await post<{ cursor: number }>('/api/v1/changes/cursor', {})).cursor;
                continue;
            }
            const data: ChangesData = await post<ChangesData>('/api/v1/changes', { cursor, wait });
            cursor = data.next_cursor;
            if (data.changes.length > 0) onChanges(data.changes);
        } catch (error) {
            if (signal.aborted) return;
            if (error instanceof CursorExpiredError) {
                cursor = null;
                options.onExpired?.();
                continue;
            }
            await sleep(retryMs, signal);
        }
    }
}
