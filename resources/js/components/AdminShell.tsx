import {
    CloudOutlined,
    MoonOutlined,
    SunOutlined,
    AppstoreOutlined,
    TeamOutlined,
    DatabaseOutlined,
    HddOutlined,
    AuditOutlined,
    SafetyOutlined,
    ToolOutlined,
    SwapOutlined,
    HeartOutlined,
    DashboardOutlined,
    ArrowLeftOutlined,
    MenuOutlined,
    IdcardOutlined,
    KeyOutlined,
} from '@ant-design/icons';
import { Head, Link, usePage } from '@inertiajs/react';
import { Breadcrumb, Button, ConfigProvider, Drawer, Layout, Menu, Space, Typography, theme } from 'antd';
import { useState, type ReactNode } from 'react';
import { useTheme } from '../lib/useTheme';
import type { SharedProps } from '../types/models';
import { AccountMenu, navGroups, selectedKey } from './TopMenu';

const ADMIN_ICONS: Record<string, ReactNode> = {
    '/admin/dashboard': <DashboardOutlined />,
    '/admin/users': <TeamOutlined />,
    '/admin/roles': <IdcardOutlined />,
    '/admin/permissions': <KeyOutlined />,
    '/admin/shared-drives': <DatabaseOutlined />,
    '/admin/disks': <HddOutlined />,
    '/admin/audit-log': <AuditOutlined />,
    '/admin/login-attempts': <SafetyOutlined />,
    '/admin/maintenance': <ToolOutlined />,
    '/admin/redirect-rules': <SwapOutlined />,
    '/admin/health': <HeartOutlined />,
};

