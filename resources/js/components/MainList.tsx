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
    /** Signed-in user's id: their files show "tôi" in the owner column. */
    currentUserId?: number;
}

const HEADERS: { column: SortColumn | null; label: string; className: string }[] = [
    { column: 'name', label: 'Tên', className: 'min-w-0 flex-1 text-left' },
    { column: null, label: 'Chủ sở hữu', className: 'hidden w-48 shrink-0 text-left lg:block' },
    { column: 'modified', label: 'Ngày sửa đổi', className: 'hidden w-44 shrink-0 text-left md:block' },
    { column: 'size', label: 'Kích cỡ tệp', className: 'hidden w-28 shrink-0 text-left sm:block' },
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

    const renderItem = (item: Item) => {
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
                currentUserId={props.currentUserId}
                renaming={props.renamingKey === key}
                siblingNames={
                    props.renamingKey === key
                        ? items.filter((i) => keyOf(i) !== key && isFile(i) === isFile(item)).map((i) => i.name)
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
    };

    return (
        <div>
            <div className="flex h-12 items-center gap-3 border-b border-gray-200 px-2 text-sm font-medium text-gray-700">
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
                {HEADERS.filter((h) => view !== 'grid' || h.column === 'name').map((h) => {
                    if (h.column === null) {
                        return (
                            <span key={h.label} className={h.className}>
                                {h.label}
                            </span>
                        );
                    }
                    const column = h.column;
                    const active = sort.column === column;
                    return (
                        <button
                            key={column}
                            type="button"
                            className={`${h.className} ${props.touch ? 'min-h-11' : ''}`}
                            aria-sort={active ? (sort.direction === 'asc' ? 'ascending' : 'descending') : 'none'}
                            onClick={() => setSort(column)}
                        >
                            <span className="inline-flex items-center gap-2">
                                {h.label}
                                {active && (
                                    <span
                                        aria-hidden
                                        className="inline-flex h-6 w-6 items-center justify-center rounded-full bg-blue-100 text-blue-700"
                                    >
                                        {sort.direction === 'asc' ? '↑' : '↓'}
                                    </span>
                                )}
                            </span>
                        </button>
                    );
                })}
                <span className="w-8 shrink-0" aria-hidden />
            </div>
            {view === 'grid' ? (
                <>
                    {sorted.some((i) => !isFile(i)) && (
                        <ul
                            aria-label="Thư mục"
                            className="grid grid-cols-1 gap-3 px-1 pt-3 sm:grid-cols-2 lg:grid-cols-4 2xl:grid-cols-6"
                        >
                            {sorted.filter((i) => !isFile(i)).map(renderItem)}
                        </ul>
                    )}
                    {sorted.some(isFile) && (
                        <ul
                            aria-label="Tệp"
                            className="grid grid-cols-1 gap-3 px-1 pt-6 sm:grid-cols-2 lg:grid-cols-4 2xl:grid-cols-6"
                        >
                            {sorted.filter(isFile).map(renderItem)}
                        </ul>
                    )}
                </>
            ) : (
                <ul className="divide-y divide-gray-200 border-b border-gray-200">{sorted.map(renderItem)}</ul>
            )}
        </div>
    );
}
