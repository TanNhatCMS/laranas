import { CloseOutlined, FileSearchOutlined, FolderFilled, HddOutlined } from '@ant-design/icons';
import { Tabs } from 'antd';
import { useCallback, useEffect, useState, type ReactNode } from 'react';
import { apiPost, convertBytes } from '../../lib/api';
import { CommentsSection, type ActivityView } from '../DetailsPanel';
import { FileTypeIcon, shortDate } from './fileIcon';

/** What the panel needs to know about a file or folder (fits `Item` and the home page entries). */
export interface InfoItem {
    id: number;
    name: string | null;
    kind: 'file' | 'folder';
    type?: string;
    size?: number | string;
    folder_id?: number | null;
    location?: string | null;
    upload_by?: string;
    user_id?: number;
    created_at?: string;
    updated_at?: string;
}

/** The folder the page shows, used when nothing is selected (header and activity of that folder). */
export interface InfoContext {
    id: number | null;
    name: string;
}

interface Member {
    id: number;
    name: string;
    username: string;
}

interface Members {
    admin: Member[];
    editors: Member[];
    viewers: Member[];
}

const TYPE_LABEL: Record<string, string> = {
    folder: 'Thư mục',
    document: 'Tài liệu',
    image: 'Hình ảnh',
    video: 'Video',
    audio: 'Âm thanh',
    link: 'Liên kết',
    file: 'Tệp',
};

const ACTION_VERB: Record<string, string> = {
    created: 'đã tạo một mục',
    renamed: 'đã đổi tên một mục',
    moved: 'đã di chuyển một mục',
    deleted: 'đã chuyển một mục vào thùng rác',
    restored: 'đã khôi phục một mục',
    shared: 'đã chia sẻ một mục',
    share_revoked: 'đã thu hồi chia sẻ một mục',
    downloaded: 'đã tải xuống một mục',
    updated: 'đã chỉnh sửa một mục',
    role_changed: 'đã thay đổi quyền truy cập',
    drive_created: 'đã tạo drive dùng chung này',
    drive_member_added: 'đã thêm một thành viên',
    drive_member_role_changed: 'đã đổi vai trò của một thành viên',
    drive_member_removed: 'đã gỡ một thành viên',
};

const STORAGE_KEY = 'laranas.infoPanel';

/** Browser `Item` (file or folder, optionally with `location` from the drive views) to the panel shape. */
export function toInfoItem(item: {
    id: number;
    name: string | null;
    size?: number | string;
    type?: string;
    folder_id?: number | null;
    location?: string | null;
    upload_by?: string;
    user_id?: number;
    created_at?: string;
    updated_at?: string;
}): InfoItem {
    const file = item.size !== undefined;
    return {
        id: item.id,
        name: item.name,
        kind: file ? 'file' : 'folder',
        type: file ? item.type : undefined,
        size: item.size,
        folder_id: item.folder_id,
        location: item.location,
        upload_by: item.upload_by,
        user_id: item.user_id,
        created_at: item.created_at,
        updated_at: item.updated_at,
    };
}

/** Open state of the details panel, kept across pages like Drive does. */
export function useInfoPanel(): [boolean, (open: boolean) => void, () => void] {
    // Read after mount: the server has no localStorage, and the first render must match its HTML.
    const [open, setOpenState] = useState(false);
    useEffect(() => {
        try {
            setOpenState(window.localStorage.getItem(STORAGE_KEY) === 'open');
        } catch {
            // Storage may be unavailable (private mode); the panel starts closed.
        }
    }, []);
    const setOpen = useCallback((next: boolean) => {
        setOpenState(next);
        try {
            window.localStorage.setItem(STORAGE_KEY, next ? 'open' : 'closed');
        } catch {
            // Storage may be unavailable (private mode); the panel still works for this page.
        }
    }, []);
    const toggle = useCallback(() => setOpen(!open), [open, setOpen]);
    return [open, setOpen, toggle];
}

/** Time bucket heading for an activity, as in the Drive activity tab. */
export function activityGroup(createdAt: string, now: Date = new Date()): string {
    const date = new Date(createdAt);
    if (Number.isNaN(date.getTime())) return 'Trước đó';
    const days = (now.getTime() - date.getTime()) / 86_400_000;
    if (date.toDateString() === now.toDateString()) return 'Hôm nay';
    if (days < 7) return '7 ngày qua';
    if (days < 30) return '30 ngày qua';
    if (date.getFullYear() === now.getFullYear()) return 'Năm nay';
    return 'Trước đó';
}

