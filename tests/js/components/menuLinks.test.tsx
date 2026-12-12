// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { stubAntdBrowserApis } from '../antdEnv';

const visit = vi.hoisted(() => vi.fn());
const page = vi.hoisted(() => ({ role: 'member' as string }));

vi.mock('@inertiajs/react', () => ({
    router: { visit },
    usePage: () => ({
        props: { auth: { user: { name: 'Test', username: 'test' }, role: page.role } },
    }),
    Link: ({ href, children, ...rest }: { href: string; children: ReactNode; className?: string }) => (
        <a href={href} {...rest}>
            {children}
        </a>
    ),
}));
vi.mock('@/components/StorageMeter', () => ({ default: () => null }));
vi.mock('@/lib/api', () => ({ apiPost: vi.fn() }));

import MobileNav, { ROUTE_LINKS, canSee } from '@/components/MobileNav';
import TopMenu, { navHrefs } from '@/components/TopMenu';
import type { GlobalRole } from '@/types/models';

const MEMBER = ['/starred', '/recent', '/shared-with-me', '/share-links', '/security/logins'];
const MANAGER = [...MEMBER, '/manager/share-links', '/manager/login-attempts'];
const ADMIN = [...MANAGER, '/admin/disks', '/admin/users', '/admin/login-attempts', '/admin/health'];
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
        expect(hrefs.some((href) => href.startsWith('/admin/') || href === '/register')).toBe(role === 'admin');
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
