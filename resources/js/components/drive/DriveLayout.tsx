import {
    AppstoreOutlined,
    CaretDownOutlined,
    CaretRightOutlined,
    ClockCircleOutlined,
    CloudOutlined,
    DeleteOutlined,
    FolderAddOutlined,
    FolderOutlined,
    HomeOutlined,
    LinkOutlined,
    PlusOutlined,
    SearchOutlined,
    StarOutlined,
    TeamOutlined,
    UploadOutlined,
} from '@ant-design/icons';
import { Link, router, usePage } from '@inertiajs/react';
import { Button, Dropdown, Input, Progress, Typography } from 'antd';
import type { MenuProps } from 'antd';
import { useEffect, useState, type ReactNode } from 'react';
import { apiPost, convertBytes } from '../../lib/api';
import type { SharedProps } from '../../types/models';
import { AccountMenu, navGroups } from '../TopMenu';
import FolderTree from './FolderTree';

export type DriveNavKey = 'home' | 'my-drive' | 'shared' | 'recent' | 'starred' | 'trash';

interface NavEntry {
    key: DriveNavKey;
    label: string;
    href: string;
    icon: ReactNode;
}

/** Sidebar entries, in blocks separated by a gap (like the Drive sidebar). */
export const DRIVE_NAV: NavEntry[][] = [
    [
        { key: 'home', label: 'Trang chủ', href: '/', icon: <HomeOutlined /> },
        { key: 'my-drive', label: 'Drive của tôi', href: '/my-drive', icon: <FolderOutlined /> },
    ],
    [
        { key: 'shared', label: 'Được chia sẻ với tôi', href: '/shared-with-me', icon: <TeamOutlined /> },
        { key: 'recent', label: 'Gần đây', href: '/recent', icon: <ClockCircleOutlined /> },
        { key: 'starred', label: 'Có gắn dấu sao', href: '/starred', icon: <StarOutlined /> },
    ],
    [{ key: 'trash', label: 'Thùng rác', href: '/my-drive?view=trash', icon: <DeleteOutlined /> }],
];

export type NewAction = 'folder' | 'upload' | 'link';

interface SearchBinding {
    value: string;
    onChange: (value: string) => void;
    onSubmit: (value: string) => void;
    placeholder?: string;
}

interface DriveLayoutProps {
    active: DriveNavKey;
    children: ReactNode;
    /**
     * Handles "Mới" on pages that can create in place. Without it, the menu opens Drive của tôi with
     * `?new=<action>`, where the browser shows the matching form.
     */
    onNew?: (action: NewAction) => void;
    /** In-page trash (Drive của tôi). Without it, the Thùng rác entry opens `/my-drive?view=trash`. */
    onTrash?: () => void;
    /** Search box binding. Without it, submitting searches from the home page (`/?q=`). */
    search?: SearchBinding;
    /** Extra sidebar content under the main entries (folder tree, shortcuts). */
    sidebarExtra?: ReactNode;
    /** Bottom navigation for small screens. */
    mobileNav?: ReactNode;
    /** Folder open in Drive của tôi, highlighted in the sidebar tree. */
    currentFolderId?: number | null;
    /** Opens a folder from the sidebar tree in place. Without it, the tree visits `/my-drive?folder=<id>`. */
    onOpenFolder?: (id: number) => void;
    /** Details panel shown as a column right of the content (InfoPanel), when open. */
    infoPanel?: ReactNode;
}

interface Usage {
    used_bytes: number;
    quota_bytes: number;
}

function useStorageUsage(): Usage | null {
    const [usage, setUsage] = useState<Usage | null>(null);
    useEffect(() => {
        let alive = true;
        apiPost<Usage>('/api/v1/storage/usage')
            .then((res) => {
                if (alive && res.success && res.data) setUsage(res.data);
            })
            .catch(() => undefined);
        return () => {
            alive = false;
        };
    }, []);
    return usage;
}

