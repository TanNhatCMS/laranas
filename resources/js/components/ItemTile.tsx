import { useState } from 'react';
import { daysRemainingLabel } from '../lib/browser/starShare';
import { isFile } from '../types/models';
import InlineRename from './InlineRename';
import ItemMenu from './ItemMenu';
import { fileIcon, isReadOnly } from './mainListTypes';
import { useLongPress } from './useLongPress';
import type { ItemViewProps } from './mainListTypes';

/** One tile of the grid view. Shows the thumbnail of an image file when one exists, else the type icon. */
export default function ItemTile(props: ItemViewProps) {
    const { item, selected, showCheckbox, dropActive } = props;
    const folder = isFile(item) ? null : item;
    const shared = props.sharedIndicator?.(item) ?? false;
    const longPress = useLongPress(props.onLongPress ? () => props.onLongPress?.(item) : undefined);
    const [thumbFailed, setThumbFailed] = useState(false);
    const thumb = isFile(item) && item.type === 'image' ? props.thumbnailUrl?.(item) : null;

    return (
        <li
            data-testid={`tile-${isFile(item) ? 'file' : 'folder'}-${item.id}`}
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
            className={`group relative flex flex-col rounded border border-gray-200 p-2 hover:bg-gray-50 ${
                selected ? 'bg-blue-50' : ''
            } ${dropActive ? 'ring-2 ring-blue-400' : ''}`}
        >
            <div className="flex items-center justify-between">
                <label className={props.touch ? 'flex h-11 w-11 items-center justify-center' : 'contents'}>
                    <input
                        type="checkbox"
                        aria-label={`Chọn ${item.name}`}
                        checked={selected}
                        onChange={() => props.onToggleSelect(item)}
                        className={
                            showCheckbox || selected ? '' : 'opacity-0 group-hover:opacity-100 focus:opacity-100'
                        }
                    />
                </label>
                <span className="flex items-center gap-1">
                    {isReadOnly(item, props.browserItem) && (
                        <span className="text-xs" title="Chỉ đọc" aria-label="Chỉ đọc">
                            🔒
                        </span>
                    )}
                    {shared && (
                        <span className="text-xs" title="Đã chia sẻ" aria-label="Đã chia sẻ">
                            🔗
                        </span>
                    )}
                    {props.starred && (
                        <span className="text-xs" title="Đã gắn sao" aria-label="Đã gắn sao">
                            ⭐
                        </span>
                    )}
                    <ItemMenu {...props} />
                </span>
            </div>
            <button
                type="button"
                className="flex h-24 items-center justify-center"
                onClick={() => {
                    if (longPress.consume()) return;
                    props.onOpen(item);
                }}
            >
                {thumb && !thumbFailed ? (
                    <img
                        src={thumb}
                        alt={item.name}
                        loading="lazy"
                        className="max-h-24 max-w-full object-contain"
                        onError={() => setThumbFailed(true)}
                    />
                ) : (
                    <span className="text-5xl" aria-hidden>
                        {fileIcon(item)}
                    </span>
                )}
            </button>
            {props.renaming ? (
                <InlineRename
                    initialName={item.name}
                    siblingNames={props.siblingNames ?? []}
                    onCommit={(name) => props.onRenameCommit?.(item, name)}
                    onCancel={() => props.onRenameCancel?.()}
                />
            ) : (
                <span className="mt-1 truncate text-center text-sm font-medium text-gray-900" title={item.name}>
                    {item.name}
                </span>
            )}
            {props.trashed && daysRemainingLabel(item.days_remaining) && (
                <span className="text-center text-xs text-gray-500" data-testid="days-remaining">
                    {daysRemainingLabel(item.days_remaining)}
                </span>
            )}
        </li>
    );
}
