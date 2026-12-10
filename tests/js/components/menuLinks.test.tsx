// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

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

import MobileNav from '@/components/MobileNav';
import TopMenu from '@/components/TopMenu';
import type { GlobalRole } from '@/types/models';

const MEMBER = ['/starred', '/recent', '/shared-with-me', '/share-links', '/security/logins'];
const MANAGER = [...MEMBER, '/manager/share-links', '/manager/login-attempts'];
const ADMIN = [...MANAGER, '/admin/disks', '/admin/users', '/admin/login-attempts', '/admin/health'];
const EXPECTED: Record<GlobalRole, string[]> = { member: MEMBER, manager: MANAGER, admin: ADMIN };

afterEach(() => {
    cleanup();
    visit.mockClear();
});

describe.each(['member', 'manager', 'admin'] as const)('menu links for %s (Requirement 12.14)', (role) => {
    it('TopMenu renders exactly the role links after Trang chính', () => {
        page.role = role;
        render(<TopMenu />);
        const nav = screen.getByLabelText('Điều hướng');
        const hrefs = Array.from(nav.querySelectorAll('a')).map((a) => a.getAttribute('href'));
        expect(hrefs).toEqual(['/', ...EXPECTED[role]]);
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
