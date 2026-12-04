import { useState } from 'react';
import type { BrowserAction, SortColumn, SortState, ViewMode } from './browserTypes';
import type { ExtraMenuItem } from './ContextMenu';

interface ToolbarProps {
    view: ViewMode;
    onViewChange: (view: ViewMode) => void;
    onUpload?: () => void;
    /** Replaces the plain Upload button (UploadMenu). */
    uploadMenu?: React.ReactNode;
    onNewFolder?: () => void;
    /** Actions permitted for every selected item (from `availableActions`). Empty when nothing is selected. */
    selectionActions: readonly BrowserAction[];
    selectionCount: number;
    onAction: (action: BrowserAction) => void;
    /** Every selected item is starred: the star button unstars. */
    allStarred?: boolean;
    /** Page-specific Selection buttons (trash: restore, delete permanently). */
    extra?: readonly ExtraMenuItem[];
    /** Narrow_Layout: options menu, bottom action bar and 44 by 44 touch targets (Requirement 19). */
    narrow?: boolean;
    /** Narrow_Layout selection mode (long press or Select items). */
    selectMode?: boolean;
    onSelectModeChange?: (on: boolean) => void;
    sort?: SortState;
    onSortChange?: (column: SortColumn) => void;
    /** Filter controls placed inside the Narrow_Layout options menu. */
    filterMenu?: React.ReactNode;
}

const SELECTION_BUTTONS: { action: BrowserAction; label: string }[] = [
    { action: 'download', label: 'Download' },
    { action: 'rename', label: 'Rename' },
    { action: 'delete', label: 'Delete' },
    { action: 'share', label: 'Share' },
    { action: 'star', label: 'Star' },
];

const btn = 'rounded border border-gray-300 bg-white px-3 py-1.5 text-sm hover:bg-gray-50';

