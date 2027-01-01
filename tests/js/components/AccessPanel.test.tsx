// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import AccessPanel from '@/components/access/AccessPanel';
import { isoToInput } from '@/lib/expiry';

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
});

const EXPIRES = '2099-01-01T10:00:00.000Z';
const ann = { id: 7, name: 'Ann', username: 'ann' };
const overview = {
    owner: null,
    restricted: false,
    can_restrict: true,
    can_add: true,
    notice: null,
    members: [
        {
            user: ann,
            relation: 'admin',
            direct: null,
            inherited: { folder_id: 1, folder_name: 'Dự án', relation: 'admin' },
            can_change: false,
        },
        {
            user: { id: 8, name: 'Vic', username: 'vic' },
            relation: 'viewer',
            direct: { relation: 'viewer', expires_at: EXPIRES },
            inherited: null,
            can_change: true,
        },
        {
            user: { id: 9, name: 'Ed', username: 'ed' },
            relation: 'editor',
            direct: null,
            inherited: { folder_id: null, folder_name: null, relation: 'editor' },
            can_change: true,
        },
    ],
};

function mockApi(
    show: unknown = overview,
    reply?: (path: string) => { success: boolean; message: string } | undefined,
) {
    const calls: { path: string; body: Record<string, unknown> }[] = [];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: { body: string }) => {
            calls.push({ path, body: JSON.parse(init.body) as Record<string, unknown> });
            const refused = reply?.(path);
            if (refused) return { ok: false, json: async () => refused };
            const data = path.endsWith('/candidates') ? { users: [{ id: 20, name: 'Mới', username: 'moi' }] } : show;
            return { ok: true, json: async () => ({ success: true, data }) };
        }),
    );
    return calls;
}

const last = (calls: { path: string; body: Record<string, unknown> }[], action: string) =>
    calls.filter((call) => call.path === `/api/v1/access/${action}`).at(-1)?.body;

describe('AccessPanel', () => {
    it('says where inherited access comes from and locks what cannot change', async () => {
        mockApi();
        render(<AccessPanel type="folder" id={3} />);
        await screen.findByText('Quản trị kế thừa từ “Dự án”');
        expect(screen.getByText('Người chỉnh sửa kế thừa từ thư mục cha')).toBeTruthy();
        expect(screen.queryByLabelText('Đổi quyền Ann')).toBeNull();
        // Only a direct grant can be removed here, and only a stronger one can be added on top.
        expect(screen.getAllByRole('button', { name: 'Gỡ' })).toHaveLength(1);
        const options = [...(screen.getByLabelText('Đổi quyền Ed') as HTMLSelectElement).options].map((o) => o.value);
        expect(options).toEqual(['editor', 'admin']);
    });

    it('keeps the expiry when changing a relation and changes it on its own', async () => {
        const calls = mockApi();
        const onChanged = vi.fn();
        render(<AccessPanel type="folder" id={3} onChanged={onChanged} />);
        fireEvent.change(await screen.findByLabelText('Đổi quyền Vic'), { target: { value: 'editor' } });
        await waitFor(() =>
            expect(last(calls, 'grant')).toEqual({
                shareable_type: 'folder',
                shareable_id: 3,
                user_id: 8,
                relation: 'editor',
                expires_at: EXPIRES,
            }),
        );
        await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));

        const until = screen.getByLabelText('Hạn của Vic') as HTMLInputElement;
        expect(until.value).toBe(isoToInput(EXPIRES));
        fireEvent.change(until, { target: { value: '' } });
        fireEvent.blur(until);
        await waitFor(() => expect(last(calls, 'grant')).toMatchObject({ relation: 'viewer', expires_at: null }));
    });

    it('shares a file with a person found by name, without the admin level', async () => {
        const calls = mockApi({ ...overview, can_restrict: false, members: [] });
        render(<AccessPanel type="file" id={5} />);
        const share = (await screen.findByRole('button', { name: 'Chia sẻ' })) as HTMLButtonElement;
        expect(share.disabled).toBe(true);
        expect(screen.queryByRole('checkbox')).toBeNull();
        const level = screen.getByLabelText('Quyền được cấp') as HTMLSelectElement;
        expect([...level.options].map((o) => o.value)).toEqual(['viewer', 'editor']);

        fireEvent.change(screen.getByLabelText('Thêm người'), { target: { value: 'moi' } });
        fireEvent.click(await screen.findByRole('button', { name: 'Mới (moi)' }));
        fireEvent.change(level, { target: { value: 'editor' } });
        fireEvent.click(share);
        await waitFor(() =>
            expect(last(calls, 'grant')).toEqual({
                shareable_type: 'file',
                shareable_id: 5,
                user_id: 20,
                relation: 'editor',
                expires_at: null,
            }),
        );
    });

    it('restricts access and shows why a change was refused', async () => {
        const message = 'Không thể đổi quyền của chính mình.';
        const calls = mockApi(overview, (path) => (path.endsWith('/revoke') ? { success: false, message } : undefined));
        vi.stubGlobal(
            'confirm',
            vi.fn(() => true),
        );
        render(<AccessPanel type="folder" id={3} />);
        fireEvent.click(await screen.findByRole('checkbox', { name: /Giới hạn truy cập/ }));
        await waitFor(() => expect(last(calls, 'restrict')).toMatchObject({ shareable_id: 3, restricted: true }));
        await waitFor(() =>
            expect((screen.getByRole('button', { name: 'Gỡ' }) as HTMLButtonElement).disabled).toBe(false),
        );
        fireEvent.click(screen.getByRole('button', { name: 'Gỡ' }));
        expect((await screen.findByRole('alert')).textContent).toBe(message);
    });

    it('offers no way to add people when the drive is managed elsewhere', async () => {
        mockApi({ ...overview, can_add: false, notice: 'Thành viên do quản trị viên quản lý.' });
        render(<AccessPanel type="folder" id={3} />);
        await screen.findByText('Thành viên do quản trị viên quản lý.');
        expect(screen.queryByLabelText('Thêm người')).toBeNull();
    });
});
