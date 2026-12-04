import { useEffect, useRef, useState } from 'react';
import { isFile } from '../types/models';
import { actionsFor } from './mainListTypes';
import type { ItemViewProps } from './mainListTypes';

interface MenuEntry {
    label: string;
    danger?: boolean;
    run: () => void;
}

/**
 * Per-row "..." button. With `onContextMenu` it opens the shell's context menu at the
 * button; otherwise it shows an inline menu gated by `availableActions` and the handlers supplied.
 */
export default function ItemMenu(props: ItemViewProps) {
    const { item, trashed } = props;
    const [open, setOpen] = useState(false);
    const ref = useRef<HTMLSpanElement>(null);

    useEffect(() => {
        if (!open) return;
        const close = (e: MouseEvent) => {
            if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
        };
        document.addEventListener('mousedown', close);
        return () => document.removeEventListener('mousedown', close);
    }, [open]);

    const entries: MenuEntry[] = [];
    if (!props.onContextMenu) {
        if (trashed) {
            if (props.onRestore) entries.push({ label: 'Khôi phục', run: () => props.onRestore?.(item) });
            if (props.onDeletePermanently)
                entries.push({ label: 'Xóa vĩnh viễn', danger: true, run: () => props.onDeletePermanently?.(item) });
        } else {
            const actions = actionsFor(item, props.browserItem);
            const has = (a: (typeof actions)[number]) => actions.includes(a);
            entries.push({ label: 'Mở', run: () => props.onOpen(item) });
            if (has('download') && props.onDownload)
                entries.push({ label: 'Tải xuống', run: () => props.onDownload?.(item) });
            if (has('share') && props.onShare) entries.push({ label: 'Chia sẻ', run: () => props.onShare?.(item) });
            if (has('star') && props.onToggleStar)
                entries.push({ label: props.starred ? 'Bỏ sao' : 'Gắn sao', run: () => props.onToggleStar?.(item) });
            const folder = isFile(item) ? null : item;
            if (folder && props.onManageUsers && has('rename')) {
                entries.push({ label: 'Quyền', run: () => props.onManageUsers?.(folder) });
            }
            if (has('rename') && props.onRename) entries.push({ label: 'Đổi tên', run: () => props.onRename?.(item) });
            if (props.onToggleShortcut) entries.push({ label: 'Lối tắt', run: () => props.onToggleShortcut?.(item) });
            if (has('delete') && props.onDelete)
                entries.push({ label: 'Xóa', danger: true, run: () => props.onDelete?.(item) });
        }
    }

    return (
        <span ref={ref} className="relative shrink-0" onClick={(e) => e.stopPropagation()}>
            <button
                type="button"
                aria-label={`Hành động cho ${item.name}`}
                aria-haspopup="menu"
                aria-expanded={props.onContextMenu ? undefined : open}
                className={`rounded px-2 py-1 text-sm text-gray-600 hover:bg-gray-100 ${props.touch ? 'min-h-11 min-w-11' : ''}`}
                onClick={(e) => {
                    if (props.onContextMenu) {
                        const r = e.currentTarget.getBoundingClientRect();
                        props.onContextMenu(item, { x: r.left, y: r.bottom });
                    } else setOpen((v) => !v);
                }}
            >
                ⋯
            </button>
            {open && (
                <ul
                    role="menu"
                    className="absolute right-0 z-20 mt-1 w-40 rounded border border-gray-200 bg-white py-1 shadow-lg"
                >
                    {entries.map((entry) => (
                        <li key={entry.label} role="none">
                            <button
                                type="button"
                                role="menuitem"
                                className={`block w-full px-3 py-1.5 text-left text-sm hover:bg-gray-50 ${
                                    entry.danger ? 'text-red-600' : 'text-gray-700'
                                }`}
                                onClick={() => {
                                    setOpen(false);
                                    entry.run();
                                }}
                            >
                                {entry.label}
                            </button>
                        </li>
                    ))}
                </ul>
            )}
        </span>
    );
}
