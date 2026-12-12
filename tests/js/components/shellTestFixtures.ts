// Test-only builders shared by the shell component tests (task 19.5).
import { itemKey, type ItemKey } from '@/lib/browser/selection';
import type { BrowserItem } from '@/lib/browser/types-actions';
import type { FileItem, Folder, Item } from '@/types/models';
import { DRAG_MIME } from '@/components/mainListTypes';

export function makeFolder(id: number, name: string, extra: Partial<Folder> = {}): Folder {
    return {
        id,
        name,
        folder_id: null,
        created_at: '2024-01-01T00:00:00Z',
        updated_at: '2024-01-01T00:00:00Z',
        permission: 'admin',
        app_list_user: { admin: [], editors: [], viewers: [] },
        ...extra,
    };
}

export function makeFile(id: number, name: string, size = 100, extra: Partial<FileItem> = {}): FileItem {
    return {
        id,
        name,
        size,
        folder_id: 1,
        path: `/${name}`,
        _size: String(size),
        type: 'document',
        upload_by: 'tester',
        created_at: '2024-01-01T00:00:00Z',
        updated_at: '2024-01-01T00:00:00Z',
        ...extra,
    };
}

export function browserItemFor(item: Item, canEdit = true): BrowserItem {
    const key = itemKey(item);
    return {
        key,
        id: item.id,
        kind: key.startsWith('file') ? 'file' : 'folder',
        name: item.name,
        permissions: { canView: true, canEdit, canDownload: true, canShare: canEdit, readOnly: !canEdit },
    };
}

export function browserItemsFor(
    items: readonly Item[],
    readOnlyKeys: readonly ItemKey[] = [],
): Map<ItemKey, BrowserItem> {
    return new Map(items.map((i) => [itemKey(i), browserItemFor(i, !readOnlyKeys.includes(itemKey(i)))]));
}

/** Minimal DataTransfer double that keeps data between drag events. */
export function makeDataTransfer() {
    const data = new Map<string, string>();
    return {
        effectAllowed: 'all',
        dropEffect: 'move',
        setData: (type: string, value: string) => void data.set(type, value),
        getData: (type: string) => data.get(type) ?? '',
        get types() {
            return [...data.keys()];
        },
    };
}

export { DRAG_MIME };