/** `11:52 21 thg 10` (time then the short date). */
function activityTime(value: string): string {
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return value;
    const hh = String(date.getHours()).padStart(2, '0');
    const mm = String(date.getMinutes()).padStart(2, '0');
    return `${hh}:${mm} ${shortDate(value)}`;
}

function fullDate(value?: string): string {
    if (!value) return '—';
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return value;
    return `${date.getDate()} thg ${date.getMonth() + 1}, ${date.getFullYear()}`;
}

function Initial({ name, size = 32 }: { name: string; size?: number }) {
    return (
        <span
            aria-hidden
            className="flex shrink-0 items-center justify-center rounded-full bg-blue-600 font-medium text-white"
            style={{ width: size, height: size, fontSize: size * 0.42 }}
        >
            {name.charAt(0).toUpperCase() || '?'}
        </span>
    );
}

function ItemIcon({ item, size = 20 }: { item: InfoItem; size?: number }) {
    return item.kind === 'folder' ? (
        <FolderFilled style={{ fontSize: size, color: '#5f6368' }} aria-hidden />
    ) : (
        <FileTypeIcon name={item.name} type={item.type} size={size} />
    );
}

function Chip({ icon, label }: { icon: ReactNode; label: string }) {
    return (
        <span className="inline-flex max-w-full items-center gap-2 rounded-md border border-gray-400 px-2 py-0.5 text-sm text-gray-800">
            {icon}
            <span className="truncate">{label}</span>
        </span>
    );
}

function EmptyIllustration() {
    return (
        <div className="flex flex-col items-center gap-4 px-6 py-10 text-center">
            <div className="relative flex h-32 w-32 items-center justify-center rounded-full bg-[#f0f4f9]">
                <FileSearchOutlined style={{ fontSize: 56, color: '#1a73e8' }} aria-hidden />
                <span className="absolute left-3 top-4 h-4 w-4 rounded-full bg-green-500" aria-hidden />
                <span className="absolute bottom-6 right-2 h-6 w-6 rounded bg-red-100" aria-hidden />
            </div>
            <p className="text-sm text-gray-700">Chọn một mục để xem chi tiết</p>
        </div>
    );
}

function useMembers(folderId: number | null | undefined): Members | null {
    const [members, setMembers] = useState<Members | null>(null);
    useEffect(() => {
        setMembers(null);
        if (!folderId) return;
        let alive = true;
        apiPost<{ members?: Members }>('/api/v1/folders', { id: folderId })
            .then((res) => {
                if (alive && res.success && res.data?.members) setMembers(res.data.members);
            })
            .catch(() => undefined);
        return () => {
            alive = false;
        };
    }, [folderId]);
    return members;
}

function useActivity(subject: { kind: 'file' | 'folder'; id: number } | null) {
    const [activities, setActivities] = useState<ActivityView[] | null>(null);
    const kind = subject?.kind;
    const id = subject?.id;
    const load = useCallback(async () => {
        if (!kind || !id) {
            setActivities([]);
            return;
        }
        try {
            const res = await apiPost<{ activities: ActivityView[] }>('/api/v1/activity', {
                subject_type: kind,
                subject_id: id,
            });
            setActivities(res.success ? (res.data?.activities ?? []) : []);
        } catch {
            setActivities([]);
        }
    }, [kind, id]);
    useEffect(() => {
        setActivities(null);
        void load();
    }, [load]);
    return { activities, reload: load };
}