export default function Toolbar({
    view,
    onViewChange,
    onUpload,
    uploadMenu,
    onNewFolder,
    selectionActions,
    selectionCount,
    onAction,
    allStarred = false,
    extra = [],
    narrow = false,
    selectMode = false,
    onSelectModeChange,
    sort,
    onSortChange,
    filterMenu,
}: ToolbarProps) {
    const [optionsOpen, setOptionsOpen] = useState(false);
    if (narrow) {
        const touchBtn = `${btn} min-h-11 min-w-11`;
        const close = (run?: () => void) => () => {
            setOptionsOpen(false);
            run?.();
        };
        return (
            <>
                <div role="toolbar" aria-label="File actions" className="flex flex-wrap items-center gap-2">
                    {uploadMenu ??
                        (onUpload && (
                            <button type="button" className={touchBtn} onClick={onUpload}>
                                Upload
                            </button>
                        ))}
                    <div className="relative ml-auto">
                        <button
                            type="button"
                            aria-haspopup="menu"
                            aria-expanded={optionsOpen}
                            className={touchBtn}
                            onClick={() => setOptionsOpen((v) => !v)}
                        >
                            Options
                        </button>
                        {optionsOpen && (
                            <div
                                role="menu"
                                aria-label="Options"
                                className="absolute right-0 z-30 mt-1 w-56 space-y-1 rounded border border-gray-200 bg-white p-2 shadow-lg"
                            >
                                <div role="group" aria-label="View" className="flex gap-1">
                                    {(['list', 'grid'] as const).map((v) => (
                                        <button
                                            key={v}
                                            type="button"
                                            aria-pressed={view === v}
                                            className={`min-h-11 flex-1 rounded px-3 text-sm ${view === v ? 'bg-blue-600 text-white' : 'bg-gray-100'}`}
                                            onClick={() => onViewChange(v)}
                                        >
                                            {v === 'list' ? 'List' : 'Grid'}
                                        </button>
                                    ))}
                                </div>
                                {sort && onSortChange && (
                                    <div role="group" aria-label="Sort" className="flex gap-1">
                                        {(
                                            [
                                                ['name', 'Name'],
                                                ['size', 'Size'],
                                                ['modified', 'Modified'],
                                            ] as const
                                        ).map(([column, label]) => (
                                            <button
                                                key={column}
                                                type="button"
                                                aria-pressed={sort.column === column}
                                                className={`min-h-11 flex-1 rounded px-2 text-sm ${sort.column === column ? 'bg-blue-600 text-white' : 'bg-gray-100'}`}
                                                onClick={() => onSortChange(column)}
                                            >
                                                {label}
                                                {sort.column === column ? (sort.direction === 'asc' ? ' ▲' : ' ▼') : ''}
                                            </button>
                                        ))}
                                    </div>
                                )}
                                {filterMenu}
                                {onNewFolder && (
                                    <button
                                        type="button"
                                        role="menuitem"
                                        className="block min-h-11 w-full rounded px-3 text-left text-sm hover:bg-gray-100"
                                        onClick={close(onNewFolder)}
                                    >
                                        New folder
                                    </button>
                                )}
                                {onSelectModeChange && (
                                    <button
                                        type="button"
                                        role="menuitem"
                                        className="block min-h-11 w-full rounded px-3 text-left text-sm hover:bg-gray-100"
                                        onClick={close(() => onSelectModeChange(true))}
                                    >
                                        Select items
                                    </button>
                                )}
                            </div>
                        )}
                    </div>
                </div>
                {selectMode && (
                    <div
                        role="toolbar"
                        aria-label="Selection actions"
                        data-testid="bottom-action-bar"
                        className="fixed inset-x-0 bottom-12 z-40 flex items-center gap-2 overflow-x-auto border-t border-gray-200 bg-white px-2 py-1 shadow-lg"
                    >
                        <span className="shrink-0 px-1 text-sm text-gray-500">{selectionCount} selected</span>
                        {SELECTION_BUTTONS.filter((b) => selectionActions.includes(b.action)).map((b) => (
                            <button
                                key={b.action}
                                type="button"
                                className={`${touchBtn} shrink-0`}
                                onClick={() => onAction(b.action)}
                            >
                                {b.action === 'star' && allStarred ? 'Unstar' : b.label}
                            </button>
                        ))}
                        {extra.map((e) => (
                            <button key={e.label} type="button" className={`${touchBtn} shrink-0`} onClick={e.run}>
                                {e.label}
                            </button>
                        ))}
                        <button
                            type="button"
                            className={`${touchBtn} ml-auto shrink-0`}
                            onClick={() => onSelectModeChange?.(false)}
                        >
                            Done
                        </button>
                    </div>
                )}
            </>
        );
    }
    return (
        <div role="toolbar" aria-label="File actions" className="flex flex-wrap items-center gap-2">
            {uploadMenu ??
                (onUpload && (
                    <button type="button" className={btn} onClick={onUpload}>
                        Upload
                    </button>
                ))}
            {onNewFolder && (
                <button type="button" className={btn} onClick={onNewFolder}>
                    New folder
                </button>
            )}
            {selectionCount > 0 && (
                <>
                    <span className="mx-1 text-sm text-gray-500">{selectionCount} selected</span>
                    {SELECTION_BUTTONS.filter((b) => selectionActions.includes(b.action)).map((b) => (
                        <button key={b.action} type="button" className={btn} onClick={() => onAction(b.action)}>
                            {b.action === 'star' && allStarred ? 'Unstar' : b.label}
                        </button>
                    ))}
                    {extra.map((e) => (
                        <button key={e.label} type="button" className={btn} onClick={e.run}>
                            {e.label}
                        </button>
                    ))}
                </>
            )}
            <div className="ml-auto flex overflow-hidden rounded border border-gray-300" role="group" aria-label="View">
                {(['list', 'grid'] as const).map((v) => (
                    <button
                        key={v}
                        type="button"
                        aria-pressed={view === v}
                        className={`px-3 py-1.5 text-sm ${view === v ? 'bg-blue-600 text-white' : 'bg-white hover:bg-gray-50'}`}
                        onClick={() => onViewChange(v)}
                    >
                        {v === 'list' ? 'List' : 'Grid'}
                    </button>
                ))}
            </div>
        </div>
    );
}
