// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import Users from '@/pages/admin/Users';
import { expiryToIso } from '@/lib/expiry';
import { stubAntdBrowserApis } from '../../antdEnv';

// `auth` mặc định là admin; test quyền đổi nó trước khi render.
const page = vi.hoisted(() => ({ auth: { role: 'admin', permissions: [] as string[] } }));
vi.mock('@inertiajs/react', () => ({ usePage: () => ({ props: { auth: page.auth }, url: '/admin/users' }) }));
vi.mock('@/components/AdminShell', () => ({
    default: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

let calls: { path: string; body: Record<string, unknown> }[];

const sampleUsers: Record<string, unknown>[] = [
    { id: 2, name: 'Demo User 2', username: 'user2', role: 'member', created_at: '2026-01-01T00:00:00Z' },
];

beforeEach(() => {
    stubAntdBrowserApis();
    calls = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit = {}) => {
            const body = JSON.parse(typeof init.body === 'string' ? init.body : '{}') as Record<string, unknown>;
            calls.push({ path, body });
            let json: Record<string, unknown> = { success: true };
            if (path.startsWith('/api/v1/admin/users?')) {
                json = { success: true, data: { users: { data: sampleUsers, total: 1, per_page: 25 } } };
            } else if (path === '/api/v1/admin/roles') {
                json.data = {
                    roles: [
                        { id: 7, name: 'auditor', is_system: false, permissions: [{ id: 10, name: 'audit.view' }] },
                    ],
                };
            } else if (path === '/api/v1/admin/permissions') {
                const permission = (id: number, name: string, label: string, implies: string | null = null) => ({
                    id,
                    name,
                    label,
                    implies,
                    group: 'Nhóm',
                    in_catalog: true,
                });
                json.data = {
                    permissions: [
                        permission(10, 'audit.view', 'Xem nhật ký'),
                        permission(11, 'users.view', 'Xem người dùng'),
                        permission(12, 'users.manage', 'Quản lý người dùng', 'users.view'),
                    ],
                };
            } else if (path === '/api/v1/admin/users/access') {
                json.data = { user_id: 2, role_ids: [], permission_ids: [] };
            } else if (path === '/api/v1/admin/quota/show') {
                json = {
                    success: true,
                    data: { user_id: 2, used_bytes: 1048576, quota_bytes: 16106127360, file_count: 3 },
                };
            } else if (path === '/api/v1/admin/list-folder-of-user') {
                json = {
                    success: true,
                    data: { folders: [{ id: 10, name: 'Docs', role: 'editor', breadcrumb: '/Docs' }] },
                };
            }
            return new Response(JSON.stringify(json), { headers: { 'Content-Type': 'application/json' } });
        }),
    );
});

afterEach(() => {
    page.auth = { role: 'admin', permissions: [] };
    cleanup();
    vi.unstubAllGlobals();
});

const listLoads = () => calls.filter((c) => c.path.startsWith('/api/v1/admin/users?')).length;

it('creates a user from the modal and reloads the list', async () => {
    render(<Users />);
    await waitFor(() => expect(listLoads()).toBe(1));

    fireEvent.click(await screen.findByRole('button', { name: 'Tạo người dùng' }));
    const dialog = await screen.findByRole('dialog');
    const values = { name: 'An', username: 'an', password: 'secret123', password_confirmation: 'secret123' };
    fireEvent.change(screen.getByLabelText('Họ tên'), { target: { value: values.name } });
    fireEvent.change(screen.getByLabelText('Tên đăng nhập'), { target: { value: values.username } });
    fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: values.password } });
    fireEvent.change(screen.getByLabelText('Nhập lại mật khẩu'), { target: { value: values.password_confirmation } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Tạo người dùng' }));

    await waitFor(() => expect(calls.find((c) => c.path === '/api/v1/auth/register')?.body).toEqual(values));
    await waitFor(() => expect(listLoads()).toBe(2));
    expect((await screen.findByRole('status')).textContent).toBe('Tạo người dùng mới thành công');
    await waitFor(() => expect(dialog.className).toContain('ant-zoom-leave'));
}, 15_000);

