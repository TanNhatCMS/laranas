// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import SharedDrives, { memberRows } from '@/pages/admin/SharedDrives';
import { stubAntdBrowserApis } from '../../antdEnv';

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
    cleanup();
    vi.unstubAllGlobals();
});

it('shared drives orders members by role and creates a drive', async () => {
    const person = (id: number) => ({ id, name: `P${id}`, username: `p${id}` });
    expect(memberRows({ admin: [person(1)], editors: [person(2)], viewers: [person(3)] }).map((m) => m.role)).toEqual([
        'admin',
        'editor',
        'viewer',
    ]);

    responses['/api/v1/admin/shared-drives/list'] = {
        shared_drives: [
            { id: 9, name: 'Kế toán', root_folder_id: 20, used_bytes: 0, quota_bytes: 1024, file_count: 0 },
        ],
    };
    render(<SharedDrives />);
    expect(await screen.findByText('Kế toán')).toBeTruthy();

    fireEvent.change(screen.getByLabelText('Tên drive mới'), { target: { value: 'Nhân sự' } });
    fireEvent.click(screen.getByRole('button', { name: 'Tạo drive' }));
    await waitFor(() =>
        expect(calls.find((c) => c.path === '/api/v1/admin/shared-drives/create')?.body).toEqual({ name: 'Nhân sự' }),
    );
});