export default function AdminShell({
    title,
    description,
    actions,
    children,
}: {
    title: string;
    description?: ReactNode;
    actions?: ReactNode;
    children: ReactNode;
}) {
    const { props, url } = usePage<SharedProps>();
    const role = props.auth.role ?? 'member';
    const permissions = props.auth.permissions;
    const groups = navGroups(role, permissions);
    const current = selectedKey(role, url, permissions)[0];
    // Người chỉ có vài quyền hệ thống vào khu quản trị ở mục đầu tiên họ được mở.
    const adminHome = groups.find((group) => group.key === 'admin')?.children?.[0]?.href;
    const section =
        groups.find((g) => g.href === current || g.children?.some((l) => l.href === current)) ??
        groups.find((g) => g.key === 'admin');
    const [dark, toggleTheme] = useTheme();
    const [menuOpen, setMenuOpen] = useState(false);

    const path = url.split('?')[0];
    const isAdminArea = adminHome !== undefined && path.startsWith('/admin/');
    const isManagerArea = role !== 'member' && path.startsWith('/manager/');
    const isMemberArea = path === '/member/dashboard' || path === '/share-links' || path === '/security/logins';

    if (isAdminArea || isManagerArea || isMemberArea) {
        const areaName = isAdminArea ? 'Quản trị' : isManagerArea ? 'Quản lý' : 'Cá nhân';
        const icons = isManagerArea
            ? [<DashboardOutlined />, <TeamOutlined />, <AppstoreOutlined />, <SafetyOutlined />]
            : [<DashboardOutlined />, <AppstoreOutlined />, <SafetyOutlined />];
        const area = groups.find((group) => group.key === (isAdminArea ? 'admin' : 'manager'));
        const links = isMemberArea
            ? [
                  { href: '/member/dashboard', label: 'Không gian của tôi' },
                  ...(groups.find((group) => group.key === 'personal')?.children ?? []),
              ]
            : (area?.children ?? []);
        const active = isMemberArea && path === '/member/dashboard' ? path : current;
        const menu = (
            <nav aria-label={areaName}>
                <Menu
                    mode="inline"
                    selectedKeys={active ? [active] : []}
                    items={links.map((link, index) => ({
                        key: link.href,
                        icon: (
                            <span aria-hidden="true">
                                {ADMIN_ICONS[link.href] ?? icons[index] ?? <AppstoreOutlined />}
                            </span>
                        ),
                        label: (
                            <Link
                                href={link.href}
                                onClick={() => setMenuOpen(false)}
                                aria-current={link.href === active ? 'page' : undefined}
                            >
                                {link.label}
                            </Link>
                        ),
                    }))}
                />
            </nav>
        );
        return (
            <ConfigProvider
                theme={{
                    algorithm: dark ? theme.darkAlgorithm : theme.defaultAlgorithm,
                    token: { colorPrimary: '#2563eb', borderRadius: 8 },
                }}
            >
                <Layout className="soft-ui admin-workspace antd-admin">
                    <Head title={title} />
                    <Layout.Sider className="admin-sidebar" width={240} theme={dark ? 'dark' : 'light'}>
                        <Link
                            href={
                                isAdminArea
                                    ? (adminHome ?? '/')
                                    : isManagerArea
                                      ? '/manager/dashboard'
                                      : '/member/dashboard'
                            }
                            className="admin-brand"
                        >
                            <span className="admin-brand-icon">
                                <CloudOutlined />
                            </span>
                            <span>
                                <strong>LaraNAS</strong>
                                <small>{areaName}</small>
                            </span>
                        </Link>
                        {menu}
                    </Layout.Sider>
                    <Layout className="admin-content">
                        <Layout.Header className="admin-topbar">
                            <Space>
                                <Button
                                    className="admin-menu-trigger"
                                    icon={<MenuOutlined />}
                                    aria-label={`Mở menu ${areaName.toLowerCase()}`}
                                    onClick={() => setMenuOpen(true)}
                                />
                                <Breadcrumb items={[{ title: 'LaraNAS' }, { title: areaName }, { title }]} />
                            </Space>
                            <Space>
                                {((isAdminArea && role !== 'member') || (isMemberArea && role === 'manager')) && (
                                    <Link href="/manager/dashboard">
                                        <Button>Quản lý</Button>
                                    </Link>
                                )}
                                {!isAdminArea && adminHome && (
                                    <Link href={adminHome}>
                                        <Button>Quản trị</Button>
                                    </Link>
                                )}
                                <Link href="/">
                                    <Button icon={<ArrowLeftOutlined />}>Drive</Button>
                                </Link>
                                <Button
                                    icon={dark ? <SunOutlined /> : <MoonOutlined />}
                                    aria-label={dark ? 'Giao diện sáng' : 'Giao diện tối'}
                                    onClick={toggleTheme}
                                />
                                <AccountMenu />
                            </Space>
                        </Layout.Header>
                        <Drawer
                            title={`${areaName} LaraNAS`}
                            placement="left"
                            open={menuOpen}
                            onClose={() => setMenuOpen(false)}
                            styles={{ body: { padding: 0 } }}
                        >
                            {menu}
                        </Drawer>
                        <Layout.Content className="admin-main">
                            <header className="admin-page-head">
                                <div>
                                    <Typography.Title level={2}>{title}</Typography.Title>
                                    {description && <Typography.Text type="secondary">{description}</Typography.Text>}
                                </div>
                                {actions && <div className="head-actions">{actions}</div>}
                            </header>
                            {children}
                        </Layout.Content>
                    </Layout>
                </Layout>
            </ConfigProvider>
        );
    }

    return (
        <div className="soft-ui shell">
            <Head title={title} />
            <nav aria-label="Điều hướng" className="dock">
                <Link href="/" aria-label="LaraNAS" title="LaraNAS" className="dock-logo">
                    <CloudOutlined />
                </Link>
                <div className="dock-items">
                    {groups.map((group) => (
                        <Link
                            key={group.key}
                            href={group.href ?? group.children?.[0]?.href ?? '/'}
                            aria-label={group.label}
                            title={group.label}
                            aria-current={group === section ? 'page' : undefined}
                            className="nav-button"
                        >
                            {group.icon}
                        </Link>
                    ))}
                </div>
                <button
                    type="button"
                    onClick={toggleTheme}
                    aria-pressed={dark}
                    aria-label="Giao diện tối"
                    title={dark ? 'Chuyển sang giao diện sáng' : 'Chuyển sang giao diện tối'}
                    className="nav-button"
                >
                    {dark ? <MoonOutlined /> : <SunOutlined />}
                </button>
            </nav>

            <div className="panel">
                <div className="topbar">
                    <p className="panel-title">
                        {section?.icon}
                        {section?.label}
                    </p>
                    <AccountMenu pill />
                </div>
                <div className="layout">
                    {section?.children && (
                        <nav aria-label={section.label} className="rail">
                            <p className="eyebrow">{section.label}</p>
                            {section.children.map((link) => (
                                <Link
                                    key={link.href}
                                    href={link.href}
                                    aria-current={link.href === current ? 'page' : undefined}
                                >
                                    {link.label}
                                </Link>
                            ))}
                        </nav>
                    )}
                    <main>
                        <header className="page-head">
                            <div>
                                <h1>{title}</h1>
                                {description && <p>{description}</p>}
                            </div>
                            {actions && <div className="head-actions">{actions}</div>}
                        </header>
                        {children}
                    </main>
                </div>
            </div>
        </div>
    );
}
