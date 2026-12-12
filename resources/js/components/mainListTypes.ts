// Shared types and helpers for MainList, ItemRow, ItemTile and ItemMenu (task 19.2).
// Prop contracts shared with BrowserShell live in browserTypes.ts.

import type { FileItem, Folder, Item } from '../types/models';
import { isFile } from '../types/models';
import { itemKey } from '../lib/browser/selection';
import type { ItemKey } from '../lib/browser/selection';
import { availableActions } from '../lib/browser/actions';
import type { BrowserAction } from '../lib/browser/actions';
import type { BrowserItem } from '../lib/browser/types-actions';

/** MIME type that carries the dragged item keys (JSON array of strings). */
export const DRAG_MIME = 'application/x-laranas-items';

/** Optional per-item callbacks; the menu only offers entries whose handler exists. */
export interface ItemHandlers {
    onOpenFolder?: (folder: Folder) => void;
    onViewFile?: (file: FileItem) => void;
    onRename?: (item: Item) => void;
    onDelete?: (item: Item) => void;
    onRestore?: (item: Item) => void;
    onDeletePermanently?: (item: Item) => void;
    onToggleShortcut?: (item: Item) => void;
    onManageUsers?: (folder: Folder) => void;
    onShare?: (item: Item) => void;
    onDownload?: (item: Item) => void;
    onToggleStar?: (item: Item) => void;
}

export interface ItemViewProps extends ItemHandlers {
    item: Item;
    /** Permission data from the page; falls back to `item.permissions`. */
    browserItem?: BrowserItem;
    trashed: boolean;
    selected: boolean;
    /** Show the checkbox even without hover (selection mode or non-empty Selection). */
    showCheckbox: boolean;
    onToggleSelect: (item: Item) => void;
    /** Narrow_Layout: controls get a 44 by 44 CSS pixel hit area (Requirement 19.6). */
    touch?: boolean;
    /** Narrow_Layout: a held press enters selection mode with this item selected (Requirement 19.2). */
    onLongPress?: (item: Item) => void;
    onOpen: (item: Item) => void;
    /** When set, the per-row "..." button and right click call this instead of the inline menu. */
    onContextMenu?: (item: Item, position: { x: number; y: number }) => void;
    draggable: boolean;
    onDragStart: (item: Item, event: React.DragEvent) => void;
    dropActive: boolean;
    /** Only folder rows and tiles use the drop callbacks. */
    onDragOverFolder: (folder: Folder, event: React.DragEvent) => void;
    onDragLeaveFolder: (folder: Folder, event: React.DragEvent) => void;
    onDropOnFolder: (folder: Folder, event: React.DragEvent) => void;
    thumbnailUrl?: (file: FileItem) => string | null | undefined;
    sharedIndicator?: (item: Item) => boolean;
    /** True when the current user has starred the item (row menu shows Bỏ sao). */
    starred?: boolean;
    /** Signed-in user's id: their files show "tôi" as owner. */
    currentUserId?: number;
    /** Inline rename: the row or tile shows a name editor while true. */
    renaming?: boolean;
    siblingNames?: readonly string[];
    onRenameCommit?: (item: Item, name: string) => void;
    onRenameCancel?: () => void;
}

export function keyOf(item: Item): ItemKey {
    return itemKey(item);
}

export function can(item: Item, key: 'create' | 'read' | 'update' | 'delete'): boolean {
    const p = item.permissions ?? null;
    return p ? p[key] : true;
}

/** Item is visible but not editable by the current user (lock icon). */
export function isReadOnly(item: Item, bi?: BrowserItem): boolean {
    if (bi) return bi.permissions.readOnly === true;
    return item.permissions != null && !item.permissions.update;
}

export function canEditItem(item: Item, bi?: BrowserItem): boolean {
    if (bi) return bi.permissions.canEdit && !bi.permissions.readOnly;
    return can(item, 'update');
}

export function toBrowserItem(item: Item, bi?: BrowserItem): BrowserItem {
    if (bi) return bi;
    return {
        key: keyOf(item),
        id: item.id,
        kind: isFile(item) ? 'file' : 'folder',
        name: item.name,
        permissions: {
            canView: can(item, 'read'),
            canEdit: can(item, 'update'),
            canDownload: can(item, 'read'),
            canShare: can(item, 'update'),
            readOnly: isReadOnly(item),
        },
    };
}

export function actionsFor(item: Item, bi?: BrowserItem): BrowserAction[] {
    return availableActions([toBrowserItem(item, bi)]);
}

export function fileIcon(item: Item): string {
    if (!isFile(item)) return '📁';
    switch (item.type) {
        case 'link':
            return '🔗';
        case 'image':
            return '🖼️';
        case 'video':
            return '🎬';
        case 'audio':
            return '🎵';
        default:
            return '📄';
    }
}

export function parseDragKeys(event: React.DragEvent): ItemKey[] {
    try {
        const raw = event.dataTransfer.getData(DRAG_MIME);
        const parsed: unknown = raw ? JSON.parse(raw) : [];
        return Array.isArray(parsed)
            ? parsed.filter((k): k is ItemKey => typeof k === 'string' && /^(file|folder):\d+$/.test(k))
            : [];
    } catch {
        return [];
    }
}
