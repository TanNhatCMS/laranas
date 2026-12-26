// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import { NO_TEAM_MESSAGE } from '@/lib/team';
import Team from '@/pages/manager/Team';
import { stubAntdBrowserApis } from '../../antdEnv';

vi.mock('@/components/AdminShell', () => ({ default: ({ children }: { children: ReactNode }) => <>{children}</> }));

const member = (id: number, username: string, extra: Record<string, unknown> = {}) => ({
    id,
    name: `Tên ${username}`,
    username,
    role: 'editor',
    locked: false,
    can_manage: true,
    ...extra,
});

let calls: { path: string; body: Record<string, unknown> }[];
let responses: Record<string, unknown>;
let failures: Record<string, string>;

const sent = (path: string) => calls.filter((c) => c.path === path).map((c) => c.body);

beforeEach(() => {
    stubAntdBrowserApis();
    calls = [];
    failures = {};
    responses = {
        '/api/v1/manager/drives': {
            drives: [{ id: 9, name: 'Kế toán', used_bytes: 0, quota_bytes: 1024, file_count: 3 }],
        },
        '/api/v1/manager/drives/members': {
            members: [
                member(1, 'sep', { role: 'admin', can_manage: false }),
                member(2, 'lan'),
                member(3, 'khoa', { locked: true }),
                member(4, 'quanly', { can_manage: false }),
            ],
        },
    };
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit = {}) => {
            calls.push({ path, body: JSON.parse(typeof init.body === 'string' ? init.body : '{}') });
            const message = failures[path];
            const payload = message ? { success: false, message } : { success: true, data: responses[path] };
            return new Response(JSON.stringify(payload), {
                status: message ? 400 : 200,
                headers: { 'Content-Type': 'application/json' },
            });
        }),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

async function openMembers() {
    render(<Team />);
    fireEvent.click(await screen.findByRole('button', { name: 'Thành viên' }));
    await screen.findByText('Tên lan (lan)');
}

it('offers only the actions the server allows for each member', async () => {
    await openMembers();
    expect(sent('/api/v1/manager/drives/members')).toEqual([{ drive_id: 9 }]);
    expect(screen.queryByLabelText('Vai trò của sep')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Gỡ sep' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Sửa tài khoản quanly' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Gỡ quanly' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Mở khóa tài khoản khoa' })).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Gỡ khoa' }) as HTMLButtonElement).disabled).toBe(true);
});

it('locks a member after a confirmation', async () => {
    await openMembers();
    fireEvent.click(screen.getByRole('button', { name: 'Khóa tài khoản lan' }));
    expect(sent('/api/v1/manager/accounts/lock')).toEqual([]);
    fireEvent.click(await screen.findByRole('button', { name: 'Xác nhận khóa' }));
    await waitFor(() => expect(sent('/api/v1/manager/accounts/lock')).toEqual([{ user_id: 2, locked: true }]));
    expect(await screen.findByText('Đã khóa "lan".')).toBeTruthy();
});

it('creates an account in the open drive and shows a server error in the form', async () => {
    failures['/api/v1/manager/accounts/create'] = 'Tài khoản đã tồn tại.';
    await openMembers();
    fireEvent.click(screen.getByRole('button', { name: 'Tạo tài khoản' }));
    fireEvent.change(screen.getByLabelText('Họ và tên'), { target: { value: 'Người Mới' } });
    fireEvent.change(screen.getByLabelText('Tài khoản'), { target: { value: 'nguoimoi' } });
    fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'matkhau' } });
    fireEvent.click(screen.getByRole('button', { name: 'Tạo' }));
    expect(await screen.findByText('Tài khoản đã tồn tại.')).toBeTruthy();
    expect(sent('/api/v1/manager/accounts/create')).toEqual([
        { drive_id: 9, name: 'Người Mới', username: 'nguoimoi', password: 'matkhau', role: 'viewer' },
    ]);
});

it('sends a new password only when one was typed', async () => {
    await openMembers();
    fireEvent.click(screen.getByRole('button', { name: 'Sửa tài khoản lan' }));
    fireEvent.change(await screen.findByLabelText('Họ và tên mới'), { target: { value: 'Lan Anh' } });
    fireEvent.click(screen.getByRole('button', { name: 'Lưu' }));
    await waitFor(() => expect(sent('/api/v1/manager/accounts/update')).toEqual([{ user_id: 2, name: 'Lan Anh' }]));
});