function DetailsTab({
    item,
    thumbnailUrl,
    currentUserId,
    onManageAccess,
}: {
    item: InfoItem;
    thumbnailUrl?: string | null;
    currentUserId?: number;
    onManageAccess?: () => void;
}) {
    const folderId = item.kind === 'folder' ? item.id : item.folder_id;
    const members = useMembers(folderId);
    const people = members ? [...members.admin, ...members.editors, ...members.viewers] : [];
    const unique = people.filter((p, i) => people.findIndex((q) => q.id === p.id) === i);
    const mine = currentUserId !== undefined && item.user_id === currentUserId;

    const rows: { label: string; value: ReactNode }[] = [
        { label: 'Loại', value: TYPE_LABEL[item.kind === 'folder' ? 'folder' : (item.type ?? 'file')] ?? item.type },
    ];
    if (item.kind === 'file' && item.size !== undefined) {
        const size = Number(item.size);
        rows.push({ label: 'Kích thước', value: Number.isFinite(size) ? convertBytes(size) : String(item.size) });
    }
    if (item.location !== undefined || item.folder_id) {
        rows.push({
            label: 'Địa điểm',
            value: <Chip icon={<FolderFilled className="text-gray-600" />} label={item.location ?? 'Drive của tôi'} />,
        });
    }
    if (item.kind === 'file' && item.upload_by)
        rows.push({ label: 'Chủ sở hữu', value: mine ? 'tôi' : item.upload_by });
    rows.push({ label: 'Lần sửa đổi gần nhất', value: fullDate(item.updated_at) });
    rows.push({ label: 'Đã tạo', value: fullDate(item.created_at) });

    return (
        <div className="flex flex-col gap-5">
            <div className="flex h-44 items-center justify-center overflow-hidden rounded-lg border border-gray-200 bg-[#f0f4f9]">
                {thumbnailUrl ? (
                    <img src={thumbnailUrl} alt={item.name ?? ''} className="h-full w-full object-cover" />
                ) : (
                    <ItemIcon item={item} size={72} />
                )}
            </div>

            <section aria-label="Người có quyền truy cập" className="flex flex-col gap-2 border-t border-gray-200 pt-4">
                <h3 className="text-base font-medium text-gray-900">Người có quyền truy cập</h3>
                {unique.length > 0 ? (
                    <>
                        <div className="flex -space-x-1">
                            {unique.slice(0, 8).map((p) => (
                                <span
                                    key={p.id}
                                    title={`${p.name} (@${p.username})`}
                                    className="rounded-full ring-2 ring-white"
                                >
                                    <Initial name={p.name} size={28} />
                                </span>
                            ))}
                        </div>
                        <p className="text-xs text-gray-600">
                            {unique.length} người có quyền trên thư mục {item.kind === 'folder' ? 'này' : 'chứa tệp'}.
                        </p>
                    </>
                ) : (
                    <p className="text-xs text-gray-600">Chỉ những người có quyền trên thư mục mới thấy mục này.</p>
                )}
                {onManageAccess && (
                    <button
                        type="button"
                        onClick={onManageAccess}
                        className="self-start rounded-full border border-gray-500 px-4 py-1.5 text-sm font-medium text-blue-700 hover:bg-blue-50"
                    >
                        Quản lý quyền truy cập
                    </button>
                )}
            </section>

            <section
                aria-label={item.kind === 'folder' ? 'Thông tin chi tiết về thư mục' : 'Thông tin chi tiết về tệp'}
                className="flex flex-col gap-3 border-t border-gray-200 pt-4"
            >
                <h3 className="text-base font-medium text-gray-900">
                    {item.kind === 'folder' ? 'Thông tin chi tiết về thư mục' : 'Thông tin chi tiết về tệp'}
                </h3>
                <dl className="flex flex-col gap-3">
                    {rows.map((row) => (
                        <div key={row.label}>
                            <dt className="text-xs font-medium text-gray-900">{row.label}</dt>
                            <dd className="text-sm text-gray-700">{row.value}</dd>
                        </div>
                    ))}
                </dl>
            </section>
        </div>
    );
}

function ActivityTab({
    subject,
    itemLabel,
    currentUserId,
}: {
    subject: { kind: 'file' | 'folder'; id: number; name: string; type?: string } | null;
    itemLabel?: InfoItem | null;
    currentUserId?: number;
}) {
    const { activities, reload } = useActivity(subject ? { kind: subject.kind, id: subject.id } : null);
    if (!subject) return <EmptyIllustration />;

    const groups: { label: string; entries: ActivityView[] }[] = [];
    for (const entry of activities ?? []) {
        const label = activityGroup(entry.created_at);
        const last = groups[groups.length - 1];
        if (last && last.label === label) last.entries.push(entry);
        else groups.push({ label, entries: [entry] });
    }
    const chipItem: InfoItem = itemLabel ?? {
        id: subject.id,
        name: subject.name,
        kind: subject.kind,
        type: subject.type,
    };

    return (
        <div className="flex flex-col gap-4">
            {activities === null ? (
                <p className="text-sm text-gray-500">Đang tải…</p>
            ) : groups.length === 0 ? (
                <p className="text-sm text-gray-500">Chưa có hoạt động nào.</p>
            ) : (
                groups.map((group) => (
                    <section key={group.label} aria-label={group.label}>
                        <h3 className="mb-3 text-base font-medium text-gray-900">{group.label}</h3>
                        <ol className="flex flex-col gap-5">
                            {group.entries.map((entry) => {
                                const me = entry.causer && entry.causer.id === currentUserId;
                                const who = me ? 'Bạn' : (entry.causer?.name ?? 'Ai đó');
                                return (
                                    <li key={entry.id} className="flex gap-3">
                                        <Initial name={entry.causer?.name ?? '?'} />
                                        <div className="flex min-w-0 flex-col gap-1">
                                            <span className="text-sm text-gray-900">
                                                {who} {ACTION_VERB[entry.action] ?? entry.action}
                                            </span>
                                            <span className="text-xs text-gray-500">
                                                {activityTime(entry.created_at)}
                                            </span>
                                            <Chip
                                                icon={<ItemIcon item={chipItem} size={14} />}
                                                label={chipItem.name ?? ''}
                                            />
                                        </div>
                                    </li>
                                );
                            })}
                        </ol>
                    </section>
                ))
            )}
            {subject.kind === 'file' && (
                <div className="border-t border-gray-200 pt-4">
                    <CommentsSection fileId={subject.id} onPosted={() => void reload()} />
                </div>
            )}
        </div>
    );
}

