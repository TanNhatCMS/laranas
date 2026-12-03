import type { BrowserAction, ViewMode } from './browserTypes';

interface ToolbarProps {
    view: ViewMode;
    onViewChange: (view: ViewMode) => void;
    onUpload?: () => void;
    onNewFolder?: () => void;
    /** Actions permitted for every selected item (from `availableActions`). Empty when nothing is selected. */
    selectionActions: readonly BrowserAction[];
    selectionCount: number;
    onAction: (action: BrowserAction) => void;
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
    onNewFolder,
    selectionActions,
    selectionCount,
    onAction,
}: ToolbarProps) {
    return (
        <div role="toolbar" aria-label="File actions" className="flex flex-wrap items-center gap-2">
            {onUpload && <button type="button" className={btn} onClick={onUpload}>Upload</button>}
            {onNewFolder && <button type="button" className={btn} onClick={onNewFolder}>New folder</button>}
            {selectionCount > 0 && (
                <>
                    <span className="mx-1 text-sm text-gray-500">{selectionCount} selected</span>
                    {SELECTION_BUTTONS.filter((b) => selectionActions.includes(b.action)).map((b) => (
                        <button key={b.action} type="button" className={btn} onClick={() => onAction(b.action)}>
                            {b.label}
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
