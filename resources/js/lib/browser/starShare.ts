// Star, shared indicator and trash helpers over the 9.1 and 6.2 endpoints (task 19.4).
import { apiPost } from '../api';
import type { ItemKey } from './selection';

export type ItemKind = 'file' | 'folder';

export function parseKey(key: ItemKey): { kind: ItemKind; id: number } {
    const [kind, id] = key.split(':');
    return { kind: kind as ItemKind, id: Number(id) };
}

/** Unstar when every key is already starred, otherwise star (toolbar and menu toggle). */
export function nextStarState(keys: readonly ItemKey[], starred: ReadonlySet<ItemKey>): boolean {
    return keys.length === 0 || !keys.every((k) => starred.has(k));
}

/** POST /api/v1/stars/set for one item. Returns the starred state the server confirms. */
export async function setStar(key: ItemKey, starred: boolean): Promise<{ ok: boolean; message?: string }> {
    const { kind, id } = parseKey(key);
    const res = await apiPost('/api/v1/stars/set', { starrable_type: kind, starrable_id: id, starred });
    return { ok: res.success, message: res.message };
}

/** Keys the current user has starred, from POST /api/v1/starred. */
export async function fetchStarredKeys(): Promise<Set<ItemKey>> {
    const res = await apiPost<{ items: { id: number; item_type: ItemKind }[] }>('/api/v1/starred', {});
    const keys = new Set<ItemKey>();
    for (const item of res.data?.items ?? []) keys.add(`${item.item_type}:${item.id}` as ItemKey);
    return keys;
}

/**
 * Keys with at least one active Share_Link. There is no bulk endpoint, so each key is
 * asked through POST /api/v1/share-links/list; a refusal or error counts as not shared.
 */
export async function fetchSharedKeys(keys: readonly ItemKey[]): Promise<Set<ItemKey>> {
    const shared = new Set<ItemKey>();
    await Promise.all(
        keys.map(async (key) => {
            const { kind, id } = parseKey(key);
            try {
                const res = await apiPost<{ share_links: unknown[] }>('/api/v1/share-links/list', {
                    shareable_type: kind,
                    shareable_id: id,
                });
                if (res.success && (res.data?.share_links.length ?? 0) > 0) shared.add(key);
            } catch {
                // Not shareable by this user: no indicator.
            }
        }),
    );
    return shared;
}

export type TrashOperation = 'restore' | 'delete-permanently';

export function trashPath(kind: ItemKind, operation: TrashOperation): string {
    return `${kind === 'file' ? '/api/v1/file' : '/api/v1/folders'}/${operation}`;
}

/** Label for the days left before the trash purge; empty when the server sent none. */
export function daysRemainingLabel(days: number | undefined): string {
    if (days === undefined) return '';
    return days <= 0 ? 'Sắp bị xóa' : `Còn ${days} ngày`;
}
