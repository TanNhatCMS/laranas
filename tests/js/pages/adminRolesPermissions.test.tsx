// @vitest-environment jsdom
import { cleanup, render, screen, waitFor, within } from '@testing-library/react';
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

describe('Admin Roles & Permissions pages', () => {
    it('renders roles list and disables rename/delete for system roles', async () => {
        apiPost.mockImplementation(async (url: string) => {
            if (url === '/api/v1/admin/roles') {
                return {
                    success: true,
                    data: {
                        roles: [
                            {
                                id: 1,
                                name: 'admin',
                                guard_name: 'api',
                                is_system: true,
                                is_folder: false,
                                users_count: 1,
                                permissions: [{ id: 10, name: 'reports.view' }],
                            },
                            {
                                id: 2,
                                name: 'auditor',
                                guard_name: 'api',
                                is_system: false,
                                is_folder: false,
                                users_count: 0,
                                permissions: [],
                            },
                        ],
                    },
                };
            }
            return { success: true, data: { permissions: [{ id: 10, name: 'reports.view' }] } };
        });

        render(<Roles />);
        await waitFor(() => expect(screen.getByText('auditor')).toBeTruthy());
        const table = screen.getByRole('table');
        expect(within(table).getByText('admin')).toBeTruthy();
        expect(within(table).getByText('reports.view')).toBeTruthy();
        const renameButtons = screen.getAllByRole('button', { name: 'Đổi tên' });
        expect((renameButtons[0] as HTMLButtonElement).disabled).toBe(true);
        expect((renameButtons[1] as HTMLButtonElement).disabled).toBe(false);
    }, 15000);

    it('renders permissions list and disables rename/delete for folder permissions', async () => {
        apiPost.mockResolvedValue({
            success: true,
            data: {
                permissions: [
                    {
                        id: 1,
                        name: 'Folder.1.read',
                        guard_name: 'api',
                        is_folder: true,
                        roles_count: 1,
                        users_count: 0,
                        roles: [{ id: 3, name: 'Folder.1.viewer' }],
                    },
                    {
                        id: 2,
                        name: 'reports.export',
                        guard_name: 'api',
                        is_folder: false,
                        roles_count: 0,
                        users_count: 2,
                        roles: [],
                    },
                ],
            },
        });

        render(<Permissions />);
        await waitFor(() => expect(screen.getByText('reports.export')).toBeTruthy());
        expect(screen.getByText('Folder.1.read')).toBeTruthy();
        const renameButtons = screen.getAllByRole('button', { name: 'Đổi tên' });
        expect((renameButtons[0] as HTMLButtonElement).disabled).toBe(true);
        expect((renameButtons[1] as HTMLButtonElement).disabled).toBe(false);
    });
});