interface InfoPanelProps {
    /** Selected item; `null` shows the page context or the empty state. */
    item: InfoItem | null;
    /** Folder the page shows. Without it and without an item, the panel shows only the empty state. */
    context?: InfoContext | null;
    currentUserId?: number;
    thumbnailUrl?: string | null;
    onClose: () => void;
    onManageAccess?: () => void;
    /** Switches to a tab when it changes (e.g. "Thông tin về tệp → Hoạt động"); `nonce` repeats a request. */
    requestedTab?: { tab: 'details' | 'activity'; nonce: number } | null;
}

/** Drive-style details panel: header, Chi tiết and Hoạt động tabs for the selected item or the open folder. */
export default function InfoPanel({
    item,
    context,
    currentUserId,
    thumbnailUrl,
    onClose,
    onManageAccess,
    requestedTab,
}: InfoPanelProps) {
    const [tab, setTab] = useState<'details' | 'activity'>(requestedTab?.tab ?? 'details');
    useEffect(() => {
        if (requestedTab) setTab(requestedTab.tab);
    }, [requestedTab]);
    const subject = item
        ? { kind: item.kind, id: item.id, name: item.name ?? '', type: item.type }
        : context?.id
          ? { kind: 'folder' as const, id: context.id, name: context.name }
          : null;
    const showTabs = item !== null || context !== undefined;

    return (
        <aside
            role="complementary"
            aria-label="Thông tin chi tiết"
            className="flex h-full w-full flex-col overflow-hidden rounded-2xl bg-white"
        >
            <div className="flex items-start gap-3 px-4 pb-2 pt-4">
                <div className="flex min-w-0 flex-1 items-start gap-3">
                    {item ? (
                        <>
                            <span className="pt-0.5">
                                <ItemIcon item={item} />
                            </span>
                            <h2 className="line-clamp-3 break-words text-base text-gray-900">{item.name}</h2>
                        </>
                    ) : context ? (
                        <>
                            <HddOutlined className="pt-1 text-gray-600" aria-hidden />
                            <h2 className="truncate text-base text-gray-900">{context.name}</h2>
                        </>
                    ) : null}
                </div>
                <button
                    type="button"
                    aria-label="Đóng thông tin chi tiết"
                    onClick={onClose}
                    className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-gray-700 hover:bg-gray-100"
                >
                    <CloseOutlined />
                </button>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-4">
                {showTabs ? (
                    <Tabs
                        activeKey={tab}
                        onChange={(key) => setTab(key as 'details' | 'activity')}
                        centered
                        items={[
                            {
                                key: 'details',
                                label: 'Chi tiết',
                                children: item ? (
                                    <DetailsTab
                                        item={item}
                                        thumbnailUrl={thumbnailUrl}
                                        currentUserId={currentUserId}
                                        onManageAccess={onManageAccess}
                                    />
                                ) : (
                                    <EmptyIllustration />
                                ),
                            },
                            {
                                key: 'activity',
                                label: 'Hoạt động',
                                children:
                                    tab === 'activity' ? (
                                        <ActivityTab subject={subject} itemLabel={item} currentUserId={currentUserId} />
                                    ) : null,
                            },
                        ]}
                    />
                ) : (
                    <EmptyIllustration />
                )}
            </div>
        </aside>
    );
}
