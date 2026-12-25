// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import LoginAttempts from '@/pages/manager/LoginAttempts';
import { stubAntdBrowserApis } from '../../antdEnv';

const page = vi.hoisted(() => ({ role: 'manager' as string }));

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { auth: { user: null, role: page.role } }, url: '/manager/login-attempts' }),
}));
vi.mock('@/components/AdminShell', () => ({
    default: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

beforeEach(() => {
    stubAntdBrowserApis();
    vi.stubGlobal(
        'fetch',
        vi.fn(
            async () =>
                new Response(
                    JSON.stringify({ success: true, data: { attempts: { data: [], total: 0, per_page: 25 } } }),
                    { headers: { 'Content-Type': 'application/json' } },
                ),
        ),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

it('shows the IP column to an admin only', async () => {
    page.role = 'manager';
    render(<LoginAttempts />);
    await screen.findByText('Chưa có lần đăng nhập nào.');
    expect(screen.queryByRole('columnheader', { name: 'Địa chỉ IP' })).toBeNull();
    cleanup();

    page.role = 'admin';
    render(<LoginAttempts />);
    expect(await screen.findByRole('columnheader', { name: 'Địa chỉ IP' })).toBeTruthy();
});

it('explains the empty list to a manager without a drive', async () => {
    page.role = 'manager';
    render(<LoginAttempts no_team />);
    expect(await screen.findByText(/Bạn chưa được giao drive nào/)).toBeTruthy();
});
