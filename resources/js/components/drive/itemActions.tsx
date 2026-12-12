import {
    CloseOutlined,
    CopyOutlined,
    DeleteOutlined,
    DislikeOutlined,
    DownloadOutlined,
    EditOutlined,
    EnvironmentOutlined,
    ExportOutlined,
    EyeOutlined,
    FolderOpenOutlined,
    FolderOutlined,
    HistoryOutlined,
    InfoCircleOutlined,
    LinkOutlined,
    MoreOutlined,
    StarFilled,
    StarOutlined,
    UserAddOutlined,
    ArrowsAltOutlined,
    AppstoreAddOutlined,
} from '@ant-design/icons';
import { Button, Dropdown, Tooltip } from 'antd';
import type { MenuProps } from 'antd';
import { useEffect, type ReactNode } from 'react';

/** The item an action applies to; fits the home page entries and browser items. */
export interface ActionItem {
    id: number;
    name: string | null;
    kind: 'file' | 'folder';
    starred?: boolean;
}

export type ItemAction =
    | 'preview'
    | 'open-tab'
    | 'open-folder'
    | 'rename'
    | 'copy'
    | 'share'
    | 'copy-link'
    | 'move'
    | 'shortcut'
    | 'star'
    | 'details'
    | 'activity'
    | 'location'
    | 'download'
    | 'trash'
    | 'not-helpful';

/** Actions the page supports; menu entries for the others are shown disabled with the reason. */
export interface ActionSupport {
    supported: ReadonlySet<ItemAction>;
    /** Why an unsupported action is unavailable, shown as its tooltip. */
    reason?: Partial<Record<ItemAction, string>>;
}

/** Keyboard shortcuts, shown next to the menu entries and handled by `useItemShortcuts`. */
export const SHORTCUTS: Partial<Record<ItemAction, string>> = {
    preview: 'Ctrl+Alt+P',
    rename: 'Ctrl+Alt+E',
    share: 'Ctrl+Alt+A',
    move: 'Ctrl+Alt+M',
    shortcut: 'Ctrl+Alt+R',
    star: 'Ctrl+Alt+S',
    details: 'Alt+V rồi D',
    activity: 'Alt+V rồi A',
    trash: 'Delete',
};

const SHORTCUT_KEYS: { key: string; action: ItemAction }[] = [
    { key: 'p', action: 'preview' },
    { key: 'e', action: 'rename' },
    { key: 'a', action: 'share' },
    { key: 'm', action: 'move' },
    { key: 'r', action: 'shortcut' },
    { key: 's', action: 'star' },
];

function label(text: string, action: ItemAction): ReactNode {
    const shortcut = SHORTCUTS[action];
    return (
        <span className="flex min-w-56 items-center justify-between gap-6">
            <span>{text}</span>
            {shortcut && <span className="text-xs text-gray-500">{shortcut}</span>}
        </span>
    );
}

/**
 * Drive-style item menu, used by the ⋮ button and the right-click menu: Mở bằng, Đổi tên, Tạo bản sao,
 * Chia sẻ, Sắp xếp, Thông tin về tệp, Chuyển vào thùng rác, Không phải đề xuất hữu ích.
 */
