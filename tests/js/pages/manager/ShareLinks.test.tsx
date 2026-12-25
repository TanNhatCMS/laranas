// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import ManagerShareLinks from '@/pages/manager/ShareLinks';
import { stubAntdBrowserApis } from '../../antdEnv';

const page = vi.hoisted(() => ({ role: 'admin' as string }));

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { auth: { user: null, role: page.role } }, url: '/manager/share-links' }),
}));
vi.mock('@/components/AdminShell', () => ({
    default: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

let total: number | undefined;
let links: (typeof link & { item_name?: string; drive_name?: string; expires_at?: string })[];
let calls: { path: string; body: Record<string, unknown> }[];
const link = {
    id: 4,
    shareable_type: 'file',
    shareable_id: 1,
    role: 'viewer',
    block_download: false,
    created_by: 2,
    revoked_at: null as string | null,
    creator: { name: 'An', username: 'an' },
};

beforeEach(() => {
    stubAntdBrowserApis();
    calls = [];
    links = [link];
    total = undefined;
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit = {}) => {
            calls.push({ path, body: JSON.parse(typeof init.body === 'string' ? init.body : '{}') });
            const json = path.startsWith('/api/v1/manager/share-links?')
                ? { success: true, data: { share_links: { data: links, total: total ?? links.length, per_page: 25 } } }
                : { success: true, message: 'Đã thu hồi 2 liên kết, bỏ qua 1.' };
            return new Response(JSON.stringify(json), { headers: { 'Content-Type': 'application/json' } });
        }),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

const REVOKE = '/api/v1/manager/share-links/revoke';
const revokeCalls = () => calls.filter((c) => c.path === REVOKE).map((c) => c.body);

it.each(['admin', 'manager'])('lets a %s revoke one link', async (role) => {
    page.role = role;
    render(<ManagerShareLinks />);
    fireEvent.click(await screen.findByRole('button', { name: 'Thu hồi' }));
    const buttons = await screen.findAllByRole('button', { name: 'Thu hồi' });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() => expect(revokeCalls()).toEqual([{ ids: [4] }]));
    expect(await screen.findByText('Đã thu hồi 2 liên kết, bỏ qua 1.')).toBeTruthy();
});

it('revokes the selected links and clears the selection', async () => {
    links = [link, { ...link, id: 5 }, { ...link, id: 6, revoked_at: '2026-01-01T00:00:00Z' }];
    render(<ManagerShareLinks />);
    expect((await screen.findByLabelText<HTMLInputElement>('Chọn liên kết #6')).disabled).toBe(true);
    await waitFor(() => expect(screen.getByLabelText<HTMLInputElement>('Chọn liên kết #4').disabled).toBe(false));
    fireEvent.click(screen.getByLabelText('Chọn liên kết #4'));
    fireEvent.click(screen.getByLabelText('Chọn liên kết #5'));
    fireEvent.click(await screen.findByRole('button', { name: 'Thu hồi đã chọn (2)' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Thu hồi tất cả' }));
    await waitFor(() => expect(revokeCalls()).toEqual([{ ids: [4, 5] }]));
    // Biểu tượng đang tải có thể còn trong nhãn nút.
    expect(await screen.findByRole('button', { name: /Thu hồi đã chọn \(0\)$/ })).toBeTruthy();
});

it('clears the selection when a filter changes', async () => {
    render(<ManagerShareLinks />);
    const box = await screen.findByLabelText<HTMLInputElement>('Chọn liên kết #4');
    await waitFor(() => expect(box.disabled).toBe(false));
    fireEvent.click(box);
    await screen.findByRole('button', { name: 'Thu hồi đã chọn (1)' });
    fireEvent.click(screen.getByLabelText('Chỉ liên kết không có hạn'));
    expect(await screen.findByRole('button', { name: 'Thu hồi đã chọn (0)' })).toBeTruthy();
    await waitFor(() =>
        expect(calls.some((c) => decodeURIComponent(c.path).includes('filter[no_expiry]=true'))).toBe(true),
    );
});

it('clears the selection on a page change and leaves a page that no longer exists', async () => {
    total = 26;
    render(<ManagerShareLinks />);
    const box = await screen.findByLabelText<HTMLInputElement>('Chọn liên kết #4');
    await waitFor(() => expect(box.disabled).toBe(false));
    fireEvent.click(box);
    await screen.findByRole('button', { name: 'Thu hồi đã chọn (1)' });
    total = 25;
    fireEvent.click(screen.getByRole('button', { name: 'Page 2' }));
    expect(await screen.findByRole('button', { name: 'Thu hồi đã chọn (0)' })).toBeTruthy();
    const pages = () =>
        calls
            .filter((c) => c.path.startsWith('/api/v1/manager/share-links?'))
            .map((c) => new URLSearchParams(c.path.split('?')[1]).get('page'));
    await waitFor(() => expect(pages()).toEqual(['1', '2', '1']));
});

it('names the item and tells expired links from active ones', async () => {
    links = [
        { ...link, item_name: 'Hợp đồng.pdf', drive_name: 'Kinh doanh' },
        { ...link, id: 5, expires_at: '2020-01-01T00:00:00Z' },
    ];
    render(<ManagerShareLinks />);
    expect(await screen.findByText('Hợp đồng.pdf')).toBeTruthy();
    expect(screen.getByText('Kinh doanh')).toBeTruthy();
    expect(screen.getAllByText('Đang hoạt động')).toHaveLength(1);
    // Tiêu đề cột và nhãn trạng thái của liên kết #5.
    expect(screen.getAllByText('Hết hạn').length).toBeGreaterThan(1);
});

it('explains the empty list to a manager without a drive', async () => {
    page.role = 'manager';
    links = [];
    render(<ManagerShareLinks no_team />);
    expect(await screen.findByText(/Bạn chưa được giao drive nào/)).toBeTruthy();
});
