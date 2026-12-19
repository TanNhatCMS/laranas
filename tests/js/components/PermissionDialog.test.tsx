// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import PermissionDialog, { canManageMembers } from '@/components/PermissionDialog';
import { makeFolder } from './shellTestFixtures';

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

const members = {
    admin: [{ id: 7, name: 'Ann' }],
    editors: [{ id: 9, name: 'Ed' }],
    viewers: [{ id: 8, name: 'Vic' }],
};

function mockApi() {
    const calls: { path: string; body: Record<string, unknown> }[] = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: { body: string }) => {
            calls.push({ path, body: JSON.parse(init.body) as Record<string, unknown> });
            const data =
                path === '/api/v1/admin/folder/list-user'
                    ? members
                    : path === '/api/v1/admin/list-user'
                      ? { users: [{ id: 20, name: 'New', username: 'new' }] }
                      : {};
            return { ok: true, json: async () => ({ success: true, data }) };
        }),
    );
    return calls;
}

describe('canManageMembers', () => {
    it('allows folder admins and the system admin only', () => {
        expect(canManageMembers(members, 7, false)).toBe(true);
        expect(canManageMembers(members, 8, false)).toBe(false);
        expect(canManageMembers(members, undefined, false)).toBe(false);
        expect(canManageMembers(null, 7, false)).toBe(false);
        expect(canManageMembers(null, undefined, true)).toBe(true);
    });
});

describe('PermissionDialog', () => {
    it('shows role selects, remove and add controls to a folder admin', async () => {
        mockApi();
        render(<PermissionDialog folder={makeFolder(3, 'Docs')} currentUserId={7} onBack={vi.fn()} />);
        await screen.findByText('Vic');
        expect(screen.getAllByRole('button', { name: 'Gỡ' }).length).toBe(3);
        expect(screen.getByLabelText('Đổi quyền Vic')).toBeTruthy();
        await screen.findByRole('button', { name: 'Thêm vào thư mục' });
    });

    it('hides controls from a non-admin member', async () => {
        const calls = mockApi();
        render(<PermissionDialog folder={makeFolder(3, 'Docs')} currentUserId={8} onBack={vi.fn()} />);
        await screen.findByText('Vic');
        expect(screen.queryByRole('button', { name: 'Gỡ' })).toBeNull();
        expect(screen.queryByLabelText('Đổi quyền Vic')).toBeNull();
        expect(screen.queryByRole('button', { name: 'Thêm vào thư mục' })).toBeNull();
        expect(calls.some((c) => c.path === '/api/v1/admin/list-user')).toBe(false);
    });

    it('shows controls to the system admin who is not a folder member', async () => {
        mockApi();
        render(<PermissionDialog folder={makeFolder(3, 'Docs')} currentUserId={99} isSystemAdmin onBack={vi.fn()} />);
        await screen.findByText('Vic');
        expect(screen.getAllByRole('button', { name: 'Gỡ' }).length).toBe(3);
    });

    it('adds a user with the selected role', async () => {
        const calls = mockApi();
        render(<PermissionDialog folder={makeFolder(3, 'Docs')} currentUserId={7} onBack={vi.fn()} />);
        const add = await screen.findByRole('button', { name: 'Thêm vào thư mục' });
        await screen.findByRole('option', { name: 'New (new)' });
        fireEvent.change(screen.getByLabelText('Vai trò'), { target: { value: 'editor' } });
        fireEvent.click(add);
        await waitFor(() => expect(calls.some((c) => c.path.endsWith('/add-user'))).toBe(true));
        expect(calls.find((c) => c.path.endsWith('/add-user'))?.body).toEqual({
            authorization: [{ user_id: 20, role: 'editor', folder_id: 3 }],
        });
    });
});