export function itemMenuItems(
    item: ActionItem,
    support: ActionSupport,
    run: (action: ItemAction) => void,
): MenuProps['items'] {
    const file = item.kind === 'file';
    const entry = (action: ItemAction, text: string, icon: ReactNode) => {
        const disabled = !support.supported.has(action);
        return {
            key: action,
            icon,
            disabled,
            title: disabled ? support.reason?.[action] : undefined,
            label: label(text, action),
            onClick: () => run(action),
        };
    };
    const has = (action: ItemAction) => support.supported.has(action) || support.reason?.[action] !== undefined;
    const items: MenuProps['items'] = [
        {
            key: 'open',
            icon: <ArrowsAltOutlined />,
            label: 'Mở bằng',
            children: file
                ? [
                      entry('preview', 'Xem trước', <EyeOutlined />),
                      entry('open-tab', 'Mở trong thẻ mới', <ExportOutlined />),
                  ]
                : [entry('open-folder', 'Mở thư mục', <FolderOpenOutlined />)],
        },
        { type: 'divider' },
        entry('rename', 'Đổi tên', <EditOutlined />),
    ];
    if (has('copy')) items.push(entry('copy', 'Tạo bản sao', <CopyOutlined />));
    items.push(
        { type: 'divider' },
        {
            key: 'share-group',
            icon: <UserAddOutlined />,
            label: 'Chia sẻ',
            children: [
                entry('share', 'Chia sẻ', <UserAddOutlined />),
                entry('copy-link', 'Sao chép đường liên kết', <LinkOutlined />),
            ],
        },
        {
            key: 'organize',
            icon: <FolderOutlined />,
            label: 'Sắp xếp',
            children: [
                entry('move', 'Di chuyển', <FolderOutlined />),
                entry('shortcut', 'Thêm lối tắt', <AppstoreAddOutlined />),
                entry(
                    'star',
                    item.starred ? 'Xóa khỏi mục Có gắn dấu sao' : 'Thêm vào mục Có gắn dấu sao',
                    item.starred ? <StarFilled /> : <StarOutlined />,
                ),
            ],
        },
        {
            key: 'info',
            icon: <InfoCircleOutlined />,
            label: file ? 'Thông tin về tệp' : 'Thông tin về thư mục',
            children: [
                entry('details', 'Thông tin chi tiết', <InfoCircleOutlined />),
                entry('activity', 'Hoạt động', <HistoryOutlined />),
                entry('location', file ? 'Hiển thị vị trí tệp' : 'Hiển thị vị trí thư mục', <EnvironmentOutlined />),
            ],
        },
    );
    if (file && has('download')) items.push(entry('download', 'Tải xuống', <DownloadOutlined />));
    items.push({ type: 'divider' }, entry('trash', 'Chuyển vào thùng rác', <DeleteOutlined />));
    if (has('not-helpful')) items.push(entry('not-helpful', 'Không phải đề xuất hữu ích', <DislikeOutlined />));
    return items;
}

/** The ⋮ button of a row or card, opening `itemMenuItems`. */
export function MoreActions({
    item,
    support,
    run,
}: {
    item: ActionItem;
    support: ActionSupport;
    run: (action: ItemAction) => void;
}) {
    return (
        <Dropdown menu={{ items: itemMenuItems(item, support, run) }} trigger={['click']} placement="bottomRight">
            <Tooltip title="Thao tác khác">
                <Button
                    type="text"
                    shape="circle"
                    icon={<MoreOutlined />}
                    aria-label={`Thao tác khác với ${item.name ?? ''}`}
                    onClick={(e) => e.stopPropagation()}
                />
            </Tooltip>
        </Dropdown>
    );
}

/** Quick actions shown while the pointer is over a row: Chia sẻ, Tải xuống, Đổi tên, gắn sao. */
export function HoverActions({
    item,
    support,
    run,
}: {
    item: ActionItem;
    support: ActionSupport;
    run: (action: ItemAction) => void;
}) {
    const buttons: { action: ItemAction; title: string; icon: ReactNode }[] = [
        { action: 'share', title: 'Chia sẻ', icon: <UserAddOutlined /> },
        ...(item.kind === 'file'
            ? [{ action: 'download' as const, title: 'Tải xuống', icon: <DownloadOutlined /> }]
            : []),
        { action: 'rename', title: 'Đổi tên', icon: <EditOutlined /> },
        {
            action: 'star',
            title: item.starred ? 'Xóa khỏi mục Có gắn dấu sao' : 'Thêm vào mục Có gắn dấu sao',
            icon: item.starred ? <StarFilled /> : <StarOutlined />,
        },
    ];
    return (
        <span className="flex items-center gap-0.5" data-testid="hover-actions">
            {buttons
                .filter((b) => support.supported.has(b.action))
                .map((b) => (
                    <Tooltip
                        key={b.action}
                        title={SHORTCUTS[b.action] ? `${b.title} (${SHORTCUTS[b.action]})` : b.title}
                    >
                        <Button
                            type="text"
                            shape="circle"
                            size="small"
                            icon={b.icon}
                            aria-label={b.title}
                            onClick={(e) => {
                                e.stopPropagation();
                                run(b.action);
                            }}
                        />
                    </Tooltip>
                ))}
        </span>
    );
}

