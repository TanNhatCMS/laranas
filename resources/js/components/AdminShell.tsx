import { CloudOutlined, MoonOutlined, SunOutlined } from '@ant-design/icons';
import { Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { useTheme } from '../lib/useTheme';
import type { SharedProps } from '../types/models';
import { AccountMenu, navGroups, selectedKey } from './TopMenu';

/**
 * Soft UI app shell for the admin and manager areas (dl-soft-ui `patterns.md`): icon dock to switch sections,
 * floating panel with title + account pill, submenu rail listing the current section's pages.
 * ponytail: no global search well (there is no admin search endpoint); add it when one exists.
 */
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
    const groups = navGroups(role);
    const current = selectedKey(role, url)[0];
    const section =
        groups.find((g) => g.href === current || g.children?.some((l) => l.href === current)) ??
        groups.find((g) => g.key === 'admin');
    const [dark, toggleTheme] = useTheme();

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
