import {
    DownOutlined,
    FolderFilled,
    FolderOpenOutlined,
    HddOutlined,
    RightOutlined,
    StarFilled,
    TeamOutlined,
} from '@ant-design/icons';
import { Link, router, usePage } from '@inertiajs/react';
import { Alert, Button, Empty, Input, Modal, Skeleton, Table, Typography } from 'antd';
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import DriveLayout from '../components/drive/DriveLayout';
import FolderTree from '../components/drive/FolderTree';
import {
    ContextMenuAt,
    HoverActions,
    MoreActions,
    SelectionBar,
    useItemShortcuts,
    type ActionItem,
    type ActionSupport,
    type ItemAction,
} from '../components/drive/itemActions';
import ShareDialog, { shareUrl } from '../components/ShareDialog';
import InfoPanel, { toInfoItem, useInfoPanel } from '../components/drive/InfoPanel';
import ViewToggle, { DetailsButton, viewShortcut } from '../components/drive/ViewToggle';
import { useThumbnails } from '../lib/browser/thumbnails';
import { FileTypeIcon, shortDate } from '../components/drive/fileIcon';
import MobileNav from '../components/MobileNav';
import { apiPost } from '../lib/api';
import type { ItemKey } from '../lib/browser/selection';
import { setStar } from '../lib/browser/starShare';
import type { FileItem, Item, SharedProps } from '../types/models';

/** One entry of `/api/v1/recent` or `/api/v1/file/search`. `size` marks a file. */
export interface DriveEntry {
    id: number;
    name: string | null;
    item_type?: 'file' | 'folder';
    size?: number | string;
    type?: string;
    path?: string;
    folder_id?: number | null;
    user_id?: number;
    upload_by?: string;
    updated_at?: string;
    created_at?: string;
    starred?: boolean;
    location?: string | null;
}

const SUGGESTED_FOLDERS = 6;
const SUGGESTED_FILES = 10;

export function isFileEntry(entry: DriveEntry): boolean {
    return entry.item_type ? entry.item_type === 'file' : entry.size !== undefined;
}

/**
 * Splits recent items into suggested folders and files, most recently updated first.
 * `expanded` ("Xem thêm") keeps every loaded file; `more` says whether that shows anything extra.
 */
export function suggestions(
    items: DriveEntry[],
    expanded = false,
): { folders: DriveEntry[]; files: DriveEntry[]; more: boolean } {
    const files = items.filter(isFileEntry);
    return {
        folders: items.filter((i) => !isFileEntry(i)).slice(0, SUGGESTED_FOLDERS),
        files: expanded ? files : files.slice(0, SUGGESTED_FILES),
        more: files.length > SUGGESTED_FILES,
    };
}

function listOf(value: unknown): DriveEntry[] {
    if (Array.isArray(value)) return value as DriveEntry[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: DriveEntry[] }).data;
    }
    return [];
}

/** `?q=` of the Inertia page URL, which the server and the browser both know, so SSR and hydration agree. */
function queryOf(url: string): string {
    return new URL(url, 'http://localhost').searchParams.get('q')?.trim() ?? '';
}

function folderHref(id: number | null | undefined): string {
    return id ? `/my-drive?folder=${id}` : '/my-drive';
}

const HIDDEN_KEY = 'laranas.hiddenSuggestions';

/** Suggestions the user marked "Không phải đề xuất hữu ích", kept in this browser. */
function readHidden(): Set<string> {
    try {
        const raw = typeof window === 'undefined' ? null : window.localStorage.getItem(HIDDEN_KEY);
        return new Set(raw ? (JSON.parse(raw) as string[]) : []);
    } catch {
        return new Set();
    }
}

function writeHidden(keys: Set<string>) {
    try {
        window.localStorage.setItem(HIDDEN_KEY, JSON.stringify([...keys]));
    } catch {
        // Storage may be unavailable; the item is still hidden for this page.
    }
}

