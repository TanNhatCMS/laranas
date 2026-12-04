import { convertBytes } from '../lib/api';
import { daysRemainingLabel } from '../lib/browser/starShare';
import { isFile } from '../types/models';
import InlineRename from './InlineRename';
import ItemMenu from './ItemMenu';
import { fileIcon, isReadOnly } from './mainListTypes';
import { useLongPress } from './useLongPress';
import type { ItemViewProps } from './mainListTypes';

function formatDate(value: string): string {
    const t = Date.parse(value);
    return Number.isNaN(t) ? '' : new Date(t).toLocaleString();
}

/** One row of the list view. Folder rows are drop targets; draggable rows are drag sources. */
export default function ItemRow(props: ItemViewProps) {
    const { item, selected, showCheckbox, dropActive } = props;
    const folder = isFile(item) ? null : item;
    const shared = props.sharedIndicator?.(item) ?? false;
    const longPress = useLongPress(props.onLongPress ? () => props.onLongPress?.(item) : undefined);

    return (
        <li
            data-testid={`row-${isFile(item) ? 'file' : 'folder'}-${item.id}`}
            aria-selected={selected}
            draggable={props.draggable}
            onDragStart={(e) => props.onDragStart(item, e)}
            onDragOver={folder ? (e) => props.onDragOverFolder(folder, e) : undefined}
            onDragLeave={folder ? (e) => props.onDragLeaveFolder(folder, e) : undefined}
            onDrop={folder ? (e) => props.onDropOnFolder(folder, e) : undefined}
            {...longPress.handlers}
            onContextMenu={
                props.onContextMenu
                    ? (e) => {
                          e.preventDefault();
                          if (longPress.consume()) return;
                          props.onContextMenu?.(item, { x: e.clientX, y: e.clientY });
                      }
                    : undefined
            }
            className={`group flex items-center gap-3 px-2 py-2 hover:bg-gray-50 ${
                selected ? 'bg-blue-50' : ''
            } ${dropActive ? 'ring-2 ring-blue-400' : ''}`}
        >
            <label className={props.touch ? 'flex h-11 w-11 shrink-0 items-center justify-center' : 'contents'}>
                <input
                    type="checkbox"
                    aria-label={`Chọn ${item.name}`}
                    checked={selected}
                    onChange={() => props.onToggleSelect(item)}
                    className={showCheckbox || selected ? '' : 'opacity-0 group-hover:opacity-100 focus:opacity-100'}
                />
            </label>
            <span className="text-xl" aria-hidden>
                {fileIcon(item)}
            </span>
            {props.renaming ? (
                <InlineRename
                    initialName={item.name}
                    siblingNames={props.siblingNames ?? []}
                    onCommit={(name) => props.onRenameCommit?.(item, name)}
                    onCancel={() => props.onRenameCancel?.()}
                />
            ) : (
                <button
                    type="button"
                    className={`min-w-0 flex-1 truncate text-left text-sm font-medium text-gray-900 ${props.touch ? 'min-h-11' : ''}`}
                    onClick={() => {
                        if (longPress.consume()) return;
                        props.onOpen(item);
                    }}
                >
                    {item.name}
                </button>
            )}
            {isReadOnly(item, props.browserItem) && (
                <span className="shrink-0 text-xs" title="Chỉ đọc" aria-label="Chỉ đọc">
                    🔒
                </span>
            )}
            {shared && (
                <span className="shrink-0 text-xs" title="Đã chia sẻ" aria-label="Đã chia sẻ">
                    🔗
                </span>
            )}
            {props.starred && (
                <span className="shrink-0 text-xs" title="Đã gắn sao" aria-label="Đã gắn sao">
                    ⭐
                </span>
            )}
            {props.trashed && daysRemainingLabel(item.days_remaining) && (
                <span className="shrink-0 text-xs text-gray-500" data-testid="days-remaining">
                    {daysRemainingLabel(item.days_remaining)}
                </span>
            )}
            <span className="hidden w-20 shrink-0 text-right text-xs text-gray-500 sm:block">
                {isFile(item) ? convertBytes(item.size) : ''}
            </span>
            <span className="hidden w-40 shrink-0 text-xs text-gray-500 md:block">{formatDate(item.updated_at)}</span>
            <ItemMenu {...props} />
        </li>
    );
}
