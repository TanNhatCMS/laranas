import {
    AppstoreOutlined,
    CloudOutlined,
    DashboardOutlined,
    DownOutlined,
    FolderOpenOutlined,
    LogoutOutlined,
    SettingOutlined,
    TeamOutlined,
    UserOutlined,
} from '@ant-design/icons';
import { Link, router, usePage } from '@inertiajs/react';
import { Avatar, Dropdown, Menu, Space, Tag, Typography } from 'antd';
import type { MenuProps } from 'antd';
import type { ReactNode } from 'react';
import { apiPost } from '../lib/api';
import type { GlobalRole, SharedProps } from '../types/models';
import { canSee } from './MobileNav';
import StorageMeter from './StorageMeter';

export interface NavLink {
    href: string;
    label: string;
    /** Quyền hệ thống mở mục này cho người chưa đủ `minRole` của nhóm. */
    permission?: string;
}

export interface NavGroup {
    key: string;
    label: string;
    icon: ReactNode;
    minRole: GlobalRole;
    /** A group with one link and no `children` renders as a plain top-level item. */
    href?: string;
    children?: NavLink[];
}

/** Header navigation, grouped by purpose. Groups above the user's role are hidden; the server still enforces access. */
export const NAV_GROUPS: NavGroup[] = [
    { key: 'dashboard', label: 'Tổng quan', icon: <DashboardOutlined />, minRole: 'member', href: '/dashboard' },
    {
        key: 'files',
        label: 'Tệp',
        icon: <FolderOpenOutlined />,
        minRole: 'member',
        children: [
            { href: '/', label: 'Trang chủ' },
            { href: '/my-drive', label: 'Drive của tôi' },
            { href: '/starred', label: 'Gắn sao' },
            { href: '/recent', label: 'Gần đây' },
            { href: '/shared-with-me', label: 'Được chia sẻ' },
        ],
    },
    {
        key: 'personal',
        label: 'Cá nhân',
        icon: <UserOutlined />,
        minRole: 'member',
        children: [
            { href: '/share-links', label: 'Liên kết chia sẻ' },
            { href: '/security/logins', label: 'Đăng nhập của tôi' },
        ],
    },
    {
        key: 'manager',
        label: 'Quản lý',
        icon: <TeamOutlined />,
        minRole: 'manager',
        children: [
            { href: '/manager/dashboard', label: 'Bảng điều khiển nhóm' },
            { href: '/manager/team', label: 'Nhóm của tôi' },
            { href: '/manager/share-links', label: 'Liên kết chia sẻ' },
            { href: '/manager/login-attempts', label: 'Lượt đăng nhập (nhóm)' },
        ],
    },
    {
        key: 'admin',
        label: 'Quản trị',
        icon: <SettingOutlined />,
        minRole: 'admin',
        children: [
            { href: '/admin/dashboard', label: 'Quản trị hệ thống' },
            { href: '/admin/users', label: 'Người dùng', permission: 'users.view' },
            { href: '/admin/roles', label: 'Vai trò' },
            { href: '/admin/permissions', label: 'Quyền hạn' },
            { href: '/admin/shared-drives', label: 'Drive dùng chung', permission: 'drives.view' },
            { href: '/admin/disks', label: 'Ổ đĩa', permission: 'disks.view' },
            { href: '/admin/audit-log', label: 'Nhật ký kiểm toán', permission: 'audit.view' },
            { href: '/admin/login-attempts', label: 'Lượt đăng nhập', permission: 'logins.view' },
            { href: '/admin/maintenance', label: 'Bảo trì dữ liệu', permission: 'maintenance.view' },
            { href: '/admin/redirect-rules', label: 'Quy tắc chuyển hướng', permission: 'redirects.view' },
            { href: '/admin/health', label: 'Sức khỏe hệ thống', permission: 'health.view' },
        ],
    },
];

export function navGroups(role: GlobalRole, permissions: string[] = []): NavGroup[] {
    return NAV_GROUPS.flatMap((group) => {
        if (canSee(role, group.minRole)) return [group];
        const children = (group.children ?? []).filter((l) => l.permission && permissions.includes(l.permission));
        return children.length > 0 ? [{ ...group, children }] : [];
    });
}

/** Every href the header offers to `role` with `permissions`, in menu order. */
export function navHrefs(role: GlobalRole, permissions: string[] = []): string[] {
    return navGroups(role, permissions).flatMap((group) =>
        group.href ? [group.href] : (group.children ?? []).map((l) => l.href),
    );
}

const ROLE_TAG: Record<GlobalRole, { text: string; color: string }> = {
    admin: { text: 'Quản trị viên', color: 'red' },
    manager: { text: 'Quản lý', color: 'gold' },
    member: { text: 'Thành viên', color: 'blue' },
};

