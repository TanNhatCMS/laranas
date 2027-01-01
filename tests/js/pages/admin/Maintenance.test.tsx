// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import Maintenance, { reportText } from '@/pages/admin/Maintenance';
import { stubAntdBrowserApis } from '../../antdEnv';

// `auth` mặc định là admin; test quyền đổi nó trước khi render.
const page = vi.hoisted(() => ({ auth: { role: 'admin', permissions: [] as string[] } }));
vi.mock('@inertiajs/react', () => ({ usePage: () => ({ props: { auth: page.auth }, url: '/admin/maintenance' }) }));
vi.mock('@/components/AdminShell', () => ({
    default: ({ children, actions }: { children: ReactNode; actions?: ReactNode }) => (
        <>
            {actions}
            {children}
        </>
    ),
}));

let calls: { path: string; body: Record<string, unknown> }[];
let responses: Record<string, unknown>;

beforeEach(() => {
    stubAntdBrowserApis();
    calls = [];
    responses = {};
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit = {}) => {
            const body = JSON.parse(typeof init.body === 'string' ? init.body : '{}') as Record<string, unknown>;
            calls.push({ path, body });
            const data = responses[path];
            return new Response(JSON.stringify({ success: true, ...(data === undefined ? {} : { data }) }), {
                headers: { 'Content-Type': 'application/json' },
            });
        }),
    );
});

afterEach(() => {
    page.auth = { role: 'admin', permissions: [] };
    cleanup();
    vi.unstubAllGlobals();
});

it('maintenance summarises runs and queues a task', async () => {
    const run = {
        id: 5,
        task: 'chunks:gc',
        succeeded: true,
        report: { deleted_blobs: 4, expired_negotiations: 1 },
        error: null,
        started_at: '2026-12-24T01:00:00Z',
        finished_at: '2026-12-24T01:00:05Z',
    };
    expect(reportText(run)).toBe('4 chunk đã xóa, 1 phiên tải hết hạn');
    expect(reportText({ ...run, succeeded: false, error: 'hỏng' })).toBe('hỏng');

    responses['/api/v1/admin/maintenance/runs'] = {
        tasks: ['chunks:gc', 'chunks:reconcile', 'chunks:tier'],
        latest: { 'chunks:gc': run, 'chunks:reconcile': null, 'chunks:tier': null },
        runs: [run],
    };
    render(<Maintenance />);
    expect(await screen.findByText('4 chunk đã xóa, 1 phiên tải hết hạn')).toBeTruthy();

    fireEvent.click(screen.getAllByRole('button', { name: 'Chạy ngay' })[0]);
    fireEvent.click(await screen.findByRole('button', { name: 'Chạy' }));
    await waitFor(() =>
        expect(calls.find((c) => c.path === '/api/v1/admin/maintenance/runs/create')?.body).toEqual({
            task: 'chunks:gc',
        }),
    );
});

it('maintenance hides the run button without maintenance.run', async () => {
    page.auth = { role: 'member', permissions: ['maintenance.view'] };
    responses['/api/v1/admin/maintenance/runs'] = { tasks: ['chunks:gc'], latest: {}, runs: [] };
    render(<Maintenance />);
    expect(await screen.findByText('Dọn chunk mồ côi')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Chạy ngay' })).toBeNull();
});
