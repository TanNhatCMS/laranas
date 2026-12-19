// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import AdminDashboard from '@/pages/admin/Dashboard';
import MemberDashboard from '@/pages/member/Dashboard';
import { stubAntdBrowserApis } from '../antdEnv';

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    Link: ({ href, children }: { href: string; children: ReactNode }) => <a href={href}>{children}</a>,
    router: { visit: vi.fn() },
    usePage: () => ({ props: { auth: { user: { id: 1, name: 'An', username: 'an' }, role: 'member' } }, url: '/' }),
}));
vi.mock('@/components/AdminShell', () => ({
    default: ({ title, actions, children }: { title: string; actions?: ReactNode; children: ReactNode }) => (
        <>
            <h1>{title}</h1>
            {actions}
            {children}
        </>
    ),
}));

beforeAll(stubAntdBrowserApis);

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

function serve(widgets: Record<string, unknown>) {
    const fetch = vi.fn(
        async () =>
            ({ ok: true, json: async () => ({ success: true, data: { role: 'member', widgets } }) }) as Response,
    );
    vi.stubGlobal('fetch', fetch);
    return fetch;
}

const storage = { used_bytes: 1024, quota_bytes: 4096, file_count: 3, by_type: [{ type: 'image', count: 3 }] };

describe('role dashboards', () => {
    it('loads the widgets from POST /api/v1/dashboard and renders them', async () => {
        const fetch = serve({
            storage: { data: storage },
            recent: { data: { total: 1, items: [{ id: 7, name: 'photo.png', item_type: 'file', location: 'Ảnh' }] } },
        });
        render(<MemberDashboard />);
        expect(await screen.findByRole('region', { name: 'Dung lượng' })).toBeTruthy();
        expect(screen.getByText('photo.png')).toBeTruthy();
        expect(fetch).toHaveBeenCalledWith('/api/v1/dashboard', expect.objectContaining({ method: 'POST' }));
    });

    it('warns when the quota is nearly full', async () => {
        serve({ storage: { data: { ...storage, used_bytes: 4000 } } });
        render(<MemberDashboard />);
        expect(await screen.findByText('Dung lượng sắp đầy')).toBeTruthy();
    });

    it('shows a failed widget as its own error and keeps the others', async () => {
        serve({
            security: { error: 'Không tải được mục này.' },
            users: { data: { total: 10, active_30d: 4, by_role: { admin: 1, manager: 2, member: 7 } } },
            unknown_widget: { data: {} },
        });
        render(<AdminDashboard />);
        const security = await screen.findByRole('region', { name: 'Bảo mật' });
        expect(security.textContent).toContain('Không tải được mục này.');
        expect(screen.getByRole('region', { name: 'Người dùng' }).textContent).toContain('10');
        expect(screen.queryAllByRole('region')).toHaveLength(2);
    });
});
