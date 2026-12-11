import {
    DownOutlined,
    FolderFilled,
    FolderOpenOutlined,
    HddOutlined,
    MoreOutlined,
    RightOutlined,
    StarFilled,
    StarOutlined,
    TeamOutlined,
} from '@ant-design/icons';
import { Link, router, usePage } from '@inertiajs/react';
import { Alert, Button, Dropdown, Empty, Skeleton, Table, Typography } from 'antd';
import type { MenuProps } from 'antd';
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import DriveLayout from '../components/drive/DriveLayout';
import InfoPanel, { toInfoItem, useInfoPanel } from '../components/drive/InfoPanel';
import ViewToggle, { DetailsButton, viewShortcut } from '../components/drive/ViewToggle';
import { useThumbnails } from '../lib/browser/thumbnails';
import { FileTypeIcon, shortDate } from '../components/drive/fileIcon';
import MobileNav from '../components/MobileNav';
import { apiPost } from '../lib/api';
import type { ItemKey } from '../lib/browser/selection';
import { setStar } from '../lib/browser/starShare';
import type { FileItem, SharedProps } from '../types/models';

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

/** Splits recent items into suggested folders and files, most recently updated first. */
export function suggestions(items: DriveEntry[]): { folders: DriveEntry[]; files: DriveEntry[] } {
    return {
        folders: items.filter((i) => !isFileEntry(i)).slice(0, SUGGESTED_FOLDERS),
        files: items.filter(isFileEntry).slice(0, SUGGESTED_FILES),
    };
}

function listOf(value: unknown): DriveEntry[] {
    if (Array.isArray(value)) return value as DriveEntry[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: DriveEntry[] }).data;
    }
    return [];
}

function readQuery(): string {
    if (typeof window === 'undefined') return '';
    return new URLSearchParams(window.location.search).get('q')?.trim() ?? '';
}

function folderHref(id: number | null | undefined): string {
    return id ? `/my-drive?folder=${id}` : '/my-drive';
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
    const { auth } = usePage<SharedProps>().props;
    const me = auth.user;
    const [query, setQuery] = useState(readQuery);
    const [submitted, setSubmitted] = useState(readQuery);
    const [items, setItems] = useState<DriveEntry[]>([]);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [layout, setLayout] = useState<'list' | 'grid'>('list');
    const [selectedKey, setSelectedKey] = useState<string | null>(null);
    const [infoOpen, setInfoOpen, toggleInfo] = useInfoPanel();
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
    const { folders, files } = useMemo(
        () =>
            searching
                ? { folders: items.filter((i) => !isFileEntry(i)), files: items.filter(isFileEntry) }
                : suggestions(items),
        [items, searching],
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
        if (res.ok) setItems((all) => all.map((i) => (i === entry ? { ...i, starred: !entry.starred } : i)));
        else setError('Không cập nhật được dấu sao.');
    }

    function entryMenu(entry: DriveEntry): MenuProps['items'] {
        const file = isFileEntry(entry);
        return [
            file
                ? { key: 'open', label: 'Mở', onClick: () => void openFile(entry) }
                : { key: 'open', label: 'Mở thư mục', onClick: () => router.visit(folderHref(entry.id)) },
            ...(file
                ? [
                      {
                          key: 'location',
                          label: 'Mở vị trí tệp',
                          onClick: () => router.visit(folderHref(entry.folder_id)),
                      },
                  ]
                : []),
            {
                key: 'star',
                icon: entry.starred ? <StarFilled /> : <StarOutlined />,
                label: entry.starred ? 'Bỏ gắn dấu sao' : 'Gắn dấu sao',
                onClick: () => void toggleStar(entry),
            },
        ];
    }

    function moreButton(entry: DriveEntry) {
        return (
            <Dropdown menu={{ items: entryMenu(entry) }} trigger={['click']} placement="bottomRight">
                <Button
                    type="text"
                    shape="circle"
                    icon={<MoreOutlined />}
                    aria-label={`Thao tác với ${entry.name ?? ''}`}
                    onClick={(e) => e.stopPropagation()}
                />
            </Dropdown>
        );
    }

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
                        onClose={() => setInfoOpen(false)}
                        onManageAccess={
                            selected
                                ? () =>
                                      router.visit(folderHref(isFileEntry(selected) ? selected.folder_id : selected.id))
                                : undefined
                        }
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
                                    'aria-selected': selectedKey === keyOf(f),
                                })}
                                rowClassName={(f) =>
                                    `cursor-pointer ${selectedKey === keyOf(f) ? '[&>td]:!bg-[#c2e7ff]' : ''}`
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
                                    { key: 'more', width: 56, render: (_, f) => moreButton(f) },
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
                                <Link href="/recent">
                                    <Button type="link">Xem thêm</Button>
                                </Link>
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
        </DriveLayout>
    );
}
