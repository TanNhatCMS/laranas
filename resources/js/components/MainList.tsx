import { useMemo, useState } from 'react';
import type { FileItem, Folder, Item, Permissions } from '../types/models';
import { isFile } from '../types/models';
import { DEFAULT_SORT, nextSort, sortItems } from '../lib/browser/sort';
import type { SortColumn, SortState } from '../lib/browser/sort';
import { EMPTY_SELECTION, isSelected, selectAll, toggle } from '../lib/browser/selection';
import type { Selection } from '../lib/browser/selection';
import { selectionForDrag, validateDrop } from '../lib/browser/dnd';
import type { DropRejection } from '../lib/browser/dnd';
import type { DropTarget, MainListProps as ShellListProps } from './browserTypes';
import ItemRow from './ItemRow';
import ItemTile from './ItemTile';
import { DRAG_MIME, canEditItem, keyOf, parseDragKeys, toBrowserItem } from './mainListTypes';
import type { ItemHandlers } from './mainListTypes';

/**
 * Contract shared with BrowserShell (`MainListProps` in browserTypes.ts). Every shell prop is
 * optional here so existing pages keep working: sort and selection fall back to internal state.
 */
interface MainListProps extends ItemHandlers, Partial<ShellListProps> {
    items: Item[];
    /** Quyen cua user hien tai tren folder dang mo (null = dung quyen rieng tung item). */
    permissions?: Permissions | null;
    trashed?: boolean;
    /** Selection mode on narrow layouts: checkboxes always visible. */
    selectionMode?: boolean;
    /** Narrow_Layout: 44 by 44 CSS pixel touch targets (Requirement 19.6). */
    touch?: boolean;
    /** Narrow_Layout: a held press on a row or tile (Requirement 19.2). */
    onLongPress?: (item: Item) => void;
    /** Ancestor folder keys (`folder:<id>`) of a folder, as sent with the listing. */
    getAncestry?: (folder: Folder) => string[];
    /** Feedback when a drop is rejected (target is dragged item, inside it, or not editable). */
    onDropRejected?: (reason: DropRejection, target: Folder) => void;
    /** Thumbnail URL for an image file, when one exists (endpoint arrives with task 10.2). */
    thumbnailUrl?: (file: FileItem) => string | null | undefined;
    /** True for items with an active Share_Link. */
    sharedIndicator?: (item: Item) => boolean;
    /** True for items the current user has starred. */
    isStarred?: (item: Item) => boolean;
    /** Key of the item shown with an inline name editor. */
    renamingKey?: string | null;
    onRenameCommit?: (item: Item, name: string) => void;
    onRenameCancel?: () => void;
}

const HEADERS: { column: SortColumn; label: string; className: string }[] = [
    { column: 'name', label: 'Tên', className: 'min-w-0 flex-1 text-left' },
    { column: 'size', label: 'Kích thước', className: 'hidden w-20 shrink-0 text-right sm:block' },
    { column: 'modified', label: 'Sửa đổi', className: 'hidden w-40 shrink-0 text-left md:block' },
];

