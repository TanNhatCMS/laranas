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

    const role = (over: Record<string, unknown>) => ({
        id: 2,
        name: 'auditor',
        guard_name: 'api',
        is_system: false,
        is_folder: false,
        users_count: 0,
        permissions: [],
        ...over,
    });
    const button = (name: string | RegExp) => screen.getByRole('button', { name }) as HTMLButtonElement;

    it('offers only custom permissions and never edits a folder role', async () => {
        apiPost.mockImplementation(async (url: string) =>
            url === '/api/v1/admin/roles'
                ? {
                      success: true,
                      data: { roles: [role({ name: 'Folder.5.viewer', is_folder: true })], total: 1 },
                  }
                : { success: true, data: { permissions: [] } },
        );
        render(<Roles />);
        await screen.findByText('Folder.5.viewer');
        expect(button(/Gán quyền/).disabled).toBe(true);
        expect(apiPost).toHaveBeenCalledWith('/api/v1/admin/permissions', { kind: 'custom', per_page: 500 });
    }, 15000);

    it('drops folder permissions left on a role when saving its permissions', async () => {
        const permissions = [
            { id: 9, name: 'Folder.5.read' },
            { id: 10, name: 'reports.view' },
        ];
        apiPost.mockImplementation(async (url: string) =>
            url === '/api/v1/admin/roles'
                ? { success: true, data: { roles: [role({ permissions })], total: 1 } }
                : { success: true, data: { permissions: [permissions[1]] } },
        );
        render(<Roles />);
        await screen.findByText('auditor');
        fireEvent.click(button(/Gán quyền/));
        fireEvent.click(await screen.findByRole('button', { name: 'Lưu quyền' }));
        await waitFor(() =>
            expect(apiPost).toHaveBeenCalledWith('/api/v1/admin/roles/sync-permissions', {
                id: 2,
                permission_ids: [10],
            }),
        );
    }, 15000);

    it('says why permissions cannot be assigned when they fail to load', async () => {
        apiPost.mockImplementation(async (url: string) =>
            url === '/api/v1/admin/roles'
                ? { success: true, data: { roles: [role({})], total: 1 } }
                : { success: false, message: 'Hỏng danh sách quyền' },
        );
        render(<Roles />);
        await screen.findByText('Hỏng danh sách quyền');
        await screen.findByText('auditor');
        expect(button(/Gán quyền/).disabled).toBe(true);
    }, 15000);

    it('ignores an older answer that arrives after a newer one', async () => {
        const row = (name: string) => ({ id: 1, name, guard_name: 'api', is_folder: false, users_count: 0, roles: [] });
        let answerFirst: (value: unknown) => void = () => {};
        apiPost.mockImplementation((_url: string, body: { search: string }) =>
            body.search === ''
                ? new Promise((resolve) => (answerFirst = resolve))
                : Promise.resolve({ success: true, data: { permissions: [row('new.answer')], total: 1 } }),
        );
        render(<Permissions />);
        fireEvent.change(screen.getByPlaceholderText('Tìm tên quyền...'), { target: { value: 'new' } });
        await screen.findByText('new.answer');
        answerFirst({ success: true, data: { permissions: [row('old.answer')], total: 1 } });
        await new Promise((resolve) => setTimeout(resolve, 20));
        expect(screen.queryByText('old.answer')).toBeNull();
        expect(screen.getByText('new.answer')).toBeTruthy();
    }, 15000);

    it('reloads the page on screen, not the one a delete started from, and steps back when it is empty', async () => {
        const row = (id: number) => ({
            id,
            name: `p${id}`,
            guard_name: 'api',
            is_folder: false,
            users_count: 0,
            roles: [],
        });
        let finishDelete: (value: unknown) => void = () => {};
        let total = 21;
        apiPost.mockImplementation((url: string, body: { page: number }) => {
            if (url.endsWith('/delete')) return new Promise((resolve) => (finishDelete = resolve));
            const permissions = body.page === 1 ? [row(1)] : total > 20 ? [row(21)] : [];
            return Promise.resolve({ success: true, data: { permissions, total } });
        });
        render(<Permissions />);
        await screen.findByText('p1');
        fireEvent.click(button(/Xóa/));
        await screen.findByRole('tooltip');
        fireEvent.click(within(screen.getByRole('tooltip')).getByRole('button', { name: 'Xóa' }));
        fireEvent.click(button('Page 2'));
        await screen.findByText('p21');

        const before = apiPost.mock.calls.length;
        total = 20;
        finishDelete({ success: true });
        await screen.findByText('p1');
        expect(apiPost.mock.calls.slice(before).map((call) => call[1].page)).toEqual([2, 1]);
    }, 20000);
});