/** Right-click menu opened at the pointer position. */
export function ContextMenuAt({
    at,
    item,
    support,
    run,
    onClose,
}: {
    at: { x: number; y: number } | null;
    item: ActionItem | null;
    support: ActionSupport;
    run: (action: ItemAction) => void;
    onClose: () => void;
}) {
    if (!at || !item) return null;
    return (
        <Dropdown
            open
            menu={{
                items: itemMenuItems(item, support, (action) => {
                    onClose();
                    run(action);
                }),
            }}
            onOpenChange={(open) => {
                if (!open) onClose();
            }}
            trigger={['contextMenu']}
        >
            <span
                aria-hidden
                data-testid="context-menu-anchor"
                style={{ position: 'fixed', left: at.x, top: at.y, width: 1, height: 1 }}
            />
        </Dropdown>
    );
}

/** Bar replacing the section header while an item is selected ("đã chọn 1 mục"). */
export function SelectionBar({
    item,
    support,
    run,
    onClear,
}: {
    item: ActionItem;
    support: ActionSupport;
    run: (action: ItemAction) => void;
    onClear: () => void;
}) {
    const quick: { action: ItemAction; title: string; icon: ReactNode }[] = [
        { action: 'share', title: 'Chia sẻ', icon: <UserAddOutlined /> },
        { action: 'move', title: 'Di chuyển', icon: <FolderOutlined /> },
        { action: 'trash', title: 'Chuyển vào thùng rác', icon: <DeleteOutlined /> },
        { action: 'copy-link', title: 'Sao chép đường liên kết', icon: <LinkOutlined /> },
    ];
    return (
        <div
            role="toolbar"
            aria-label="Thao tác với mục đã chọn"
            className="mb-3 flex h-10 items-center gap-1 rounded-full bg-[#f0f4f9] px-2"
        >
            <Tooltip title="Bỏ chọn">
                <Button
                    type="text"
                    shape="circle"
                    size="small"
                    icon={<CloseOutlined />}
                    aria-label="Bỏ chọn"
                    onClick={onClear}
                />
            </Tooltip>
            <span className="mr-3 text-sm text-gray-700">đã chọn 1 mục</span>
            {quick
                .filter((q) => support.supported.has(q.action))
                .map((q) => (
                    <Tooltip key={q.action} title={q.title}>
                        <Button
                            type="text"
                            shape="circle"
                            size="small"
                            icon={q.icon}
                            aria-label={q.title}
                            onClick={() => run(q.action)}
                        />
                    </Tooltip>
                ))}
            <MoreActions item={item} support={support} run={run} />
        </div>
    );
}

/**
 * Drive's shortcuts for the selected item: Ctrl+Alt+P/E/A/M/R/S, Delete, and Alt+V then A (activity).
 * Typing in a text field never triggers them.
 */
export function useItemShortcuts(item: ActionItem | null, support: ActionSupport, run: (action: ItemAction) => void) {
    useEffect(() => {
        if (!item) return;
        let altV = false;
        const onKeyDown = (event: KeyboardEvent) => {
            const target = event.target as HTMLElement | null;
            if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) {
                return;
            }
            const key = event.key.toLowerCase();
            let action: ItemAction | undefined;
            if (event.ctrlKey && event.altKey) action = SHORTCUT_KEYS.find((s) => s.key === key)?.action;
            else if (event.key === 'Delete') action = 'trash';
            else if (event.altKey && key === 'v') {
                altV = true;
                return;
            } else if (altV && key === 'a') action = 'activity';
            altV = false;
            if (action && support.supported.has(action)) {
                event.preventDefault();
                run(action);
            }
        };
        document.addEventListener('keydown', onKeyDown);
        return () => document.removeEventListener('keydown', onKeyDown);
    }, [item, support, run]);
}
