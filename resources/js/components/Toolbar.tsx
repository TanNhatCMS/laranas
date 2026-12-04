import type { BrowserAction, ViewMode } from './browserTypes';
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
}: ToolbarProps) {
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
