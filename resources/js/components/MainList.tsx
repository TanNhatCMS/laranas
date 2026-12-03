import type { FileItem, Folder, Item, Permissions } from '../types/models';
import { convertBytes } from '../lib/api';
import { isFile } from '../types/models';

interface MainListProps {
    items: Item[];
    /** Quyen cua user hien tai tren folder dang mo (null = dung quyen rieng tung item). */
    permissions?: Permissions | null;
    trashed?: boolean;
    onOpenFolder: (folder: Folder) => void;
    onViewFile: (file: FileItem) => void;
    onRename: (item: Item) => void;
    onDelete: (item: Item) => void;
    onRestore?: (item: Item) => void;
    onDeletePermanently?: (item: Item) => void;
    onToggleShortcut: (item: Item) => void;
    onManageUsers?: (folder: Folder) => void;
}

function permsOf(item: Item): Permissions | null {
    return item.permissions ?? null;
}

function can(item: Item, key: keyof Permissions): boolean {
    const p = permsOf(item);
    return p ? p[key] : true;
}

export default function MainList({
    items,
    trashed = false,
    onOpenFolder,
    onViewFile,
    onRename,
    onDelete,
    onRestore,
    onDeletePermanently,
    onToggleShortcut,
    onManageUsers,
}: MainListProps) {
    if (items.length === 0) {
        return (
            <p className="py-10 text-center text-sm text-gray-500">{trashed ? 'Thùng rác trống.' : 'Thư mục trống.'}</p>
        );
    }
    return (
        <ul className="divide-y divide-gray-200">
            {items.map((item) => {
                const file = isFile(item);
                // `file` la boolean thuong nen TS khong narrow `item` qua no;
                // cac cho dung `item` theo kieu File/Folder phai goi lai
                // `isFile(item)` truc tiep (ternary/&& thi narrow duoc).
                return (
                    <li
                        key={`${file ? 'file' : 'folder'}-${item.id}`}
                        className="flex items-center gap-3 px-2 py-2 hover:bg-gray-50"
                    >
                        <span className="text-xl" aria-hidden>
                            {file
                                ? item.type === 'link'
                                    ? '🔗'
                                    : item.type === 'image'
                                      ? '🖼️'
                                      : item.type === 'video'
                                        ? '🎬'
                                        : item.type === 'audio'
                                          ? '🎵'
                                          : '📄'
                                : '📁'}
                        </span>
                        <button
                            type="button"
                            className="min-w-0 flex-1 truncate text-left text-sm font-medium text-gray-900"
                            onClick={() => (isFile(item) ? onViewFile(item) : onOpenFolder(item))}
                        >
                            {item.name}
                        </button>
                        <span className="hidden shrink-0 text-xs text-gray-500 sm:block">
                            {isFile(item) ? convertBytes(item.size) : ''}
                        </span>
                        <span className="hidden shrink-0 text-xs text-gray-500 md:block">
                            {isFile(item) ? item.upload_by : ''}
                        </span>
                        <span className="flex shrink-0 gap-1">
                            {trashed ? (
                                <>
                                    <button
                                        type="button"
                                        className="rounded px-2 py-1 text-xs text-blue-600 hover:bg-blue-50"
                                        onClick={() => onRestore?.(item)}
                                    >
                                        Khôi phục
                                    </button>
                                    <button
                                        type="button"
                                        className="rounded px-2 py-1 text-xs text-red-600 hover:bg-red-50"
                                        onClick={() => onDeletePermanently?.(item)}
                                    >
                                        Xóa vĩnh viễn
                                    </button>
                                </>
                            ) : (
                                <>
                                    {!isFile(item) && onManageUsers && can(item, 'update') && (
                                        <button
                                            type="button"
                                            className="rounded px-2 py-1 text-xs text-gray-600 hover:bg-gray-100"
                                            onClick={() => onManageUsers(item)}
                                        >
                                            Quyền
                                        </button>
                                    )}
                                    {can(item, 'update') && (
                                        <button
                                            type="button"
                                            className="rounded px-2 py-1 text-xs text-gray-600 hover:bg-gray-100"
                                            onClick={() => onRename(item)}
                                        >
                                            Đổi tên
                                        </button>
                                    )}
                                    <button
                                        type="button"
                                        className="rounded px-2 py-1 text-xs text-gray-600 hover:bg-gray-100"
                                        onClick={() => onToggleShortcut(item)}
                                    >
                                        Lối tắt
                                    </button>
                                    {can(item, 'delete') && (
                                        <button
                                            type="button"
                                            className="rounded px-2 py-1 text-xs text-red-600 hover:bg-red-50"
                                            onClick={() => onDelete(item)}
                                        >
                                            Xóa
                                        </button>
                                    )}
                                </>
                            )}
                        </span>
                    </li>
                );
            })}
        </ul>
    );
}