it('edits a user, views folders, and deletes a user', async () => {
    render(<Users />);
    await screen.findByText('Demo User 2');

    // View folders
    fireEvent.click(screen.getByRole('button', { name: 'Thư mục' }));
    await waitFor(() =>
        expect(calls.find((c) => c.path === '/api/v1/admin/list-folder-of-user')?.body).toEqual({ user_id: 2 }),
    );
    expect(await screen.findByText('Docs')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));

    // Edit user
    fireEvent.click(screen.getByRole('button', { name: 'Sửa' }));
    const editTitle = await screen.findByText('Sửa người dùng #2');
    const editDialog = editTitle.closest('[role="dialog"]') as HTMLElement;
    fireEvent.change(within(editDialog).getByLabelText('Họ tên'), { target: { value: 'Updated User' } });
    fireEvent.click(within(editDialog).getByRole('button', { name: 'Lưu' }));
    await waitFor(() =>
        expect(calls.find((c) => c.path === '/api/v1/admin/edit-user')?.body).toEqual({
            id: 2,
            name: 'Updated User',
            username: 'user2',
        }),
    );

    // Delete user
    fireEvent.click(await screen.findByRole('button', { name: 'Xóa' }));
    await screen.findByText('Xóa người dùng "Demo User 2" (user2)?');
    const deleteButtons = screen.getAllByRole('button', { name: 'Xóa' });
    fireEvent.click(deleteButtons[deleteButtons.length - 1]);
    await waitFor(() => expect(calls.find((c) => c.path === '/api/v1/admin/delete-user')?.body).toEqual({ id: 2 }));
});

it('locks a user after confirming', async () => {
    render(<Users />);
    await screen.findByText('Demo User 2');
    expect(screen.getByText('Hoạt động')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Khóa' }));
    await screen.findByText(/Khóa "user2"\?/);
    const lockButtons = screen.getAllByRole('button', { name: 'Khóa' });
    fireEvent.click(lockButtons[lockButtons.length - 1]);
    await waitFor(() =>
        expect(calls.find((c) => c.path === '/api/v1/admin/users/lock')?.body).toEqual({ user_id: 2, locked: true }),
    );
    await waitFor(() => expect(listLoads()).toBe(2));
});

it('shows usage and saves a new quota in GiB', async () => {
    render(<Users />);
    await screen.findByText('Demo User 2');
    fireEvent.click(screen.getByRole('button', { name: 'Dung lượng' }));
    expect(await screen.findByText(/Đã dùng 1.00 MB/)).toBeTruthy();

    fireEvent.change(screen.getByLabelText('Hạn mức mới (GiB)'), { target: { value: '20' } });
    fireEvent.click(screen.getByRole('button', { name: 'Lưu hạn mức' }));
    await waitFor(() =>
        expect(calls.find((c) => c.path === '/api/v1/admin/quota/set')?.body).toEqual({
            user_id: 2,
            quota_bytes: 20 * 1024 ** 3,
        }),
    );
});

it('users.view only looks; users.manage cannot change privileged accounts', async () => {
    page.auth = { role: 'member', permissions: ['users.view'] };
    const view = render(<Users />);
    expect(await screen.findByText('user2')).toBeTruthy();
    for (const name of ['Sửa', 'Khóa', 'Xóa', 'Quyền', 'Tạo người dùng']) {
        expect(screen.queryByRole('button', { name })).toBeNull();
    }
    expect(calls.some((call) => call.path === '/api/v1/admin/roles')).toBe(false);
    view.unmount();

    page.auth = { role: 'member', permissions: ['users.view', 'users.manage'] };
    sampleUsers[0].extra_roles = [{ id: 7, name: 'auditor' }];
    render(<Users />);
    expect(await screen.findByText('auditor')).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Sửa' }) as HTMLButtonElement).disabled).toBe(true);
    sampleUsers[0].extra_roles = [];
});

it('admin assigns custom roles and extra permissions', async () => {
    render(<Users />);
    fireEvent.click(await screen.findByRole('button', { name: 'Quyền' }));
    const dialog = await screen.findByRole('dialog');
    const box = (name: string) => within(dialog).getByRole('checkbox', { name }) as HTMLInputElement;
    await waitFor(() => expect(box('auditor').checked).toBe(false));
    // Tích vai trò thì quyền của vai trò hiện sẵn và khóa lại.
    fireEvent.click(box('auditor'));
    expect(box('Xem nhật ký').checked).toBe(true);
    expect(box('Xem nhật ký').disabled).toBe(true);
    // Quyền quản lý kéo theo quyền xem.
    fireEvent.click(box('Quản lý người dùng'));
    expect(box('Xem người dùng').checked).toBe(true);
    expect(box('Xem người dùng').disabled).toBe(true);
    // Hạn chỉ đặt được cho thứ đang gán riêng, không cho quyền có sẵn từ vai trò.
    expect(within(dialog).queryByLabelText('Hạn của Xem nhật ký')).toBeNull();
    fireEvent.change(within(dialog).getByLabelText('Hạn của auditor'), { target: { value: '2099-01-01T10:00' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Lưu' }));
    await waitFor(() =>
        expect(calls).toContainEqual({
            path: '/api/v1/admin/users/access/update',
            body: {
                user_id: 2,
                role_ids: [7],
                permission_ids: [12],
                role_expirations: { 7: expiryToIso('2099-01-01T10:00') },
                permission_expirations: {},
            },
        }),
    );
});