function actionItem(entry: DriveEntry): ActionItem {
    return { id: entry.id, name: entry.name, kind: isFileEntry(entry) ? 'file' : 'folder', starred: entry.starred };
}

/** Folder that holds the entry: a file's folder, or a folder's parent. */
function parentOf(entry: DriveEntry): number | null | undefined {
    return entry.folder_id;
}

function CollapsibleSection({ title, extra, children }: { title: string; extra?: ReactNode; children: ReactNode }) {
    const [open, setOpen] = useState(true);
    return (
        <section aria-label={title} className="mb-6">
            <div className="mb-3 flex items-center justify-between">
                <button
                    type="button"
                    onClick={() => setOpen((v) => !v)}
                    aria-expanded={open}
                    className="flex items-center gap-3 rounded-full px-2 py-1 text-base font-medium text-gray-800 hover:bg-gray-100"
                >
                    {open ? <DownOutlined className="text-xs" /> : <RightOutlined className="text-xs" />}
                    {title}
                </button>
                {open && extra}
            </div>
            {open && children}
        </section>
    );
}

export default function Home() {
    const { props, url } = usePage<SharedProps>();
    const me = props.auth.user;
    const [query, setQuery] = useState(() => queryOf(url));
    const [submitted, setSubmitted] = useState(() => queryOf(url));
    const [items, setItems] = useState<DriveEntry[]>([]);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [layout, setLayout] = useState<'list' | 'grid'>('list');
    const [expanded, setExpanded] = useState(false);
    const [selectedKey, setSelectedKey] = useState<string | null>(null);
    const [infoOpen, setInfoOpen, toggleInfo] = useInfoPanel();
    const [notice, setNotice] = useState('');
    // Read after mount: the server has no localStorage, and the first render must match its HTML.
    const [hidden, setHidden] = useState<Set<string>>(() => new Set());
    useEffect(() => setHidden(readHidden()), []);
    const [menuAt, setMenuAt] = useState<{ x: number; y: number; key: string } | null>(null);
    const [renameTarget, setRenameTarget] = useState<DriveEntry | null>(null);
    const [renameValue, setRenameValue] = useState('');
    const [moveTarget, setMoveTarget] = useState<DriveEntry | null>(null);
    const [moveDestination, setMoveDestination] = useState<number | null>(null);
    const [trashTarget, setTrashTarget] = useState<DriveEntry | null>(null);
    const [shareTarget, setShareTarget] = useState<DriveEntry | null>(null);
    const [requestedTab, setRequestedTab] = useState<{ tab: 'details' | 'activity'; nonce: number } | null>(null);
    const keyOf = (entry: DriveEntry) => `${isFileEntry(entry) ? 'file' : 'folder'}:${entry.id}`;
    const selected = items.find((entry) => keyOf(entry) === selectedKey) ?? null;

    // Alt+V then L, G or D, as on the other drive pages.
    useEffect(() => {
        let pending = false;
        const onKeyDown = (event: KeyboardEvent) => {
            const target = event.target as HTMLElement | null;
            if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable))
                return;
            const result = viewShortcut(event, pending);
            pending = result.pending;
            if (result.view) setLayout(result.view);
            if (result.details) toggleInfo();
            if (result.view || result.details || result.pending) event.preventDefault();
        };
        document.addEventListener('keydown', onKeyDown);
        return () => document.removeEventListener('keydown', onKeyDown);
    }, [toggleInfo]);

    const load = useCallback(async (text: string) => {
        setLoading(true);
        setError('');
        try {
            if (text) {
                const res = await apiPost<{ files: DriveEntry[]; folders: DriveEntry[] }>('/api/v1/file/search', {
                    name: text,
                });
                if (!res.success) throw new Error(res.message ?? 'Không tìm được.');
                setItems([
                    ...(res.data?.folders ?? []).map((f) => ({ ...f, item_type: 'folder' as const })),
                    ...(res.data?.files ?? []).map((f) => ({ ...f, item_type: 'file' as const })),
                ]);
            } else {
                const res = await apiPost<{ items: unknown }>('/api/v1/recent', {});
                if (!res.success) throw new Error(res.message ?? 'Không tải được dữ liệu.');
                setItems(listOf(res.data?.items));
            }
        } catch (err) {
            setItems([]);
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void load(submitted);
    }, [load, submitted]);

    const searching = submitted !== '';
    const { folders, files, more } = useMemo(
        () =>
            searching
                ? { folders: items.filter((i) => !isFileEntry(i)), files: items.filter(isFileEntry), more: false }
                : suggestions(
                      items.filter((i) => !hidden.has(keyOf(i))),
                      expanded,
                  ),
        // keyOf only reads the entry.
        // eslint-disable-next-line react-hooks/exhaustive-deps
        [items, searching, hidden, expanded],
    );

    const thumbnailUrl = useThumbnails(files as unknown as FileItem[], !loading);

    function search(text: string) {
        const trimmed = text.trim();
        window.history.replaceState(null, '', trimmed ? `/?q=${encodeURIComponent(trimmed)}` : '/');
        setSubmitted(trimmed);
    }

    async function openFile(file: DriveEntry) {
        try {
            const res = await apiPost<{ url?: string }>('/api/v1/getfile', {
                path: (file.path ?? '').replace('files/', ''),
            });
            if (res.success && res.data?.url) window.open(res.data.url, '_blank', 'noopener');
            else setError(res.message ?? 'Không lấy được link xem tệp.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }

    async function toggleStar(entry: DriveEntry) {
        const key = `${isFileEntry(entry) ? 'file' : 'folder'}:${entry.id}` as ItemKey;
        const res = await setStar(key, !entry.starred).catch(() => ({ ok: false }));
        if (res.ok) {
            setItems((all) => all.map((i) => (i === entry ? { ...i, starred: !entry.starred } : i)));
            setNotice(entry.starred ? 'Đã xóa khỏi mục Có gắn dấu sao.' : 'Đã thêm vào mục Có gắn dấu sao.');
        } else setError('Không cập nhật được dấu sao.');
    }

    const support: ActionSupport = useMemo(
        () => ({
            supported: new Set<ItemAction>([
                'preview',
                'open-tab',
                'open-folder',
                'rename',
                'share',
                'copy-link',
                'move',
                'shortcut',
                'star',
                'details',
                'activity',
                'location',
                'download',
                'trash',
                ...(searching ? [] : (['not-helpful'] as const)),
            ]),
            reason: { copy: 'Máy chủ chưa hỗ trợ tạo bản sao.' },
        }),
        [searching],
    );

    async function copyLink(entry: DriveEntry) {
        try {
            const res = await apiPost<{ token?: string }>('/api/v1/share-links/create', {
                shareable_type: isFileEntry(entry) ? 'file' : 'folder',
                shareable_id: entry.id,
                role: 'viewer',
                expires_at: null,
                block_download: false,
            });
            if (!res.success || !res.data?.token) throw new Error(res.message ?? 'Không tạo được đường liên kết.');
            await navigator.clipboard.writeText(shareUrl(res.data.token));
            setNotice('Đã sao chép đường liên kết (chỉ xem).');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không sao chép được đường liên kết.');
        }
    }

    async function addShortcut(entry: DriveEntry) {
        const folder = !isFileEntry(entry);
        const res = await apiPost(
            folder ? '/api/v1/folders/set-shortcut' : '/api/v1/file/set-shortcut',
            folder ? { folder_id: entry.id, shortcut: true } : { file_id: entry.id, shortcut: true },
        ).catch((err: unknown) => ({ success: false, message: err instanceof Error ? err.message : undefined }));
        if (res.success) setNotice('Đã thêm lối tắt.');
        else setError(res.message ?? 'Không thêm được lối tắt.');
    }

    async function download(entry: DriveEntry) {
        try {
            const res = await apiPost<{ url?: string }>('/api/v1/getfile', {
                path: (entry.path ?? '').replace('files/', ''),
            });
            if (!res.success || !res.data?.url) throw new Error(res.message ?? 'Không tải xuống được.');
            const link = document.createElement('a');
            link.href = res.data.url;
            link.download = entry.name ?? '';
            link.rel = 'noopener';
            document.body.appendChild(link);
            link.click();
            link.remove();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải xuống được.');
        }
    }

    function showInfo(entry: DriveEntry, tab: 'details' | 'activity') {
        setSelectedKey(keyOf(entry));
        setRequestedTab({ tab, nonce: Date.now() });
        setInfoOpen(true);
    }

    function runAction(entry: DriveEntry, action: ItemAction) {
        const file = isFileEntry(entry);
        switch (action) {
            case 'preview':
                router.visit(`/my-drive?folder=${entry.folder_id ?? ''}&preview=${entry.id}`);
                break;
            case 'open-tab':
                void openFile(entry);
                break;
            case 'open-folder':
                router.visit(folderHref(entry.id));
                break;
            case 'rename':
                setRenameTarget(entry);
                setRenameValue(entry.name ?? '');
                break;
            case 'share':
                setShareTarget(entry);
                break;
            case 'copy-link':
                void copyLink(entry);
                break;
            case 'move':
                setMoveTarget(entry);
                setMoveDestination(null);
                break;
            case 'shortcut':
                void addShortcut(entry);
                break;
            case 'star':
                void toggleStar(entry);
                break;
            case 'details':
                showInfo(entry, 'details');
                break;
            case 'activity':
                showInfo(entry, 'activity');
                break;
            case 'location':
                router.visit(folderHref(parentOf(entry)));
                break;
            case 'download':
                if (file) void download(entry);
                break;
            case 'trash':
                setTrashTarget(entry);
                break;
            case 'not-helpful': {
                const next = new Set(hidden).add(keyOf(entry));
                setHidden(next);
                writeHidden(next);
                if (selectedKey === keyOf(entry)) setSelectedKey(null);
                setNotice('Đã ẩn khỏi danh sách đề xuất.');
                break;
            }
            default:
                break;
        }
    }

    async function submitRename() {
        const entry = renameTarget;
        const name = renameValue.trim();
        if (!entry || !name) return;
        const res = await apiPost(isFileEntry(entry) ? '/api/v1/file/update' : '/api/v1/folders/update', {
            id: entry.id,
            name,
        }).catch((err: unknown) => ({ success: false, message: err instanceof Error ? err.message : undefined }));
        if (res.success) {
            setItems((all) => all.map((i) => (i === entry ? { ...i, name } : i)));
            setRenameTarget(null);
            setNotice('Đã đổi tên.');
        } else setError(res.message ?? 'Không đổi tên được.');
    }

    async function submitMove() {
        const entry = moveTarget;
        if (!entry || !moveDestination) return;
        const res = await apiPost(isFileEntry(entry) ? '/api/v1/file/update' : '/api/v1/folders/update', {
            id: entry.id,
            name: entry.name,
            folder_id: moveDestination,
        }).catch((err: unknown) => ({ success: false, message: err instanceof Error ? err.message : undefined }));
        if (res.success) {
            setMoveTarget(null);
            setNotice('Đã di chuyển.');
            void load(submitted);
        } else setError(res.message ?? 'Không di chuyển được.');
    }

    async function submitTrash() {
        const entry = trashTarget;
        if (!entry) return;
        const res = await apiPost(isFileEntry(entry) ? '/api/v1/file/delete' : '/api/v1/folders/delete', {
            id: entry.id,
        }).catch((err: unknown) => ({ success: false, message: err instanceof Error ? err.message : undefined }));
        setTrashTarget(null);
        if (res.success) {
            setItems((all) => all.filter((i) => i !== entry));
            if (selectedKey === keyOf(entry)) setSelectedKey(null);
            setNotice('Đã chuyển vào thùng rác.');
        } else setError(res.message ?? 'Không chuyển được vào thùng rác.');
    }

    const run = (entry: DriveEntry) => (action: ItemAction) => runAction(entry, action);

    function moreButton(entry: DriveEntry) {
        return <MoreActions item={actionItem(entry)} support={support} run={run(entry)} />;
    }

    function openMenuAt(entry: DriveEntry, event: React.MouseEvent) {
        event.preventDefault();
        setSelectedKey(keyOf(entry));
        setMenuAt({ x: event.clientX, y: event.clientY, key: keyOf(entry) });
    }

    const menuEntry = menuAt ? (items.find((i) => keyOf(i) === menuAt.key) ?? null) : null;
    const runSelected = useCallback(
        (action: ItemAction) => {
            if (selected) runAction(selected, action);
        },
        // runAction reads the latest state on each render.
        // eslint-disable-next-line react-hooks/exhaustive-deps
        [selected],
    );
    useItemShortcuts(selected ? actionItem(selected) : null, support, runSelected);

    const isMine = (entry: DriveEntry) => me !== null && me !== undefined && entry.user_id === me.id;

    function avatar(entry: DriveEntry, size = 24) {
        const mine = isMine(entry);
        const letter = (mine ? (me?.name ?? '') : (entry.upload_by ?? '?')).charAt(0).toUpperCase();
        return (
            <span
                aria-hidden
                className={`flex shrink-0 items-center justify-center rounded-full font-medium text-white ${
                    mine ? 'bg-blue-600' : 'bg-green-700'
                }`}
                style={{ width: size, height: size, fontSize: size * 0.45 }}
            >
                {letter}
            </span>
        );
    }

    function owner(entry: DriveEntry): ReactNode {
        return (
            <span className="flex items-center gap-2">
                {avatar(entry)}
                <span className="truncate">{isMine(entry) ? 'tôi' : (entry.upload_by ?? '—')}</span>
            </span>
        );
    }

    /** Drive's "why suggested" text: who acted and when (`Bạn đã tải lên • 09:32`). */
    const reason = (entry: DriveEntry) => {
        const date = shortDate(entry.updated_at ?? entry.created_at);
        if (!date) return '—';
        const uploaded = entry.created_at !== undefined && entry.created_at === entry.updated_at;
        const verb = uploaded ? 'đã tải lên' : 'đã sửa đổi';
        return `${isMine(entry) ? 'Bạn ' + verb : verb.charAt(0).toUpperCase() + verb.slice(1)} • ${date}`;
    };

    const fileName = (entry: DriveEntry) => (
        <span className="flex min-w-0 items-center gap-3">
            <FileTypeIcon name={entry.name} type={entry.type} />
            <span className="truncate font-medium text-gray-800">{entry.name ?? '(không tên)'}</span>
            {entry.starred && <StarFilled className="text-xs text-gray-400" aria-label="Có gắn dấu sao" />}
        </span>
    );

    const location = (entry: DriveEntry) => (
        <Link href={folderHref(entry.folder_id)} className="flex items-center gap-2 text-gray-700 hover:underline">
            {entry.location ? <FolderFilled className="text-gray-500" /> : <HddOutlined className="text-gray-500" />}
            <span className="truncate">{entry.location ?? 'Drive của tôi'}</span>
        </Link>
    );

    return (
        <DriveLayout
            active="home"
            infoPanel={
                infoOpen ? (
                    <InfoPanel
                        item={selected ? toInfoItem(selected) : null}
                        currentUserId={me?.id}
                        requestedTab={requestedTab}
                        onClose={() => setInfoOpen(false)}
                        onManageAccess={selected ? () => setShareTarget(selected) : undefined}
                    />
                ) : undefined
            }
            search={{ value: query, onChange: setQuery, onSubmit: search }}
            mobileNav={
                <MobileNav
                    view="main"
                    onViewChange={(v) => router.visit(v === 'trash' ? '/my-drive?view=trash' : '/my-drive')}
                />
            }
        >
            <div className="mb-5 flex items-center justify-between gap-3">
                <Typography.Title level={3} style={{ fontWeight: 400, margin: 0 }}>
                    {searching ? `Kết quả tìm kiếm cho “${submitted}”` : 'Chào mừng bạn đến với LaraNAS'}
                </Typography.Title>
                <DetailsButton active={infoOpen} onClick={toggleInfo} />
            </div>
            {error && (
                <Alert className="mb-4" type="error" showIcon message={error} closable onClose={() => setError('')} />
            )}
            {notice && (
                <Alert
                    className="mb-4"
                    type="success"
                    showIcon
                    message={notice}
                    closable
                    onClose={() => setNotice('')}
                />
            )}
            {selected && (
                <SelectionBar
                    item={actionItem(selected)}
                    support={support}
                    run={run(selected)}
                    onClear={() => setSelectedKey(null)}
                />
            )}

            {loading ? (
                <Skeleton active paragraph={{ rows: 8 }} />
            ) : (
                <>
                    {(folders.length > 0 || !searching) && (
                        <CollapsibleSection title={searching ? 'Thư mục' : 'Thư mục đề xuất'}>
                            {folders.length === 0 ? (
                                <Empty
                                    image={Empty.PRESENTED_IMAGE_SIMPLE}
                                    description={<Link href="/my-drive">Mở Drive của tôi</Link>}
                                />
                            ) : (
                                <div className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(176px,1fr))]">
                                    {folders.map((folder) => (
                                        <div
                                            key={folder.id}
                                            role="button"
                                            tabIndex={0}
                                            aria-pressed={selectedKey === keyOf(folder)}
                                            onClick={() => setSelectedKey(keyOf(folder))}
                                            onDoubleClick={() => router.visit(folderHref(folder.id))}
                                            onContextMenu={(e) => openMenuAt(folder, e)}
                                            onKeyDown={(e) => {
                                                if (e.key === 'Enter') router.visit(folderHref(folder.id));
                                            }}
                                            className={`flex cursor-pointer items-center gap-3 rounded-xl px-3 py-2.5 ${
                                                selectedKey === keyOf(folder)
                                                    ? 'bg-[#c2e7ff]'
                                                    : 'bg-[#f0f4f9] hover:bg-[#e1e5ea]'
                                            }`}
                                        >
                                            <FolderFilled className="text-xl text-gray-600" />
                                            <div className="min-w-0 flex-1">
                                                <div className="truncate text-sm font-medium text-gray-800">
                                                    {folder.name}
                                                </div>
                                                <div className="truncate text-xs text-gray-500">
                                                    trong {folder.location ?? 'Drive của tôi'}
                                                </div>
                                            </div>
                                            {moreButton(folder)}
                                        </div>
                                    ))}
                                </div>
                            )}
                        </CollapsibleSection>
                    )}

                    <CollapsibleSection
                        title={searching ? 'Tệp' : 'Tệp đề xuất'}
                        extra={<ViewToggle view={layout} onChange={setLayout} />}
                    >
                        {files.length === 0 ? (
                            <Empty
                                image={Empty.PRESENTED_IMAGE_SIMPLE}
                                description={searching ? 'Không có tệp nào khớp' : 'Chưa có tệp nào'}
                            />
                        ) : layout === 'list' ? (
                            <Table<DriveEntry>
                                rowKey={(f) => `file:${f.id}`}
                                dataSource={files}
                                pagination={false}
                                size="middle"
                                onRow={(f) => ({
                                    onClick: () => setSelectedKey(keyOf(f)),
                                    onDoubleClick: () => void openFile(f),
                                    onContextMenu: (e) => openMenuAt(f, e),
                                    'aria-selected': selectedKey === keyOf(f),
                                })}
                                rowClassName={(f) =>
                                    `group cursor-pointer ${selectedKey === keyOf(f) ? '[&>td]:!bg-[#c2e7ff]' : ''}`
                                }
                                columns={[
                                    { title: 'Tên', key: 'name', render: (_, f) => fileName(f), ellipsis: true },
                                    {
                                        title: searching ? 'Sửa đổi' : 'Lý do tệp được đề xuất',
                                        key: 'reason',
                                        responsive: ['lg'],
                                        render: (_, f) => <span className="text-gray-600">{reason(f)}</span>,
                                    },
                                    {
                                        title: 'Chủ sở hữu',
                                        key: 'owner',
                                        responsive: ['md'],
                                        width: 200,
                                        render: (_, f) => owner(f),
                                    },
                                    {
                                        title: 'Vị trí',
                                        key: 'location',
                                        responsive: ['md'],
                                        width: 220,
                                        render: (_, f) => location(f),
                                    },
                                    {
                                        key: 'more',
                                        width: 56,
                                        align: 'right',
                                        render: (_, f) => (
                                            <span className="flex items-center justify-end gap-1">
                                                <span className="hidden group-hover:flex">
                                                    <HoverActions item={actionItem(f)} support={support} run={run(f)} />
                                                </span>
                                                {moreButton(f)}
                                            </span>
                                        ),
                                    },
                                ]}
                            />
                        ) : (
                            <ul
                                aria-label="Tệp"
                                className="grid gap-3 [grid-template-columns:repeat(auto-fill,minmax(168px,1fr))]"
                            >
                                {files.map((f) => {
                                    const thumb = f.type === 'image' ? thumbnailUrl(f as unknown as FileItem) : null;
                                    return (
                                        <li
                                            key={f.id}
                                            aria-selected={selectedKey === keyOf(f)}
                                            onClick={() => setSelectedKey(keyOf(f))}
                                            onDoubleClick={() => void openFile(f)}
                                            onContextMenu={(e) => openMenuAt(f, e)}
                                            className={`flex cursor-pointer flex-col rounded-xl ${
                                                selectedKey === keyOf(f)
                                                    ? 'bg-[#c2e7ff]'
                                                    : 'bg-[#f0f4f9] hover:bg-[#e1e5ea]'
                                            }`}
                                        >
                                            <div className="flex h-11 items-center gap-2 pl-3 pr-1">
                                                <FileTypeIcon name={f.name} type={f.type} size={16} />
                                                <span className="min-w-0 flex-1 truncate text-sm font-medium text-gray-800">
                                                    {f.name ?? '(không tên)'}
                                                </span>
                                                {moreButton(f)}
                                            </div>
                                            <div className="mx-2 flex h-32 items-center justify-center overflow-hidden rounded-lg bg-white">
                                                {thumb ? (
                                                    <img
                                                        src={thumb}
                                                        alt={f.name ?? ''}
                                                        loading="lazy"
                                                        className="h-full w-full object-cover"
                                                    />
                                                ) : (
                                                    <FileTypeIcon name={f.name} type={f.type} size={56} />
                                                )}
                                            </div>
                                            <div className="flex items-start gap-2 px-3 py-2">
                                                {avatar(f, 20)}
                                                <span className="line-clamp-2 text-xs text-gray-600">{reason(f)}</span>
                                            </div>
                                        </li>
                                    );
                                })}
                            </ul>
                        )}
                        {!searching && files.length > 0 && (
                            <div className="mt-4 flex gap-2">
                                {more && (
                                    <Button
                                        type={expanded ? 'default' : 'link'}
                                        shape={expanded ? 'round' : undefined}
                                        aria-expanded={expanded}
                                        onClick={() => setExpanded((v) => !v)}
                                    >
                                        {expanded ? 'Ẩn bớt' : 'Xem thêm'}
                                    </Button>
                                )}
                                <Link href="/shared-with-me">
                                    <Button type="link" icon={<TeamOutlined />}>
                                        Được chia sẻ với tôi
                                    </Button>
                                </Link>
                                <Link href="/my-drive">
                                    <Button type="link" icon={<FolderOpenOutlined />}>
                                        Drive của tôi
                                    </Button>
                                </Link>
                            </div>
                        )}
                    </CollapsibleSection>
                </>
            )}

            {selected && (
                <nav
                    aria-label="Vị trí mục đã chọn"
                    className="sticky bottom-0 mt-4 flex items-center gap-2 border-t border-gray-200 bg-white py-2 text-sm text-gray-700"
                >
                    <Link href="/my-drive" className="flex items-center gap-1 hover:underline">
                        <HddOutlined /> Drive của tôi
                    </Link>
                    {selected.location && (
                        <>
                            <RightOutlined className="text-xs text-gray-400" />
                            <Link
                                href={folderHref(parentOf(selected))}
                                className="flex items-center gap-1 hover:underline"
                            >
                                <FolderFilled className="text-gray-500" /> {selected.location}
                            </Link>
                        </>
                    )}
                    <RightOutlined className="text-xs text-gray-400" />
                    <span className="flex min-w-0 items-center gap-1">
                        {isFileEntry(selected) ? (
                            <FileTypeIcon name={selected.name} type={selected.type} size={14} />
                        ) : (
                            <FolderFilled className="text-gray-500" />
                        )}
                        <span className="truncate">{selected.name}</span>
                    </span>
                </nav>
            )}

            <ContextMenuAt
                at={menuAt}
                item={menuEntry ? actionItem(menuEntry) : null}
                support={support}
                run={(action) => {
                    if (menuEntry) runAction(menuEntry, action);
                }}
                onClose={() => setMenuAt(null)}
            />

            <Modal
                title="Đổi tên"
                open={renameTarget !== null}
                okText="OK"
                cancelText="Hủy"
                onOk={() => void submitRename()}
                onCancel={() => setRenameTarget(null)}
                okButtonProps={{ disabled: renameValue.trim() === '' }}
                destroyOnHidden
            >
                <Input
                    autoFocus
                    aria-label="Tên mới"
                    value={renameValue}
                    onChange={(e) => setRenameValue(e.target.value)}
                    onPressEnter={() => void submitRename()}
                />
            </Modal>

            <Modal
                title={`Di chuyển "${moveTarget?.name ?? ''}"`}
                open={moveTarget !== null}
                okText="Di chuyển"
                cancelText="Hủy"
                onOk={() => void submitMove()}
                onCancel={() => setMoveTarget(null)}
                okButtonProps={{ disabled: !moveDestination }}
                destroyOnHidden
            >
                <p className="mb-2 text-sm text-gray-600">Chọn thư mục đích:</p>
                <div className="max-h-72 overflow-y-auto rounded border border-gray-200 py-1">
                    <FolderTree currentFolderId={moveDestination} onOpen={setMoveDestination} />
                </div>
            </Modal>

            <Modal
                title="Chuyển vào thùng rác?"
                open={trashTarget !== null}
                okText="Chuyển vào thùng rác"
                okButtonProps={{ danger: true }}
                cancelText="Hủy"
                onOk={() => void submitTrash()}
                onCancel={() => setTrashTarget(null)}
            >
                “{trashTarget?.name}” sẽ được chuyển vào thùng rác. Bạn có thể khôi phục trong Thùng rác.
            </Modal>

            {shareTarget && (
                <ShareDialog
                    item={shareTarget as unknown as Item}
                    onClose={() => setShareTarget(null)}
                    onChanged={() => undefined}
                />
            )}
        </DriveLayout>
    );
}
