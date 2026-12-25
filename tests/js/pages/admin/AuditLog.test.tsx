// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import AuditLog, { subjectLabel, type AuditEntry } from '@/pages/admin/AuditLog';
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

const entry: AuditEntry = {
    id: 1,
    action: 'role_changed',
    subject_type: null,
    subject_model: 'App\\Models\\User',
    subject_id: 7,
    causer: { id: 1, name: 'Admin', username: 'admin' },
    properties: { old: 'member', new: 'manager' },
    created_at: '2026-12-24T10:00:00Z',
};

it('names audit subjects in Vietnamese', () => {
    expect(subjectLabel(entry)).toBe('Người dùng #7');
    expect(subjectLabel({ ...entry, subject_type: 'file', subject_id: 3 })).toBe('Tệp #3');
    expect(subjectLabel({ ...entry, subject_id: null })).toBe('—');
});

it('audit log lists entries and filters by action', async () => {
    responses['/api/v1/admin/audit-log'] = { activities: [entry], page: 1, per_page: 50, has_more: false };
    responses['/api/v1/admin/list-user'] = { users: [{ id: 1, name: 'Admin', username: 'admin' }] };
    render(<AuditLog />);

    expect(await screen.findByRole('cell', { name: 'Đổi vai trò' })).toBeTruthy();
    expect(screen.getByRole('cell', { name: 'Admin (admin)' })).toBeTruthy();
    fireEvent.mouseDown(screen.getByLabelText('Hành động'));
    fireEvent.click(await screen.findByText('Tạo mới'));
    await waitFor(() =>
        expect(calls.filter((c) => c.path === '/api/v1/admin/audit-log').at(-1)?.body).toEqual({
            page: 1,
            per_page: 50,
            action: 'created',
        }),
    );
});
