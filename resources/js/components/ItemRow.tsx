import { FolderFilled, LockOutlined, StarFilled, TeamOutlined } from '@ant-design/icons';
import { convertBytes } from '../lib/api';
import { FileTypeIcon, shortDate } from './drive/fileIcon';
import { daysRemainingLabel } from '../lib/browser/starShare';
import { isFile } from '../types/models';
import InlineRename from './InlineRename';
import ItemMenu from './ItemMenu';
import { isReadOnly } from './mainListTypes';
import { useLongPress } from './useLongPress';
import type { ItemViewProps } from './mainListTypes';

/** Owner cell: files show their uploader ("tôi" for the signed-in user); folders have no owner. */
function Owner({ item, currentUserId }: { item: ItemViewProps['item']; currentUserId?: number }) {
    if (!isFile(item) || !item.upload_by) return <span className="text-gray-400">—</span>;
    const mine = currentUserId !== undefined && item.user_id === currentUserId;
    const label = mine ? 'tôi' : item.upload_by;
    return (
        <span className="flex min-w-0 items-center gap-2">
            <span
                aria-hidden
                className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-xs font-medium text-white ${
                    mine ? 'bg-blue-600' : 'bg-green-600'
                }`}
            >
                {item.upload_by.charAt(0).toUpperCase()}
            </span>
            <span className="truncate">{label}</span>
        </span>
    );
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
            className={`group flex min-h-12 items-center gap-3 px-2 py-1.5 ${
                selected ? 'bg-[#c2e7ff]' : 'hover:bg-[#f0f4f9]'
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
            <span className="flex w-6 shrink-0 justify-center" aria-hidden>
                {isFile(item) ? (
                    <FileTypeIcon name={item.name} type={item.type} size={20} />
                ) : (
                    <FolderFilled style={{ fontSize: 20, color: '#5f6368' }} />
                )}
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
                <span className="shrink-0 text-xs text-gray-500" title="Chỉ đọc" aria-label="Chỉ đọc">
                    <LockOutlined />
                </span>
            )}
            {shared && (
                <span className="shrink-0 text-xs text-gray-500" title="Đã chia sẻ" aria-label="Đã chia sẻ">
                    <TeamOutlined />
                </span>
            )}
            {props.starred && (
                <span className="shrink-0 text-xs text-gray-500" title="Đã gắn sao" aria-label="Đã gắn sao">
                    <StarFilled />
                </span>
            )}
            {props.trashed && daysRemainingLabel(item.days_remaining) && (
                <span className="shrink-0 text-xs text-gray-500" data-testid="days-remaining">
                    {daysRemainingLabel(item.days_remaining)}
                </span>
            )}
            <span className="hidden w-48 shrink-0 text-sm text-gray-600 lg:block">
                <Owner item={item} currentUserId={props.currentUserId} />
            </span>
            <span className="hidden w-44 shrink-0 text-sm text-gray-600 md:block">{shortDate(item.updated_at)}</span>
            <span className="hidden w-28 shrink-0 text-sm text-gray-600 sm:block">
                {isFile(item) ? convertBytes(item.size) : '—'}
            </span>
            <ItemMenu {...props} />
        </li>
    );
}
