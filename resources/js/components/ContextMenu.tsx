import { useEffect } from 'react';
import type { BrowserAction } from './browserTypes';

export interface ExtraMenuItem {
    label: string;
    run: () => void;
}

interface ContextMenuProps {
    /** Page-specific entries shown after the standard actions. */
    extra?: readonly ExtraMenuItem[];
    position: { x: number; y: number };
    /** Same action set as the per-row menu (`availableActions`). */
    actions: readonly BrowserAction[];
    onAction: (action: BrowserAction) => void;
    onClose: () => void;
    /** Render as a bottom sheet (Narrow_Layout). */
    sheet?: boolean;
    /** Every selected item is starred: the star entry reads Unstar. */
    allStarred?: boolean;
}

const LABELS: Record<BrowserAction, string> = {
    open: 'Open',
    preview: 'Preview',
    download: 'Download',
    rename: 'Rename',
    move: 'Move',
    cut: 'Cut',
    copy: 'Copy',
    paste: 'Paste',
    delete: 'Delete',
    share: 'Share',
    star: 'Star',
    details: 'Details',
};

export default function ContextMenu({
    position,
    actions,
    extra = [],
    onAction,
    onClose,
    sheet = false,
    allStarred = false,
}: ContextMenuProps) {
    useEffect(() => {
        const onKey = (e: KeyboardEvent) => {
            if (e.key === 'Escape') onClose();
        };
        document.addEventListener('keydown', onKey);
        return () => document.removeEventListener('keydown', onKey);
    }, [onClose]);

    if (actions.length === 0 && extra.length === 0) return null;
    const itemCls = `block w-full px-4 text-left text-sm hover:bg-gray-100 ${sheet ? 'min-h-11 py-3' : 'py-2'}`;
    const extraButtons = extra.map((e) => (
        <button
            key={e.label}
            type="button"
            role="menuitem"
            className={itemCls}
            onClick={() => {
                e.run();
                onClose();
            }}
        >
            {e.label}
        </button>
    ));

    const items = actions.map((a) => (
        <button
            key={a}
            type="button"
            role="menuitem"
            className={`${itemCls} ${a === 'delete' ? 'text-red-600' : ''}`}
            onClick={() => {
                onAction(a);
                onClose();
            }}
        >
            {a === 'star' && allStarred ? 'Unstar' : LABELS[a]}
        </button>
    ));

    return (
        <>
            <div
                className="fixed inset-0 z-40"
                data-testid="context-menu-backdrop"
                onClick={onClose}
                onContextMenu={(e) => {
                    e.preventDefault();
                    onClose();
                }}
            />
            {sheet ? (
                <div
                    role="menu"
                    className="fixed inset-x-0 bottom-0 z-50 rounded-t-lg border border-gray-200 bg-white py-2 shadow-lg"
                >
                    {items}
                    {extraButtons}
                </div>
            ) : (
                <div
                    role="menu"
                    className="fixed z-50 min-w-40 rounded border border-gray-200 bg-white py-1 shadow-lg"
                    style={{ left: position.x, top: position.y }}
                >
                    {items}
                    {extraButtons}
                </div>
            )}
        </>
    );
}
