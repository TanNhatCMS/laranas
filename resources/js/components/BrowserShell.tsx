import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { availableActions } from '../lib/browser/actions';
import { layoutMode } from '../lib/browser/layout';
import {
    EMPTY_SELECTION,
    contextMenuOn,
    itemKey,
    prune,
    selectAll,
    toggle,
    type ItemKey,
    type Selection,
} from '../lib/browser/selection';
import { isExternalFileDrag } from '../lib/browser/uploadFlow';
import { isTextFieldTarget, resolveShortcut } from '../lib/browser/shortcuts';
import { DEFAULT_SORT, nextSort, type SortColumn, type SortState } from '../lib/browser/sort';
import { readViewMode, writeViewMode, type ViewMode } from '../lib/browser/viewPrefs';
import { canDownload } from '../lib/browser/actions';
import { sortItems } from '../lib/browser/sort';
import { isFile, type FileItem } from '../types/models';
import PreviewPane from './PreviewPane';
import { toBrowserItem } from './mainListTypes';
import type { BrowserAction, BrowserItem, BreadcrumbSegment, BulkFailure, DropTarget, Item } from './browserTypes';
import Breadcrumb from './Breadcrumb';
import DetailsPanel from './DetailsPanel';
import BulkFailureDialog from './BulkFailureDialog';
import ContextMenu, { type ExtraMenuItem } from './ContextMenu';
import EmptyState, { type EmptyStatePage } from './EmptyState';
import MainList from './MainList';
import type { ComponentProps } from 'react';
import Spinner from './Spinner';
import Toolbar from './Toolbar';
import ViewToggle, { DetailsButton, viewShortcut } from './drive/ViewToggle';

interface BrowserShellProps {
    items: Item[];
    /** Permission data per item key; items without an entry get no actions. */
    browserItems: ReadonlyMap<ItemKey, BrowserItem>;
    /** True while a page request is in progress (Requirement 18.21). */
    loading?: boolean;
    emptyPage?: EmptyStatePage;
    breadcrumb?: BreadcrumbSegment[];
    /** Open-folder state used for paste and drop gating. */
    clipboardHasItems?: boolean;
    openFolderEditable?: boolean;
    onUpload?: () => void;
    /** UploadMenu node shown in the toolbar instead of the plain Upload button. */
    uploadMenu?: React.ReactNode;
    /** Files or folders dropped from the operating system; in-app item drags never reach it (they go to onDropItems). */
    onExternalDrop?: (dataTransfer: DataTransfer) => void;
    onNewFolder?: () => void;
    onNavigate?: (folderId: number | null) => void;
    /** Row-level handlers for MainList (open, rename, delete, etc.); sort, selection, view and drop wiring are supplied by the shell. */
    listProps: Omit<
        ComponentProps<typeof MainList>,
        | 'items'
        | 'view'
        | 'browserItems'
        | 'sort'
        | 'onSortChange'
        | 'selection'
        | 'onSelectionChange'
        | 'selectionMode'
        | 'touch'
        | 'onLongPress'
        | 'onContextMenu'
        | 'onDropItems'
    >;
    /** False hides the shell context menu (e.g. the trash page uses its own row menu). */
    enableContextMenu?: boolean;
    /** Page-specific context menu entries for the keys the menu was opened on. */
    extraMenuItems?: (keys: readonly ItemKey[]) => readonly ExtraMenuItem[];
    /** Runs a toolbar or menu action on the given keys. Delete is only called after confirmation. */
    onAction: (action: BrowserAction, keys: readonly ItemKey[]) => void;
    /** Keys the user has starred; the star button and menu entry read Unstar when all selected keys are in it. */
    starredKeys?: ReadonlySet<ItemKey>;
    /** Page-specific toolbar buttons for the Selection (trash: restore, delete permanently). */
    toolbarExtra?: (keys: readonly ItemKey[]) => readonly ExtraMenuItem[];
    onDropItems?: (draggedKeys: readonly ItemKey[], target: DropTarget) => void;
    /** Partial bulk failure result; successes stay applied. */
    bulkResult?: { appliedCount: number; failures: readonly BulkFailure[] } | null;
    onBulkResultClose?: () => void;
    /** Filter controls shown inside the Narrow_Layout options menu (the search input stays outside it). */
    filterMenu?: React.ReactNode;
    /** Hide the toolbar upload/new-folder buttons by omitting the handlers. */
    children?: React.ReactNode;
    /**
     * File being previewed (Requirement 10.4). While set, PreviewPane replaces the file list;
     * sort, view, selection and scroll position are kept so closing returns to the same place.
     */
    previewFileId?: number | null;
    onPreviewChange?: (fileId: number | null) => void;
    /** Signed URL to display or download a file. */
    resolveFileUrl?: (file: FileItem) => Promise<string | null>;
    /**
     * Page title (Drive style). When set, a header row shows it with the list/grid toggle and the details
     * button on the right, and the toolbar drops its own toggle.
     */
    title?: React.ReactNode;
    /** Shown between the header row and the toolbar (filter chips, create forms). */
    subheader?: React.ReactNode;
    /**
     * Details panel owned by the page (InfoPanel). When `onInfoOpenChange` is set, the ⓘ button toggles it, the
     * Details action opens it, and the legacy DetailsPanel overlay is not used.
     */
    infoOpen?: boolean;
    onInfoOpenChange?: (open: boolean) => void;
    /** The single selected item, or `null` (none or several), for the page's details panel. */
    onSelectedItemChange?: (item: Item | null) => void;
}

