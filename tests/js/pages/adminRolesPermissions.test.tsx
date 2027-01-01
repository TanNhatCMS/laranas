// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import { stubAntdBrowserApis } from '../antdEnv';

const apiPost = vi.hoisted(() => vi.fn());

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    usePage: () => ({
        props: { auth: { user: { id: 1, name: 'Admin', username: 'admin' }, role: 'admin' } },
        url: '/admin/roles',
    }),
    Link: ({ href, children }: { href: string; children: ReactNode }) => <a href={href}>{children}</a>,
    router: { visit: vi.fn() },
}));
vi.mock('@/components/StorageMeter', () => ({ default: () => null }));
vi.mock('@/lib/api', () => ({ apiPost }));

import Permissions from '@/pages/admin/Permissions';
import Roles from '@/pages/admin/Roles';

beforeAll(stubAntdBrowserApis);
afterEach(() => {
    cleanup();
    apiPost.mockReset();
});

const CATALOG = [
    {
        id: 10,
        name: 'audit.view',
        label: 'Xem nhật ký kiểm toán',
        group: 'Giám sát',
        description: 'Xem mọi hoạt động.',
        implies: null,
        in_catalog: true,
        users_count: 0,
        roles: [{ id: 2, name: 'auditor' }],
    },
    {
        id: 11,
        name: 'reports.view',
        label: 'reports.view',
        group: 'Không còn dùng',
        description: null,
        implies: null,
        in_catalog: false,
        users_count: 0,
        roles: [],
    },
];

describe('Admin Roles & Permissions pages', () => {
    it('lists roles with labelled permissions and saves the checklist', async () => {
        apiPost.mockImplementation(async (url: string) => {
            if (url !== '/api/v1/admin/roles') return { success: true, data: { permissions: CATALOG } };
            return {
                success: true,
                data: {
                    roles: [
                        { id: 1, name: 'admin', is_system: true, users_count: 1, permissions: [] },
                        {
                            id: 2,
                            name: 'auditor',
                            is_system: false,
                            users_count: 3,
                            permissions: [{ id: 10, name: 'audit.view' }],
                        },
                    ],
                },
            };
        });

        render(<Roles />);
        await waitFor(() => expect(screen.getByText('auditor')).toBeTruthy());
        const table = screen.getByRole('table');
        expect(within(table).getByText('Toàn quyền')).toBeTruthy();
        expect(within(table).getByText('Xem nhật ký kiểm toán')).toBeTruthy();
        expect(within(table).getByRole('link', { name: '3 người' }).getAttribute('href')).toBe('/admin/users?role=2');
        const disabled = (name: string) =>
            screen.getAllByRole('button', { name }).map((button) => (button as HTMLButtonElement).disabled);
        expect(disabled('Đổi tên')).toEqual([true, false]);
        expect(disabled('key Gán quyền')).toEqual([true, false]);

        fireEvent.click(screen.getAllByRole('button', { name: 'key Gán quyền' })[1]);
        const dialog = await screen.findByRole('dialog');
        const boxes = within(dialog).getAllByRole('checkbox') as HTMLInputElement[];
        // Quyền cũ ngoài danh mục không gán được.
        expect(boxes.map((box) => box.checked)).toEqual([true]);
        fireEvent.click(boxes[0]);
        fireEvent.click(within(dialog).getByRole('button', { name: 'Lưu quyền' }));
        await waitFor(() =>
            expect(apiPost).toHaveBeenCalledWith('/api/v1/admin/roles/sync-permissions', {
                id: 2,
                permission_ids: [],
            }),
        );
    }, 15000);

    it('shows the catalog read-only and only lets leftovers be deleted', async () => {
        apiPost.mockResolvedValue({ success: true, data: { permissions: CATALOG } });
        render(<Permissions />);
        await waitFor(() => expect(screen.getByText('Xem nhật ký kiểm toán')).toBeTruthy());
        expect(screen.getByText('audit.view')).toBeTruthy();
        expect(screen.getAllByRole('button', { name: 'Xóa' })).toHaveLength(1);
        expect(screen.queryByRole('button', { name: 'Đổi tên' })).toBeNull();
    });
});
