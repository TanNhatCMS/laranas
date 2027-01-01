// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';
import RedirectRules from '@/pages/admin/RedirectRules';
import { stubAntdBrowserApis } from '../../antdEnv';

// `auth` mặc định là admin; test quyền đổi nó trước khi render.
const page = vi.hoisted(() => ({ auth: { role: 'admin', permissions: [] as string[] } }));
vi.mock('@inertiajs/react', () => ({ usePage: () => ({ props: { auth: page.auth }, url: '/admin/redirect-rules' }) }));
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

it('redirect rules shows the empty state', async () => {
    responses['/api/v1/admin/redirect-rules'] = { rules: [] };
    render(<RedirectRules />);
    expect(await screen.findByText('Chưa có quy tắc chuyển hướng nào.')).toBeTruthy();
});

it('keeps the dialog open and shows a validation error from the server', async () => {
    vi.stubGlobal(
        'fetch',
        vi.fn(
            async (path: string) =>
                new Response(
                    JSON.stringify(
                        path.endsWith('/create')
                            ? { success: false, message: 'Đường dẫn cũ đã có quy tắc.' }
                            : { success: true, data: { rules: [] } },
                    ),
                    { status: path.endsWith('/create') ? 400 : 200 },
                ),
        ),
    );
    render(<RedirectRules />);
    await screen.findByText('Chưa có quy tắc chuyển hướng nào.');
    fireEvent.click(screen.getByRole('button', { name: 'Thêm quy tắc' }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.change(within(dialog).getByLabelText('Đường dẫn cũ'), { target: { value: '/old' } });
    fireEvent.change(within(dialog).getByLabelText('Đường dẫn mới'), { target: { value: '/new' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Tạo quy tắc' }));
    expect(await within(dialog).findByText('Đường dẫn cũ đã có quy tắc.')).toBeTruthy();
});

it('creates, edits and deletes redirect rules', async () => {
    responses['/api/v1/admin/redirect-rules'] = { rules: [{ id: 7, from: '/cu', to: '/moi', status: 301 }] };
    render(<RedirectRules />);
    await screen.findByText('/cu');

    fireEvent.click(screen.getByRole('button', { name: 'Thêm quy tắc' }));
    const create = await screen.findByRole('dialog');
    fireEvent.change(within(create).getByLabelText('Đường dẫn cũ'), { target: { value: '/cu-2' } });
    fireEvent.change(within(create).getByLabelText('Đường dẫn mới'), { target: { value: '/moi-2' } });
    fireEvent.click(within(create).getByRole('button', { name: 'Tạo quy tắc' }));
    await waitFor(() =>
        expect(calls.find((call) => call.path.endsWith('/create'))?.body).toEqual({
            from: '/cu-2',
            to: '/moi-2',
            status: 301,
        }),
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Sửa' }));
    const edit = await screen.findByRole('dialog');
    fireEvent.change(within(edit).getByLabelText('Đường dẫn mới'), { target: { value: '/khac' } });
    fireEvent.click(within(edit).getByRole('button', { name: 'Lưu thay đổi' }));
    await waitFor(() =>
        expect(calls.find((call) => call.path.endsWith('/update'))?.body).toEqual({
            id: 7,
            from: '/cu',
            to: '/khac',
            status: 301,
        }),
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Xóa' }));
    await screen.findByText('Xóa quy tắc chuyển hướng từ "/cu"?');
    const buttons = screen.getAllByRole('button', { name: 'Xóa' });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() => expect(calls.find((call) => call.path.endsWith('/delete'))?.body).toEqual({ id: 7 }));
}, 15_000);

it('redirect rules is read-only without redirects.manage', async () => {
    page.auth = { role: 'member', permissions: ['redirects.view'] };
    responses['/api/v1/admin/redirect-rules'] = { rules: [{ id: 1, from: '/cu', to: '/moi', status: 301 }] };
    render(<RedirectRules />);
    expect(await screen.findByText('/cu')).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
});