function menuItems(role: GlobalRole, permissions?: string[]): MenuProps['items'] {
    return navGroups(role, permissions).map((group) =>
        group.href
            ? { key: group.href, icon: group.icon, label: <Link href={group.href}>{group.label}</Link> }
            : {
                  key: group.key,
                  icon: group.icon,
                  label: group.label,
                  children: (group.children ?? []).map((link) => ({
                      key: link.href,
                      label: <Link href={link.href}>{link.label}</Link>,
                  })),
              },
    );
}

/** The menu key matching the current URL: the longest href that prefixes the path (`/` only matches itself). */
export function selectedKey(role: GlobalRole, url: string | undefined, permissions?: string[]): string[] {
    const path = (url ?? '').split('?')[0] || '/';
    const match = navHrefs(role, permissions)
        .filter((href) => (href === '/' ? path === '/' : path === href || path.startsWith(`${href}/`)))
        .sort((a, b) => b.length - a.length)[0];
    if (match) return [match];
    return path.endsWith('/dashboard') ? ['/dashboard'] : [];
}

/** Account button (avatar, username, role) with the sign-out menu. Shared by TopMenu and DriveLayout. */
export function AccountMenu({ compact = false, pill = false }: { compact?: boolean; pill?: boolean }) {
    const { props } = usePage<SharedProps>();
    const user = props.auth.user;
    const role = props.auth.role ?? 'member';
    if (!user) return null;

    async function logout() {
        await apiPost('/api/v1/auth/logout').catch(() => undefined);
        router.visit('/login');
    }

    const userMenu: MenuProps['items'] = [
        {
            key: 'who',
            disabled: true,
            label: (
                <Space direction="vertical" size={0}>
                    <Typography.Text strong>{user.name}</Typography.Text>
                    <Typography.Text type="secondary">@{user.username}</Typography.Text>
                    <Tag color={ROLE_TAG[role].color} style={{ margin: '4px 0 0' }}>
                        {ROLE_TAG[role].text}
                    </Tag>
                </Space>
            ),
        },
        { type: 'divider' },
        { key: 'dashboard', icon: <AppstoreOutlined />, label: <Link href="/dashboard">Tổng quan của tôi</Link> },
        { key: 'logout', icon: <LogoutOutlined />, danger: true, label: 'Thoát', onClick: () => void logout() },
    ];

    return (
        <Dropdown menu={{ items: userMenu }} trigger={['click']} placement="bottomRight">
            {pill ? (
                <button type="button" aria-label="Tài khoản" className="account-pill">
                    <span className="avatar" aria-hidden="true">
                        {user.name.charAt(0).toUpperCase()}
                    </span>
                    <span className="account-copy">
                        <small>{ROLE_TAG[role].text}</small>
                        <strong>{user.username}</strong>
                    </span>
                    <DownOutlined aria-hidden="true" />
                </button>
            ) : (
                <button
                    type="button"
                    aria-label="Tài khoản"
                    className="flex shrink-0 items-center gap-2 rounded-full px-2 py-1 hover:bg-gray-100"
                >
                    <Avatar size={compact ? 32 : 'small'} style={{ backgroundColor: '#2563eb' }}>
                        {user.name.charAt(0).toUpperCase()}
                    </Avatar>
                    {!compact && (
                        <>
                            <span className="hidden text-sm font-medium text-gray-700 md:inline">{user.username}</span>
                            <Tag color={ROLE_TAG[role].color} className="hidden md:inline-block" style={{ margin: 0 }}>
                                {ROLE_TAG[role].text}
                            </Tag>
                            <DownOutlined className="text-xs text-gray-400" />
                        </>
                    )}
                </button>
            )}
        </Dropdown>
    );
}

export default function TopMenu() {
    const { props, url } = usePage<SharedProps>();
    const user = props.auth.user;
    const role = props.auth.role ?? 'member';

    return (
        <header className="fixed left-0 top-0 z-50 h-16 w-full border-b border-gray-200 bg-white">
            <div className="mx-auto flex h-full max-w-7xl items-center gap-4 px-4">
                <Link href="/" className="flex shrink-0 items-center gap-2 text-lg font-semibold text-gray-900">
                    <CloudOutlined className="text-blue-600" />
                    <span className="hidden sm:inline">LaraNAS</span>
                </Link>
                {user ? (
                    <>
                        <nav aria-label="Điều hướng" className="min-w-0 flex-1">
                            <Menu
                                mode="horizontal"
                                items={menuItems(role, props.auth.permissions)}
                                selectedKeys={selectedKey(role, url, props.auth.permissions)}
                                style={{ borderBottom: 'none', lineHeight: '62px' }}
                            />
                        </nav>
                        <div className="hidden lg:block">
                            <StorageMeter />
                        </div>
                        <AccountMenu />
                    </>
                ) : (
                    <Link
                        href="/login"
                        className="ml-auto rounded-md bg-green-600 px-4 py-2 text-sm font-medium text-white hover:bg-green-700"
                    >
                        Đăng nhập
                    </Link>
                )}
            </div>
        </header>
    );
}