it('explains an empty page to a manager without a drive', async () => {
    responses['/api/v1/manager/drives'] = { drives: [] };
    render(<Team no_team />);
    expect(await screen.findByText(NO_TEAM_MESSAGE)).toBeTruthy();
});

const createButton = () => screen.findByRole('button', { name: 'Tạo nhóm' }) as Promise<HTMLButtonElement>;

it('creates a drive and reloads the list with the new count', async () => {
    responses['/api/v1/manager/drives'] = { drives: [], creation: { created: 0, limit: 3 } };
    render(<Team no_team />);
    fireEvent.click(await createButton());
    expect(screen.queryByText(NO_TEAM_MESSAGE)).toBeNull();
    expect(screen.getByText(/Đã tạo 0\/3 nhóm/)).toBeTruthy();
    responses['/api/v1/manager/drives'] = {
        drives: [{ id: 12, name: 'Dự án', used_bytes: 0, quota_bytes: 1024, file_count: 0 }],
        creation: { created: 1, limit: 3 },
    };
    fireEvent.change(await screen.findByLabelText('Tên nhóm'), { target: { value: 'Dự án' } });
    fireEvent.click(screen.getByRole('button', { name: 'Tạo' }));
    expect(await screen.findByText('Đã tạo nhóm "Dự án".')).toBeTruthy();
    expect(await screen.findByText(/Đã tạo 1\/3 nhóm/)).toBeTruthy();
    expect(sent('/api/v1/manager/drives/create')).toEqual([{ name: 'Dự án' }]);
});

it('keeps the form open with the server error when a drive is refused', async () => {
    responses['/api/v1/manager/drives'] = { drives: [], creation: { created: 0, limit: 3 } };
    failures['/api/v1/manager/drives/create'] = 'Tên đã tồn tại.';
    render(<Team />);
    fireEvent.click(await createButton());
    fireEvent.change(await screen.findByLabelText('Tên nhóm'), { target: { value: 'Trùng' } });
    fireEvent.click(screen.getByRole('button', { name: 'Tạo' }));
    expect(await screen.findByText('Tên đã tồn tại.')).toBeTruthy();
    expect(screen.getByLabelText('Tên nhóm')).toBeTruthy();
});

it('disables the button with a reason once every drive is used', async () => {
    responses['/api/v1/manager/drives'] = { drives: [], creation: { created: 3, limit: 3 } };
    render(<Team />);
    expect((await createButton()).disabled).toBe(true);
    expect(screen.getByText(/Đã tạo 3\/3 nhóm.*liên hệ admin/)).toBeTruthy();
});

it('hides the button when managers may not create drives, and the count for admins', async () => {
    responses['/api/v1/manager/drives'] = { drives: [], creation: null };
    const { unmount } = render(<Team no_team />);
    expect(await screen.findByText(NO_TEAM_MESSAGE)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Tạo nhóm' })).toBeNull();
    unmount();
    responses['/api/v1/manager/drives'] = { drives: [], creation: { created: 7, limit: null } };
    render(<Team />);
    expect((await createButton()).disabled).toBe(false);
    expect(screen.queryByText(/Đã tạo 7/)).toBeNull();
});

it('ignores the member list of a drive that is no longer open', async () => {
    const drive = (id: number, name: string) => ({ id, name, used_bytes: 0, quota_bytes: 1024, file_count: 0 });
    const reply = (data: unknown) => new Response(JSON.stringify({ success: true, data }));
    let answerSlow: (value: Response) => void = () => undefined;
    vi.stubGlobal(
        'fetch',
        vi.fn((path: string, init: RequestInit) => {
            if (path === '/api/v1/manager/drives') {
                return Promise.resolve(reply({ drives: [drive(1, 'Chậm'), drive(2, 'Nhanh')] }));
            }
            if ((init.body as string).includes('"drive_id":1')) {
                return new Promise<Response>((resolve) => {
                    answerSlow = resolve;
                });
            }
            return Promise.resolve(reply({ members: [member(5, 'nhanh')] }));
        }),
    );
    render(<Team />);
    const buttons = await screen.findAllByRole('button', { name: 'Thành viên' });
    fireEvent.click(buttons[0]);
    fireEvent.click(buttons[1]);
    expect(await screen.findByText('Tên nhanh (nhanh)')).toBeTruthy();
    answerSlow(reply({ members: [member(6, 'cham')] }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(screen.queryByText('Tên cham (cham)')).toBeNull();
    expect(screen.getByText('Tên nhanh (nhanh)')).toBeTruthy();
});
