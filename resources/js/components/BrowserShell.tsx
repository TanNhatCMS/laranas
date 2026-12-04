import { useCallback, useEffect, useMemo, useState } from 'react';
import { availableActions } from '../lib/browser/actions';
import { layoutMode } from '../lib/browser/layout';
import {
    EMPTY_SELECTION,
    contextMenuOn,
    itemKey,
    prune,
    selectAll,
    type ItemKey,
    type Selection,
} from '../lib/browser/selection';
import { isTextFieldTarget, resolveShortcut } from '../lib/browser/shortcuts';
import { DEFAULT_SORT, nextSort, type SortColumn, type SortState } from '../lib/browser/sort';
import { readViewMode, writeViewMode, type ViewMode } from '../lib/browser/viewPrefs';
import type { BrowserAction, BrowserItem, BreadcrumbSegment, BulkFailure, DropTarget, Item } from './browserTypes';
import Breadcrumb from './Breadcrumb';
import BulkFailureDialog from './BulkFailureDialog';
import ContextMenu, { type ExtraMenuItem } from './ContextMenu';
import EmptyState, { type EmptyStatePage } from './EmptyState';
import MainList from './MainList';
import type { ComponentProps } from 'react';
import Spinner from './Spinner';
import Toolbar from './Toolbar';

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
    onNewFolder?: () => void;
    onNavigate?: (folderId: number | null) => void;
    /** Row-level handlers for MainList (open, rename, delete, etc.); sort, selection, view and drop wiring are supplied by the shell. */
    listProps: Omit<ComponentProps<typeof MainList>, 'items' | 'view' | 'browserItems' | 'sort' | 'onSortChange' | 'selection' | 'onSelectionChange' | 'selectionMode' | 'onContextMenu' | 'onDropItems'>;
    /** False hides the shell context menu (e.g. the trash page uses its own row menu). */
    enableContextMenu?: boolean;
    /** Page-specific context menu entries for the keys the menu was opened on. */
    extraMenuItems?: (keys: readonly ItemKey[]) => readonly ExtraMenuItem[];
    /** Runs a toolbar or menu action on the given keys. Delete is only called after confirmation. */
    onAction: (action: BrowserAction, keys: readonly ItemKey[]) => void;
    onDropItems?: (draggedKeys: readonly ItemKey[], target: DropTarget) => void;
    /** Partial bulk failure result; successes stay applied. */
    bulkResult?: { appliedCount: number; failures: readonly BulkFailure[] } | null;
    onBulkResultClose?: () => void;
    /** Hide the toolbar upload/new-folder buttons by omitting the handlers. */
    children?: React.ReactNode;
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
    onNewFolder,
    onNavigate,
    listProps,
    onAction,
    onDropItems,
    enableContextMenu = true,
    extraMenuItems,
    bulkResult,
    onBulkResultClose,
    children,
}: BrowserShellProps) {
    const [view, setView] = useState<ViewMode>(() => readViewMode());
    const [sort, setSort] = useState<SortState>(DEFAULT_SORT);
    const [selection, setSelection] = useState<Selection>(EMPTY_SELECTION);
    const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
    const [confirmDelete, setConfirmDelete] = useState<readonly ItemKey[] | null>(null);
    const [narrow, setNarrow] = useState(() => typeof window !== 'undefined' && layoutMode(window.innerWidth) === 'narrow');

    useEffect(() => {
        const onResize = () => setNarrow(layoutMode(window.innerWidth) === 'narrow');
        window.addEventListener('resize', onResize);
        return () => window.removeEventListener('resize', onResize);
    }, []);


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

    const changeView = useCallback((v: ViewMode) => {
        setView(v);
        writeViewMode(v);
    }, []);

    const runAction = useCallback(
        (action: BrowserAction) => {
            if (action === 'delete') setConfirmDelete(selection.keys);
            else onAction(action, selection.keys);
        },
        [onAction, selection.keys],
    );

    const handleContextMenu = useCallback((item: Item, position: { x: number; y: number }) => {
        setSelection((s) => contextMenuOn(s, item));
        setMenu(position);
    }, []);

    // Keyboard shortcuts (Requirements 18.10 to 18.14, 18.18).
    useEffect(() => {
        const onKeyDown = (event: KeyboardEvent) => {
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
                    if (isTextFieldTarget(document.activeElement) || document.activeElement?.tagName === 'BUTTON') return;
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
    }, [actions, bulkResult, clipboardHasItems, confirmDelete, items, menu, onAction, openFolderEditable, selection.keys]);

    return (
        <div className="flex flex-col gap-3">
            <Toolbar
                view={view}
                onViewChange={changeView}
                onUpload={onUpload}
                onNewFolder={onNewFolder}
                selectionActions={actions}
                selectionCount={selection.keys.length}
                onAction={runAction}
            />
            {breadcrumb && onNavigate && (
                <Breadcrumb segments={breadcrumb} onNavigate={onNavigate} onDropItems={onDropItems} />
            )}
            {children}
            {loading ? (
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
                    selectionMode={narrow}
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
                    onAction={runAction}
                    onClose={() => setMenu(null)}
                />
            )}
            {confirmDelete && (
                <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40">
                    <div role="alertdialog" aria-modal="true" aria-labelledby="confirm-delete-title" className="w-full max-w-sm rounded bg-white p-4 shadow-lg">
                        <h2 id="confirm-delete-title" className="text-lg font-semibold">
                            Delete {confirmDelete.length} item{confirmDelete.length === 1 ? '' : 's'}?
                        </h2>
                        <div className="mt-4 flex justify-end gap-2">
                            <button type="button" className="rounded border border-gray-300 px-3 py-1.5 text-sm" onClick={() => setConfirmDelete(null)}>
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