export default function BrowserShell({
    items,
    browserItems,
    loading = false,
    emptyPage = 'home',
    breadcrumb,
    clipboardHasItems,
    openFolderEditable,
    onUpload,
    uploadMenu,
    onExternalDrop,
    onNewFolder,
    onNavigate,
    listProps,
    onAction,
    onDropItems,
    enableContextMenu = true,
    extraMenuItems,
    starredKeys,
    toolbarExtra,
    bulkResult,
    onBulkResultClose,
    children,
    previewFileId = null,
    onPreviewChange,
    resolveFileUrl,
    filterMenu,
    title,
    subheader,
    infoOpen = false,
    onInfoOpenChange,
    onSelectedItemChange,
}: BrowserShellProps) {
    const [view, setView] = useState<ViewMode>(() => readViewMode());
    const [sort, setSort] = useState<SortState>(DEFAULT_SORT);
    const [selection, setSelection] = useState<Selection>(EMPTY_SELECTION);
    const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
    const [confirmDelete, setConfirmDelete] = useState<readonly ItemKey[] | null>(null);
    const [detailsItem, setDetailsItem] = useState<Item | null>(null);
    // Narrow_Layout follows the width of the shell element, not the window (Requirement 19).
    const shellRef = useRef<HTMLDivElement>(null);
    const [narrow, setNarrow] = useState(
        () => typeof window !== 'undefined' && layoutMode(window.innerWidth) === 'narrow',
    );
    const [selectMode, setSelectMode] = useState(false);

    useEffect(() => {
        const el = shellRef.current;
        if (!el || typeof ResizeObserver === 'undefined') return;
        const observer = new ResizeObserver((entries) => {
            const width = entries[entries.length - 1]?.contentRect.width;
            if (width !== undefined) setNarrow(layoutMode(width) === 'narrow');
        });
        observer.observe(el);
        return () => observer.disconnect();
    }, []);

    // Selection mode only exists in Narrow_Layout.
    useEffect(() => {
        if (!narrow) setSelectMode(false);
    }, [narrow]);

    // Drop selected keys that are no longer visible (18.10).
    useEffect(() => {
        setSelection((s) => prune(s, items.map(itemKey)));
    }, [items]);

    const selectedItems = useMemo(
        () => selection.keys.flatMap((k) => browserItems.get(k) ?? []),
        [selection, browserItems],
    );
    const actions = useMemo(
        () => availableActions(selectedItems, { clipboardHasItems, openFolderEditable }),
        [selectedItems, clipboardHasItems, openFolderEditable],
    );

    // Preview: Previous and Next walk the files of the current folder in the current sort order.
    const sortedFiles = useMemo(() => sortItems(items.filter(isFile), sort.column, sort.direction), [items, sort]);
    const previewFile = previewFileId === null ? null : (sortedFiles.find((f) => f.id === previewFileId) ?? null);
    const previewing = previewFile !== null && resolveFileUrl !== undefined;

    // Return to the same scroll position when the preview closes (Requirement 10.10).
    const savedScroll = useRef<number | null>(null);
    const wasPreviewing = useRef(false);
    useLayoutEffect(() => {
        if (previewing && !wasPreviewing.current) {
            savedScroll.current = window.scrollY;
            window.scrollTo(0, 0);
        } else if (!previewing && wasPreviewing.current && savedScroll.current !== null) {
            window.scrollTo(0, savedScroll.current);
            savedScroll.current = null;
        }
        wasPreviewing.current = previewing;
    }, [previewing]);

    // A previewed file that left the folder (deleted, moved, folder changed) closes the preview.
    useEffect(() => {
        if (previewFileId !== null && previewFile === null && !loading) onPreviewChange?.(null);
    }, [previewFileId, previewFile, loading, onPreviewChange]);

    const closePreview = useCallback(() => onPreviewChange?.(null), [onPreviewChange]);
    const selectPreview = useCallback((id: number) => onPreviewChange?.(id), [onPreviewChange]);
    const previewCanDownload = previewFile
        ? canDownload((browserItems.get(itemKey(previewFile)) ?? toBrowserItem(previewFile)).permissions)
        : false;

    const allStarred =
        selection.keys.length > 0 && starredKeys !== undefined && selection.keys.every((k) => starredKeys.has(k));

    const changeView = useCallback((v: ViewMode) => {
        setView(v);
        writeViewMode(v);
    }, []);

    const infoOpenRef = useRef(infoOpen);
    infoOpenRef.current = infoOpen;
    // Alt+V then L or G switches the layout, Alt+V then D the details panel, as the tooltips say.
    useEffect(() => {
        let pending = false;
        const onKeyDown = (event: KeyboardEvent) => {
            if (isTextFieldTarget(document.activeElement)) return;
            const result = viewShortcut(event, pending);
            if (result.pending || result.view || result.details) event.preventDefault();
            pending = result.pending;
            if (result.view) changeView(result.view);
            if (result.details) onInfoOpenChange?.(!infoOpenRef.current);
        };
        document.addEventListener('keydown', onKeyDown);
        return () => document.removeEventListener('keydown', onKeyDown);
    }, [changeView, onInfoOpenChange]);

    const runAction = useCallback(
        (action: BrowserAction) => {
            if (action === 'delete') setConfirmDelete(selection.keys);
            else if (action === 'details') {
                if (onInfoOpenChange) onInfoOpenChange(true);
                else setDetailsItem(items.find((i) => itemKey(i) === selection.keys[0]) ?? null);
            } else onAction(action, selection.keys);
        },
        [items, onAction, onInfoOpenChange, selection.keys],
    );

    const selectedItem =
        selection.keys.length === 1 ? (items.find((i) => itemKey(i) === selection.keys[0]) ?? null) : null;
    useEffect(() => {
        onSelectedItemChange?.(selectedItem);
    }, [selectedItem, onSelectedItemChange]);

    const startSelecting = useCallback((item: Item) => {
        setSelectMode(true);
        setSelection((s) => (s.keys.includes(itemKey(item)) ? s : toggle(s, itemKey(item))));
    }, []);

    const changeSelectMode = useCallback((on: boolean) => {
        setSelectMode(on);
        if (!on) setSelection(EMPTY_SELECTION);
    }, []);

    const handleContextMenu = useCallback((item: Item, position: { x: number; y: number }) => {
        setSelection((s) => contextMenuOn(s, item));
        setMenu(position);
    }, []);

    // Keyboard shortcuts (Requirements 18.10 to 18.14, 18.18).
    useEffect(() => {
        const onKeyDown = (event: KeyboardEvent) => {
            if (previewing) return; // PreviewPane owns the keyboard (Escape, arrows).
            const command = resolveShortcut(event, {
                inTextField: isTextFieldTarget(document.activeElement),
                dialogOpen: confirmDelete !== null || (bulkResult?.failures.length ?? 0) > 0,
                selectionCount: selection.keys.length,
                canRename: actions.includes('rename'),
                canDelete: actions.includes('delete'),
                canCut: actions.includes('cut'),
                clipboardHasItems,
                openFolderEditable,
                menuOpen: menu !== null,
            });
            if (!command) return;
            switch (command) {
                case 'select-all':
                    setSelection(selectAll(items));
                    break;
                case 'clear-selection':
                    setSelection(EMPTY_SELECTION);
                    break;
                case 'close-menu':
                    setMenu(null);
                    break;
                case 'open':
                    // A focused button already opens on Enter through its own click.
                    if (isTextFieldTarget(document.activeElement) || document.activeElement?.tagName === 'BUTTON')
                        return;
                    onAction('open', selection.keys);
                    break;
                case 'rename':
                case 'cut':
                    onAction(command, selection.keys);
                    break;
                case 'copy':
                    if (actions.includes('copy')) onAction('copy', selection.keys);
                    break;
                case 'delete':
                    setConfirmDelete(selection.keys);
                    break;
                case 'paste':
                    onAction('paste', []);
                    break;
                default:
                    return;
            }
            event.preventDefault();
        };
        document.addEventListener('keydown', onKeyDown);
        return () => document.removeEventListener('keydown', onKeyDown);
    }, [
        actions,
        bulkResult,
        clipboardHasItems,
        confirmDelete,
        items,
        menu,
        onAction,
        openFolderEditable,
        previewing,
        selection.keys,
    ]);

    // External file drops go to upload; dnd.ts only sees in-app drags (DRAG_MIME).
    const [dropActive, setDropActive] = useState(false);
    const externalDrag = (e: React.DragEvent) => onExternalDrop !== undefined && isExternalFileDrag(e.dataTransfer);

    return (
        <div
            className={`flex flex-col gap-3 ${dropActive ? 'rounded outline-2 outline-dashed outline-blue-500' : ''}`}
            ref={shellRef}
            data-testid="browser-shell"
            data-layout={narrow ? 'narrow' : 'wide'}
            onDragOver={(e) => {
                if (!externalDrag(e)) return;
                e.preventDefault();
                setDropActive(true);
            }}
            onDragLeave={(e) => {
                if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropActive(false);
            }}
            onDrop={(e) => {
                if (!externalDrag(e)) return;
                e.preventDefault();
                setDropActive(false);
                onExternalDrop?.(e.dataTransfer);
            }}
        >
            {title !== undefined && !previewing && (
                <div className="flex flex-wrap items-center justify-between gap-3">
                    <div className="min-w-0">{title}</div>
                    {!narrow && (
                        <div className="flex items-center gap-2">
                            <ViewToggle view={view} onChange={changeView} />
                            {onInfoOpenChange && (
                                <DetailsButton active={infoOpen} onClick={() => onInfoOpenChange(!infoOpen)} />
                            )}
                        </div>
                    )}
                </div>
            )}
            {!previewing && subheader}
            {!previewing && (
                <Toolbar
                    hideViewToggle={title !== undefined}
                    view={view}
                    onViewChange={changeView}
                    onUpload={onUpload}
                    uploadMenu={uploadMenu}
                    onNewFolder={onNewFolder}
                    selectionActions={actions}
                    selectionCount={selection.keys.length}
                    onAction={runAction}
                    allStarred={allStarred}
                    extra={selection.keys.length > 0 ? toolbarExtra?.(selection.keys) : undefined}
                    narrow={narrow}
                    selectMode={selectMode}
                    onSelectModeChange={changeSelectMode}
                    sort={sort}
                    onSortChange={(column) => setSort((s) => nextSort(s, column))}
                    filterMenu={filterMenu}
                />
            )}
            {!previewing && breadcrumb && onNavigate && (
                <Breadcrumb segments={breadcrumb} onNavigate={onNavigate} onDropItems={onDropItems} />
            )}
            {children}
            {previewing && previewFile && resolveFileUrl ? (
                <PreviewPane
                    file={previewFile}
                    files={sortedFiles}
                    breadcrumb={breadcrumb}
                    onNavigateFolder={(id) => {
                        closePreview();
                        onNavigate?.(id);
                    }}
                    onSelect={selectPreview}
                    onClose={closePreview}
                    resolveUrl={resolveFileUrl}
                    allowDownload={previewCanDownload}
                />
            ) : loading ? (
                <Spinner />
            ) : items.length === 0 ? (
                <EmptyState page={emptyPage} />
            ) : (
                <MainList
                    {...listProps}
                    items={items}
                    view={view}
                    browserItems={browserItems}
                    sort={sort}
                    onSortChange={(column: SortColumn) => setSort((s) => nextSort(s, column))}
                    selection={selection}
                    onSelectionChange={setSelection}
                    selectionMode={narrow && selectMode}
                    touch={narrow}
                    onLongPress={narrow ? startSelecting : undefined}
                    onContextMenu={enableContextMenu ? handleContextMenu : undefined}
                    onDropItems={(dragged, target) => onDropItems?.(dragged, target)}
                />
            )}
            {menu && (
                <ContextMenu
                    position={menu}
                    actions={actions}
                    extra={extraMenuItems?.(selection.keys)}
                    sheet={narrow}
                    allStarred={allStarred}
                    onAction={runAction}
                    onClose={() => setMenu(null)}
                />
            )}
            {detailsItem && <DetailsPanel item={detailsItem} onClose={() => setDetailsItem(null)} />}
            {confirmDelete && (
                <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40">
                    <div
                        role="alertdialog"
                        aria-modal="true"
                        aria-labelledby="confirm-delete-title"
                        className="w-full max-w-sm rounded bg-white p-4 shadow-lg"
                    >
                        <h2 id="confirm-delete-title" className="text-lg font-semibold">
                            Delete {confirmDelete.length} item{confirmDelete.length === 1 ? '' : 's'}?
                        </h2>
                        <div className="mt-4 flex justify-end gap-2">
                            <button
                                type="button"
                                className="rounded border border-gray-300 px-3 py-1.5 text-sm"
                                onClick={() => setConfirmDelete(null)}
                            >
                                Cancel
                            </button>
                            <button
                                type="button"
                                className="rounded bg-red-600 px-3 py-1.5 text-sm text-white"
                                onClick={() => {
                                    onAction('delete', confirmDelete);
                                    setConfirmDelete(null);
                                }}
                            >
                                Delete
                            </button>
                        </div>
                    </div>
                </div>
            )}
            {bulkResult && bulkResult.failures.length > 0 && (
                <BulkFailureDialog
                    appliedCount={bulkResult.appliedCount}
                    failures={bulkResult.failures}
                    onClose={onBulkResultClose ?? (() => undefined)}
                />
            )}
        </div>
    );
}
