import { FolderFilled, LockOutlined, StarFilled, TeamOutlined } from '@ant-design/icons';
import { useState } from 'react';
import { daysRemainingLabel } from '../lib/browser/starShare';
import { isFile } from '../types/models';
import { FileTypeIcon } from './drive/fileIcon';
import InlineRename from './InlineRename';
import ItemMenu from './ItemMenu';
import { isReadOnly } from './mainListTypes';
import { useLongPress } from './useLongPress';
import type { ItemViewProps } from './mainListTypes';

function Badges(props: ItemViewProps & { shared: boolean }) {
    return (
        <>
            {isReadOnly(props.item, props.browserItem) && (
                <span className="shrink-0 text-xs text-gray-500" title="Chỉ đọc" aria-label="Chỉ đọc">
                    <LockOutlined />
                </span>
            )}
            {props.shared && (
                <span className="shrink-0 text-xs text-gray-500" title="Đã chia sẻ" aria-label="Đã chia sẻ">
                    <TeamOutlined />
                </span>
            )}
            {props.starred && (
                <span className="shrink-0 text-xs text-gray-500" title="Đã gắn sao" aria-label="Đã gắn sao">
                    <StarFilled />
                </span>
            )}
        </>
    );
}

/**
 * One tile of the grid view, Drive style: a folder is a one-line card; a file is a card with its name on top
 * and a preview below (the thumbnail of an image when one exists, else a large type icon).
 */
export default function ItemTile(props: ItemViewProps) {
    const { item, selected, showCheckbox, dropActive } = props;
    const folder = isFile(item) ? null : item;
    const shared = props.sharedIndicator?.(item) ?? false;
    const longPress = useLongPress(props.onLongPress ? () => props.onLongPress?.(item) : undefined);
    const [thumbFailed, setThumbFailed] = useState(false);
    const thumb = isFile(item) && item.type === 'image' ? props.thumbnailUrl?.(item) : null;
    const open = () => {
        if (longPress.consume()) return;
        props.onOpen(item);
    };

    const checkbox = (
        <label className={props.touch ? 'flex h-11 w-11 shrink-0 items-center justify-center' : 'contents'}>
            <input
                type="checkbox"
                aria-label={`Chọn ${item.name}`}
                checked={selected}
                onChange={() => props.onToggleSelect(item)}
                className={showCheckbox || selected ? '' : 'hidden group-hover:block focus:block'}
            />
        </label>
    );

    const icon = isFile(item) ? (
        <FileTypeIcon name={item.name} type={item.type} size={18} />
    ) : (
        <FolderFilled style={{ fontSize: 20, color: '#5f6368' }} aria-hidden />
    );

    const name = props.renaming ? (
        <InlineRename
            initialName={item.name}
            siblingNames={props.siblingNames ?? []}
            onCommit={(next) => props.onRenameCommit?.(item, next)}
            onCancel={() => props.onRenameCancel?.()}
        />
    ) : (
        <button
            type="button"
            onClick={open}
            title={item.name}
            className={`min-w-0 flex-1 truncate text-left text-sm font-medium text-gray-900 ${props.touch ? 'min-h-11' : ''}`}
        >
            {item.name}
        </button>
    );

    return (
        <li
            data-testid={`tile-${isFile(item) ? 'file' : 'folder'}-${item.id}`}
            aria-selected={selected}
            draggable={props.draggable}
            onDragStart={(e) => props.onDragStart(item, e)}
            onDragOver={folder ? (e) => props.onDragOverFolder(folder, e) : undefined}
            onDragLeave={folder ? (e) => props.onDragLeaveFolder(folder, e) : undefined}
            onDrop={folder ? (e) => props.onDropOnFolder(folder, e) : undefined}
            onDoubleClick={open}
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
            className={`group relative flex flex-col rounded-xl ${
                selected ? 'bg-[#c2e7ff]' : 'bg-[#f0f4f9] hover:bg-[#e1e5ea]'
            } ${dropActive ? 'ring-2 ring-blue-400' : ''}`}
        >
            <div className="flex h-12 items-center gap-3 pl-4 pr-1">
                {checkbox}
                <span className={`shrink-0 ${showCheckbox || selected ? 'hidden' : 'group-hover:hidden'}`}>{icon}</span>
                {name}
                <Badges {...props} shared={shared} />
                <ItemMenu {...props} />
            </div>
            {isFile(item) && (
                <button
                    type="button"
                    tabIndex={-1}
                    onClick={open}
                    aria-label={`Xem trước ${item.name}`}
                    className="mx-2 mb-2 flex h-44 items-center justify-center overflow-hidden rounded-lg bg-white"
                >
                    {thumb && !thumbFailed ? (
                        <img
                            src={thumb}
                            alt={item.name}
                            loading="lazy"
                            className="h-full w-full object-cover"
                            onError={() => setThumbFailed(true)}
                        />
                    ) : (
                        <FileTypeIcon name={item.name} type={item.type} size={64} />
                    )}
                </button>
            )}
            {props.trashed && daysRemainingLabel(item.days_remaining) && (
                <span className="px-4 pb-2 text-xs text-gray-500" data-testid="days-remaining">
                    {daysRemainingLabel(item.days_remaining)}
                </span>
            )}
        </li>
    );
}
