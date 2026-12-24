// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import { stubAntdBrowserApis } from '../antdEnv';

const visit = vi.hoisted(() => vi.fn());
const page = vi.hoisted(() => ({ role: 'member' as string }));

vi.mock('@inertiajs/react', () => ({
    router: { visit },
    Head: () => null,
    usePage: () => ({
        props: { auth: { user: { name: 'Test', username: 'test' }, role: page.role } },
        url: '/admin/users',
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
const MANAGER = [...MEMBER, '/manager/share-links', '/manager/login-attempts'];
const ADMIN = [
    ...MANAGER,
    '/admin/disks',
    '/admin/users',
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

    it('AdminShell marks the current section in the dock and the current page in the rail', () => {
        page.role = role;
        render(<AdminShell title="Người dùng">nội dung</AdminShell>);
        const dock = screen.getByRole('navigation', { name: 'Điều hướng' });
        if (role === 'admin') {
            expect(within(dock).getByRole('link', { name: 'Quản trị' }).getAttribute('aria-current')).toBe('page');
            const rail = screen.getByRole('navigation', { name: 'Quản trị' });
            expect(within(rail).getByRole('link', { name: 'Người dùng' }).getAttribute('aria-current')).toBe('page');
        } else {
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