export default function MainList(props: MainListProps) {
    const { items, trashed = false, view = 'list', browserItems } = props;

    const [localSort, setLocalSort] = useState<SortState>(DEFAULT_SORT);
    const [localSelection, setLocalSelection] = useState<Selection>(EMPTY_SELECTION);
    const [dropKey, setDropKey] = useState<string | null>(null);

    const sort = props.sort ?? localSort;
    const selection = props.selection ?? localSelection;
    const setSort = (column: SortColumn) =>
        props.onSortChange ? props.onSortChange(column) : setLocalSort(nextSort(localSort, column));
    const setSelection = (s: Selection) =>
        props.onSelectionChange ? props.onSelectionChange(s) : setLocalSelection(s);

    const sorted = useMemo(() => sortItems(items, sort.column, sort.direction), [items, sort]);

    if (items.length === 0) {
        return (
            <p className="py-10 text-center text-sm text-gray-500">{trashed ? 'Thùng rác trống.' : 'Thư mục trống.'}</p>
        );
    }

    const open = (item: Item) => {
        if (props.onOpen) props.onOpen(item);
        else if (isFile(item)) props.onViewFile?.(item);
        else props.onOpenFolder?.(item);
    };

    const allSelected = sorted.every((i) => isSelected(selection, keyOf(i)));
    const someSelected = !allSelected && sorted.some((i) => isSelected(selection, keyOf(i)));
    const showCheckbox = props.selectionMode === true || selection.keys.length > 0;

    const onDragStart = (item: Item, e: React.DragEvent) => {
        const keys = selectionForDrag(selection.keys, keyOf(item));
        e.dataTransfer.setData(DRAG_MIME, JSON.stringify(keys));
        e.dataTransfer.effectAllowed = 'move';
    };

    const onDragOverFolder = (folder: Folder, e: React.DragEvent) => {
        if (trashed || !Array.from(e.dataTransfer.types).includes(DRAG_MIME)) return;
        e.preventDefault();
        setDropKey(keyOf(folder));
    };

    const onDragLeaveFolder = (folder: Folder) => {
        setDropKey((k) => (k === keyOf(folder) ? null : k));
    };

    const onDropOnFolder = (folder: Folder, e: React.DragEvent) => {
        setDropKey(null);
        if (trashed) return;
        const keys = parseDragKeys(e);
        if (keys.length === 0) return;
        e.preventDefault();
        const dragged = sorted.filter((i) => keys.includes(keyOf(i)));
        if (dragged.length === 0) return;
        const target = { key: keyOf(folder), canEdit: canEditTarget(folder) };
        const result = validateDrop(
            dragged.map((i) => toBrowserItem(i, browserItems?.get(keyOf(i)))),
            target,
            props.getAncestry?.(folder) ?? [],
        );
        if (result.ok) {
            const dropTarget: DropTarget = { folderId: folder.id };
            props.onDropItems?.(
                keys.filter((k) => dragged.some((d) => keyOf(d) === k)),
                dropTarget,
            );
        } else props.onDropRejected?.(result.reason, folder);
    };

    const canEditTarget = (folder: Folder) => canEditItem(folder, browserItems?.get(keyOf(folder)));

    const ItemView = view === 'grid' ? ItemTile : ItemRow;

    return (
        <div>
            <div className="flex items-center gap-3 border-b border-gray-200 px-2 py-1 text-xs font-semibold text-gray-600">
                <label className={props.touch ? 'flex h-11 w-11 shrink-0 items-center justify-center' : 'contents'}>
                    <input
                        type="checkbox"
                        aria-label="Chọn tất cả"
                        checked={allSelected}
                        ref={(el) => {
                            if (el) el.indeterminate = someSelected;
                        }}
                        onChange={() => setSelection(allSelected ? EMPTY_SELECTION : selectAll(sorted))}
                    />
                </label>
                <span className="w-6 shrink-0" aria-hidden />
                {HEADERS.map((h) => {
                    const active = sort.column === h.column;
                    return (
                        <button
                            key={h.column}
                            type="button"
                            className={`${h.className} ${props.touch ? 'min-h-11' : ''}`}
                            aria-sort={active ? (sort.direction === 'asc' ? 'ascending' : 'descending') : 'none'}
                            onClick={() => setSort(h.column)}
                        >
                            {h.label}
                            {active && <span aria-hidden>{sort.direction === 'asc' ? ' ▲' : ' ▼'}</span>}
                        </button>
                    );
                })}
                <span className="w-8 shrink-0" aria-hidden />
            </div>
            <ul
                className={
                    view === 'grid'
                        ? 'grid grid-cols-2 gap-3 p-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6'
                        : 'divide-y divide-gray-200'
                }
            >
                {sorted.map((item) => {
                    const key = keyOf(item);
                    const bi = browserItems?.get(key);
                    return (
                        <ItemView
                            key={key}
                            item={item}
                            browserItem={bi}
                            trashed={trashed}
                            selected={isSelected(selection, key)}
                            showCheckbox={showCheckbox}
                            touch={props.touch}
                            onLongPress={props.onLongPress}
                            onToggleSelect={(i) => setSelection(toggle(selection, keyOf(i)))}
                            onOpen={open}
                            onContextMenu={props.onContextMenu}
                            draggable={!trashed && canEditItem(item, bi)}
                            onDragStart={onDragStart}
                            dropActive={dropKey === key}
                            onDragOverFolder={onDragOverFolder}
                            onDragLeaveFolder={onDragLeaveFolder}
                            onDropOnFolder={onDropOnFolder}
                            thumbnailUrl={props.thumbnailUrl}
                            sharedIndicator={props.sharedIndicator}
                            starred={props.isStarred?.(item) ?? false}
                            renaming={props.renamingKey === key}
                            siblingNames={
                                props.renamingKey === key
                                    ? items
                                          .filter((i) => keyOf(i) !== key && isFile(i) === isFile(item))
                                          .map((i) => i.name)
                                    : undefined
                            }
                            onRenameCommit={props.onRenameCommit}
                            onRenameCancel={props.onRenameCancel}
                            onOpenFolder={props.onOpenFolder}
                            onViewFile={props.onViewFile}
                            onRename={props.onRename}
                            onDelete={props.onDelete}
                            onRestore={props.onRestore}
                            onDeletePermanently={props.onDeletePermanently}
                            onToggleShortcut={props.onToggleShortcut}
                            onManageUsers={props.onManageUsers}
                            onShare={props.onShare}
                            onDownload={props.onDownload}
                            onToggleStar={props.onToggleStar}
                        />
                    );
                })}
            </ul>
        </div>
    );
}
