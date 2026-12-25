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

let links: (typeof link)[];
let calls: { path: string; body: Record<string, unknown> }[];
const link = {
    id: 4,
    shareable_type: 'file',
    shareable_id: 1,
    role: 'viewer',
    block_download: false,
    created_by: 2,
    revoked_at: null,
    creator: { name: 'An', username: 'an' },
};

beforeEach(() => {
    stubAntdBrowserApis();
    calls = [];
    links = [link];
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit = {}) => {
            calls.push({ path, body: JSON.parse(typeof init.body === 'string' ? init.body : '{}') });
            const json = path.startsWith('/api/v1/manager/share-links')
                ? { success: true, data: { share_links: { data: links, total: links.length, per_page: 25 } } }
                : { success: true };
            return new Response(JSON.stringify(json), { headers: { 'Content-Type': 'application/json' } });
        }),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

it('lets an admin revoke someone else’s link', async () => {
    page.role = 'admin';
    render(<ManagerShareLinks />);
    fireEvent.click(await screen.findByRole('button', { name: 'Thu hồi' }));
    const buttons = await screen.findAllByRole('button', { name: 'Thu hồi' });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() => expect(calls.find((c) => c.path === '/api/v1/share-links/revoke')?.body).toEqual({ id: 4 }));
});

it('keeps the list read-only for a manager', async () => {
    page.role = 'manager';
    render(<ManagerShareLinks />);
    await screen.findByText('An (an)');
    expect(screen.queryByRole('button', { name: 'Thu hồi' })).toBeNull();
});

it('explains the empty list to a manager without a drive', async () => {
    page.role = 'manager';
    links = [];
    render(<ManagerShareLinks no_team />);
    expect(await screen.findByText(/Bạn chưa được giao drive nào/)).toBeTruthy();
});