function StorageBlock() {
    const usage = useStorageUsage();
    if (!usage) return null;
    const percent = usage.quota_bytes > 0 ? Math.min(100, (usage.used_bytes / usage.quota_bytes) * 100) : 0;
    return (
        <div className="px-4 pt-2" aria-label="Bộ nhớ">
            <Progress
                percent={Math.round(percent * 10) / 10}
                showInfo={false}
                size="small"
                status={percent >= 90 ? 'exception' : 'normal'}
            />
            <Typography.Text type="secondary" style={{ fontSize: 13 }}>
                Đã sử dụng {convertBytes(usage.used_bytes)} trong tổng số {convertBytes(usage.quota_bytes)}
            </Typography.Text>
        </div>
    );
}

function NewButton({ onNew }: { onNew?: (action: NewAction) => void }) {
    const run = (action: NewAction) => (onNew ? onNew(action) : router.visit(`/my-drive?new=${action}`));
    const items: MenuProps['items'] = [
        { key: 'folder', icon: <FolderAddOutlined />, label: 'Thư mục mới', onClick: () => run('folder') },
        { type: 'divider' },
        { key: 'upload', icon: <UploadOutlined />, label: 'Tải tệp lên', onClick: () => run('upload') },
        { key: 'link', icon: <LinkOutlined />, label: 'Thêm liên kết', onClick: () => run('link') },
    ];
    return (
        <Dropdown menu={{ items }} trigger={['click']} placement="bottomLeft">
            <Button
                size="large"
                icon={<PlusOutlined />}
                className="!h-14 !rounded-2xl !px-5 !shadow-md"
                style={{ border: 'none' }}
            >
                Mới
            </Button>
        </Dropdown>
    );
}

function Sidebar({
    active,
    onNew,
    onTrash,
    extra,
    currentFolderId,
    onOpenFolder,
}: Pick<DriveLayoutProps, 'active' | 'onNew' | 'onTrash' | 'currentFolderId' | 'onOpenFolder'> & {
    extra?: ReactNode;
}) {
    const [treeOpen, setTreeOpen] = useState(active === 'my-drive');
    return (
        <aside className="hidden w-64 shrink-0 flex-col gap-1 overflow-y-auto pb-6 pr-3 md:flex" aria-label="Thanh bên">
            <div className="mb-3 pl-1">
                <NewButton onNew={onNew} />
            </div>
            <nav aria-label="Drive">
                {DRIVE_NAV.map((block, index) => (
                    <ul key={index} className="mb-3 space-y-0.5">
                        {block.map((entry) => {
                            const selected = entry.key === active && !(entry.key === 'my-drive' && currentFolderId);
                            const cls = `flex h-8 w-full items-center gap-4 rounded-full px-4 text-left text-sm ${
                                selected ? 'bg-blue-100 font-semibold text-blue-900' : 'text-gray-700 hover:bg-gray-200'
                            }`;
                            return (
                                <li key={entry.key}>
                                    {entry.key === 'trash' && onTrash ? (
                                        <button
                                            type="button"
                                            onClick={onTrash}
                                            className={cls}
                                            aria-current={selected ? 'page' : undefined}
                                        >
                                            {entry.icon}
                                            {entry.label}
                                        </button>
                                    ) : (
                                        <div className="relative">
                                            {entry.key === 'my-drive' && (
                                                <button
                                                    type="button"
                                                    onClick={() => setTreeOpen((v) => !v)}
                                                    aria-label={
                                                        treeOpen ? 'Thu gọn cây thư mục' : 'Mở rộng cây thư mục'
                                                    }
                                                    aria-expanded={treeOpen}
                                                    className="absolute left-0 top-1 z-10 flex h-6 w-4 items-center justify-center text-[10px] text-gray-500"
                                                >
                                                    {treeOpen ? <CaretDownOutlined /> : <CaretRightOutlined />}
                                                </button>
                                            )}
                                            <Link
                                                href={entry.href}
                                                className={cls}
                                                aria-current={selected ? 'page' : undefined}
                                            >
                                                {entry.icon}
                                                {entry.label}
                                            </Link>
                                        </div>
                                    )}
                                    {entry.key === 'my-drive' && treeOpen && (
                                        <FolderTree currentFolderId={currentFolderId} onOpen={onOpenFolder} />
                                    )}
                                </li>
                            );
                        })}
                    </ul>
                ))}
            </nav>
            <StorageBlock />
            {extra && <div className="mt-4 border-t border-gray-200 pt-3">{extra}</div>}
        </aside>
    );
}

