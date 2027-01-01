// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import { stubAntdBrowserApis } from '../antdEnv';

const visit = vi.hoisted(() => vi.fn());
const page = vi.hoisted(() => ({ role: 'member' as string, url: '/admin/users', permissions: [] as string[] }));

vi.mock('@inertiajs/react', () => ({
    router: { visit },
    Head: () => null,
    usePage: () => ({
        props: { auth: { user: { name: 'Test', username: 'test' }, role: page.role, permissions: page.permissions } },
        url: page.url,
    }),
    Link: ({ href, children, ...rest }: { href: string; children: ReactNode; className?: string }) => (
        <a href={href} {...rest}>
            {children}
        </a>
    ),
}));
vi.mock('@/components/StorageMeter', () => ({ default: () => null }));
vi.mock('@/lib/api', () => ({ apiPost: vi.fn() }));

import AdminShell from '@/components/AdminShell';
import MobileNav, { ROUTE_LINKS, canSee } from '@/components/MobileNav';
import TopMenu, { navHrefs } from '@/components/TopMenu';
import type { GlobalRole } from '@/types/models';

const MEMBER = ['/starred', '/recent', '/shared-with-me', '/share-links', '/security/logins'];
const MANAGER = [...MEMBER, '/manager/team', '/manager/share-links', '/manager/login-attempts'];
const ADMIN = [
    ...MANAGER,
    '/admin/disks',
    '/admin/users',
    '/admin/roles',
    '/admin/permissions',
    '/admin/shared-drives',
    '/admin/audit-log',
    '/admin/login-attempts',
    '/admin/maintenance',
    '/admin/redirect-rules',
    '/admin/health',
];
const EXPECTED: Record<GlobalRole, string[]> = { member: MEMBER, manager: MANAGER, admin: ADMIN };

beforeAll(stubAntdBrowserApis);

afterEach(() => {
    cleanup();
    visit.mockClear();
    page.url = '/admin/users';
    page.permissions = [];
});

it('shows manager navigation and keeps admin access for admins', () => {
    page.role = 'manager';
    page.url = '/manager/share-links';
    const view = render(<AdminShell title="Liên kết chia sẻ">nội dung</AdminShell>);
    const nav = screen.getByRole('navigation', { name: 'Quản lý' });
    expect(within(nav).getByRole('link', { name: 'Liên kết chia sẻ' }).getAttribute('aria-current')).toBe('page');
    expect(screen.queryByRole('link', { name: 'Quản trị' })).toBeNull();
    page.role = 'admin';
    view.rerender(<AdminShell title="Liên kết chia sẻ">nội dung</AdminShell>);
    expect(screen.getByRole('link', { name: 'Quản trị' }).getAttribute('href')).toBe('/admin/dashboard');
});

it('shows personal navigation on member pages for every role', () => {
    page.role = 'member';
    page.url = '/member/dashboard';
    const view = render(<AdminShell title="Không gian của tôi">nội dung</AdminShell>);
    const nav = screen.getByRole('navigation', { name: 'Cá nhân' });
    expect(within(nav).getByRole('link', { name: 'Không gian của tôi' }).getAttribute('aria-current')).toBe('page');
    expect(within(nav).getByRole('link', { name: 'Liên kết chia sẻ' }).getAttribute('href')).toBe('/share-links');
    expect(screen.queryByRole('link', { name: 'Quản trị' })).toBeNull();
    page.role = 'admin';
    page.url = '/security/logins';
    view.rerender(<AdminShell title="Lịch sử đăng nhập">nội dung</AdminShell>);
    expect(
        within(screen.getByRole('navigation', { name: 'Cá nhân' }))
            .getByRole('link', { name: 'Đăng nhập của tôi' })
            .getAttribute('aria-current'),
    ).toBe('page');
    expect(screen.getByRole('link', { name: 'Quản trị' }).getAttribute('href')).toBe('/admin/dashboard');
});

it('opens only the permitted admin pages to a member with system permissions', () => {
    page.role = 'member';
    page.permissions = ['audit.view', 'health.view'];
    page.url = '/admin/health';
    const admin = navHrefs('member', page.permissions).filter((href) => href.startsWith('/admin/'));
    expect(admin).toEqual(['/admin/audit-log', '/admin/health']);

    const view = render(<AdminShell title="Sức khỏe hệ thống">nội dung</AdminShell>);
    const nav = screen.getByRole('navigation', { name: 'Quản trị' });
    expect(within(nav).getAllByRole('link')).toHaveLength(2);
    expect(within(nav).getByRole('link', { name: 'Sức khỏe hệ thống' }).getAttribute('aria-current')).toBe('page');
    expect(screen.queryByRole('link', { name: 'Quản lý' })).toBeNull();

    page.url = '/security/logins';
    view.rerender(<AdminShell title="Đăng nhập">nội dung</AdminShell>);
    expect(screen.getByRole('link', { name: 'Quản trị' }).getAttribute('href')).toBe('/admin/audit-log');
});

describe.each(['member', 'manager', 'admin'] as const)('menu links for %s (Requirement 12.14)', (role) => {
    it('TopMenu groups every link the role may open, and none above it', () => {
        const hrefs = navHrefs(role);
        const routeLinks = ROUTE_LINKS.filter((link) => canSee(role, link.minRole)).map((link) => link.href);
        for (const href of ['/', '/dashboard', ...routeLinks]) {
            expect(hrefs).toContain(href);
        }
        expect(hrefs.some((href) => href.startsWith('/manager/'))).toBe(role !== 'member');
        expect(hrefs.some((href) => href.startsWith('/admin/'))).toBe(role === 'admin');
    });

    it('TopMenu shows one top-level entry per group', () => {
        page.role = role;
        render(<TopMenu />);
        const nav = screen.getByLabelText('Điều hướng');
        const groups = {
            member: ['Tổng quan', 'Tệp', 'Cá nhân'],
            manager: ['Quản lý'],
            admin: ['Quản lý', 'Quản trị'],
        };
        const visible = [...groups.member, ...(role === 'member' ? [] : groups[role])];
        for (const label of visible) {
            expect(nav.textContent).toContain(label);
        }
        if (role !== 'admin') expect(nav.textContent).not.toContain('Quản trị');
    });

    it('AdminShell marks the current page in navigation', () => {
        page.role = role;
        render(<AdminShell title="Người dùng">nội dung</AdminShell>);
        if (role === 'admin') {
            const rail = screen.getByRole('navigation', { name: 'Quản trị' });
            expect(within(rail).getByRole('link', { name: 'Người dùng' }).getAttribute('aria-current')).toBe('page');
        } else {
            const dock = screen.getByRole('navigation', { name: 'Điều hướng' });
            expect(within(dock).queryByRole('link', { name: 'Quản trị' })).toBeNull();
        }
    });

    it('MobileNav renders exactly the role links and visits them', () => {
        render(<MobileNav view="main" onViewChange={() => undefined} role={role} />);
        const buttons = screen.getAllByRole('button');
        expect(buttons).toHaveLength(4 + EXPECTED[role].length);
        for (const button of buttons.slice(4)) {
            fireEvent.click(button);
        }
        expect(visit.mock.calls.map((c) => c[0])).toEqual(EXPECTED[role]);
    });
});
