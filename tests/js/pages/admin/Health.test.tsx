// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import Health from '@/pages/admin/Health';
import { stubAntdBrowserApis } from '../../antdEnv';

vi.mock('@/components/AdminShell', () => ({ default: ({ children }: { children: ReactNode }) => <>{children}</> }));

beforeEach(stubAntdBrowserApis);
afterEach(cleanup);

it('lists refused access only for viewers who may read the audit log', () => {
    const base = { hits: 60, last_path: '/api/v1/getfile', last_at: '2026-12-30T10:00:00Z' };
    const view = render(<Health snapshot={null} optimizer_tools={[]} denials={null} />);
    expect(screen.queryByText(/Bị từ chối truy cập/)).toBeNull();
    view.rerender(
        <Health
            snapshot={null}
            optimizer_tools={[]}
            denials={[
                { ...base, user_id: 4, user_name: 'Vic', username: 'vic', network: '203.0.113.9' },
                { ...base, user_id: null, user_name: null, username: null, network: '2001:db8::' },
            ]}
        />,
    );
    expect(screen.getByRole('cell', { name: 'Vic (vic)' })).toBeTruthy();
    expect(screen.getByRole('cell', { name: 'Chưa đăng nhập' })).toBeTruthy();
    expect(screen.getByRole('cell', { name: '203.0.113.9' })).toBeTruthy();
});