/** Management pages (dashboards, admin) the user's role may open, behind the apps button. */
function AppsMenu() {
    const { role, permissions } = usePage<SharedProps>().props.auth;
    const items: MenuProps['items'] = navGroups(role ?? 'member', permissions)
        .filter((group) => !['files'].includes(group.key))
        .map((group) =>
            group.href
                ? { key: group.href, icon: group.icon, label: <Link href={group.href}>{group.label}</Link> }
                : {
                      key: group.key,
                      type: 'group' as const,
                      label: group.label,
                      children: (group.children ?? []).map((link) => ({
                          key: link.href,
                          label: <Link href={link.href}>{link.label}</Link>,
                      })),
                  },
        );
    return (
        <Dropdown menu={{ items }} trigger={['click']} placement="bottomRight">
            <Button
                type="text"
                shape="circle"
                size="large"
                icon={<AppstoreOutlined />}
                aria-label="Ứng dụng quản lý"
                title="Ứng dụng quản lý"
            />
        </Dropdown>
    );
}

function SearchBox({ search }: { search?: SearchBinding }) {
    const [local, setLocal] = useState('');
    const value = search ? search.value : local;
    return (
        <form
            role="search"
            className="min-w-0 max-w-3xl flex-1"
            onSubmit={(event) => {
                event.preventDefault();
                if (search) search.onSubmit(value);
                else router.visit(`/?q=${encodeURIComponent(value.trim())}`);
            }}
        >
            <Input
                size="large"
                allowClear
                value={value}
                onChange={(event) => (search ? search.onChange(event.target.value) : setLocal(event.target.value))}
                prefix={<SearchOutlined className="mr-2 text-gray-500" />}
                placeholder={search?.placeholder ?? 'Tìm trong LaraNAS'}
                aria-label="Tìm kiếm"
                variant="filled"
                className="!rounded-full"
            />
        </form>
    );
}

/** Drive-style shell: brand + search on top, "Mới" and the file sections on the left, content in a white panel. */
export default function DriveLayout({
    active,
    children,
    onNew,
    onTrash,
    search,
    sidebarExtra,
    mobileNav,
    currentFolderId,
    onOpenFolder,
    infoPanel,
}: DriveLayoutProps) {
    return (
        <div className="flex h-screen flex-col bg-[#f8fafd] pb-16 md:pb-0">
            <header className="flex h-16 shrink-0 items-center gap-4 px-4">
                <Link href="/" className="flex w-60 shrink-0 items-center gap-2 pl-2 text-[22px] text-gray-800">
                    <CloudOutlined className="text-blue-600" />
                    <span>LaraNAS</span>
                </Link>
                <SearchBox search={search} />
                <div className="ml-auto flex items-center gap-1">
                    <AppsMenu />
                    <AccountMenu compact />
                </div>
            </header>
            <div className="flex min-h-0 flex-1 px-2 md:pr-4">
                <Sidebar
                    active={active}
                    onNew={onNew}
                    onTrash={onTrash}
                    extra={sidebarExtra}
                    currentFolderId={currentFolderId}
                    onOpenFolder={onOpenFolder}
                />
                <main className="min-w-0 flex-1 overflow-y-auto rounded-2xl bg-white p-4 md:mb-4 md:p-6">
                    {children}
                </main>
                {infoPanel && (
                    <div className="fixed inset-0 z-40 bg-white md:static md:z-auto md:mb-4 md:ml-4 md:w-[340px] md:shrink-0 md:bg-transparent">
                        {infoPanel}
                    </div>
                )}
            </div>
            {mobileNav}
        </div>
    );
}
