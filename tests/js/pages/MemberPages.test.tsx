// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import LoginHistory from '@/pages/member/LoginHistory';
import ShareLinks from '@/pages/member/ShareLinks';
import { stubAntdBrowserApis } from '../antdEnv';

vi.mock('@/components/AdminShell', () => ({
    default: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

beforeEach(stubAntdBrowserApis);
afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

it('shows the member share list with its status', async () => {
    vi.stubGlobal(
        'fetch',
        vi.fn(
            async () =>
                new Response(
                    JSON.stringify({
                        success: true,
                        data: {
                            share_links: {
                                data: [{ id: 9, shareable_type: 'file', role: 'viewer', block_download: false }],
                                total: 1,
                                per_page: 25,
                            },
                        },
                    }),
                ),
        ),
    );
    render(<ShareLinks />);
    expect(await screen.findByText('Đang hoạt động')).toBeTruthy();
    expect(screen.getByRole('columnheader', { name: 'Trạng thái' })).toBeTruthy();
});

it('highlights the login attempt from a signed link', async () => {
    vi.stubGlobal(
        'fetch',
        vi.fn(
            async () =>
                new Response(
                    JSON.stringify({
                        success: true,
                        data: { attempts: { data: [{ id: 42, user_id: 1, blocked: false }], total: 1, per_page: 25 } },
                    }),
                ),
        ),
    );
    render(<LoginHistory highlight_attempt={42} />);
    const cell = await screen.findByRole('cell', { name: '42' });
    expect(cell.closest('tr')?.getAttribute('data-highlighted')).toBe('true');
});
