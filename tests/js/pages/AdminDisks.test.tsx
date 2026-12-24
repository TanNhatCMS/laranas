// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import AdminDisks from '@/pages/AdminDisks';

vi.mock('@/components/AdminShell', () => ({
    default: ({ actions, children }: { actions?: ReactNode; children: ReactNode }) => (
        <>
            {actions}
            {children}
        </>
    ),
}));
vi.mock('@/components/disks/PlacementRules', () => ({ default: () => null }));
vi.mock('@/components/disks/MigrationProgress', () => ({ default: () => null }));

interface Call {
    path: string;
    body: Record<string, unknown>;
}

let calls: Call[];
let tier: 'hot' | 'cold';

function disk(id: number, name: string, extra: Record<string, unknown> = {}) {
    return {
        id,
        name,
        driver: 'local',
        is_default: false,
        is_enabled: true,
        read_only: false,
        health: { status: 'online', message: null, checked_at: null },
        tier: 'hot',
        ...extra,
    };
}

beforeEach(() => {
    calls = [];
    tier = 'hot';
    vi.stubGlobal(
        'fetch',
        vi.fn(async (path: string, init: RequestInit) => {
            const body = JSON.parse(typeof init.body === 'string' ? init.body : '{}') as Record<string, unknown>;
            calls.push({ path, body });
            if (path === '/api/v1/admin/disks/tier') tier = body.tier as 'hot' | 'cold';
            const json =
                path === '/api/v1/admin/disks'
                    ? {
                          success: true,
                          data: { disks: [disk(1, 'Main', { is_default: true }), disk(2, 'Archive', { tier })] },
                      }
                    : { success: true, data: {} };
            return { ok: true, json: async () => json } as Response;
        }),
    );
});

afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
});

describe('AdminDisks add disk', () => {
    it('lists every connection kind and sends the typed connection details', async () => {
        render(<AdminDisks />);
        await screen.findByText('Archive');
        fireEvent.click(screen.getByRole('button', { name: 'Thêm ổ đĩa' }));

        const kind = (await screen.findByRole('combobox', { name: 'Loại kết nối' })) as HTMLSelectElement;
        const labels = Array.from(kind.options).map((o) => o.textContent);
        for (const label of ['Amazon S3', 'S3 Compatible', 'Cloudflare R2', 'iDrive e2', 'MinIO', 'RustFS']) {
            expect(labels).toContain(label);
        }
        expect(labels).toContain('NAS - WebDAV');
        expect(labels).toContain('NAS - SFTP');
        expect(labels).toContain('NAS - FTP');

        fireEvent.change(kind, { target: { value: 'rustfs' } });
        fireEvent.change(screen.getByPlaceholderText('Tên ổ đĩa'), { target: { value: 'RustFS 2' } });
        fireEvent.change(screen.getByRole('textbox', { name: 'Endpoint' }), {
            target: { value: 'http://127.0.0.1:9000' },
        });
        fireEvent.change(screen.getByRole('textbox', { name: 'Bucket' }), { target: { value: 'laranas' } });
        fireEvent.change(screen.getByRole('textbox', { name: 'Access key' }), { target: { value: 'ak' } });
        fireEvent.change(screen.getByLabelText('Secret key'), { target: { value: 'sk' } });
        fireEvent.change(screen.getByLabelText('Giới hạn upload (GB)'), { target: { value: '2' } });
        fireEvent.click(screen.getByRole('button', { name: 'Lưu' }));

        await waitFor(() => expect(calls.some((c) => c.path === '/api/v1/admin/disks/create')).toBe(true));
        expect(calls.find((c) => c.path === '/api/v1/admin/disks/create')?.body).toEqual({
            kind: 'rustfs',
            name: 'RustFS 2',
            read_only: false,
            quota_bytes: 2 * 1024 * 1024 * 1024,
            path_style: true,
            endpoint: 'http://127.0.0.1:9000',
            bucket: 'laranas',
            access_key: 'ak',
            secret_key: 'sk',
        });
    });

    async function openKind(kind: string) {
        render(<AdminDisks />);
        await screen.findByText('Archive');
        fireEvent.click(screen.getByRole('button', { name: 'Thêm ổ đĩa' }));
        fireEvent.change(await screen.findByRole('combobox', { name: 'Loại kết nối' }), {
            target: { value: kind },
        });
        fireEvent.change(screen.getByPlaceholderText('Tên ổ đĩa'), { target: { value: 'NAS' } });
    }

    async function submitted() {
        fireEvent.click(screen.getByRole('button', { name: 'Lưu' }));
        await waitFor(() => expect(calls.some((c) => c.path === '/api/v1/admin/disks/create')).toBe(true));
        return calls.find((c) => c.path === '/api/v1/admin/disks/create')?.body;
    }

    it('splits a pasted WebDAV address and sends the account', async () => {
        await openKind('webdav');
        fireEvent.change(screen.getByLabelText('Máy chủ'), {
            target: { value: 'http://nas.local:5005/kho%20chung' },
        });
        expect((screen.getByLabelText('Máy chủ') as HTMLInputElement).value).toBe('nas.local');
        screen.getByText(/HTTP gửi mật khẩu và dữ liệu không mã hóa/);
        fireEvent.change(screen.getByLabelText('Tên tài khoản'), { target: { value: 'nas' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: ' p w ' } });

        expect(await submitted()).toEqual({
            kind: 'webdav',
            name: 'NAS',
            read_only: false,
            quota_bytes: null,
            endpoint: 'http://nas.local:5005',
            root: '/kho chung',
            username: 'nas',
            password: ' p w ',
            timeout_secs: 30,
        });
    });

    it('sends no account for an anonymous WebDAV disk', async () => {
        await openKind('webdav');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'nas.example.com' } });
        fireEvent.click(screen.getByLabelText('Ẩn danh (không cần tài khoản)'));
        expect(screen.queryByLabelText('Mật khẩu')).toBeNull();

        const body = await submitted();
        expect(body).toMatchObject({ endpoint: 'https://nas.example.com', root: '' });
        expect(body).not.toHaveProperty('username');
        expect(body).not.toHaveProperty('password');
    });

    it('splits a pasted SFTP address and signs in with a password', async () => {
        await openKind('sftp');
        fireEvent.change(screen.getByLabelText('Máy chủ'), {
            target: { value: 'sftp://nas@nas.local:2222/kho%20chung' },
        });
        expect((screen.getByLabelText('Tên tài khoản') as HTMLInputElement).value).toBe('nas');
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: ' p w ' } });

        expect(await submitted()).toEqual({
            kind: 'sftp',
            name: 'NAS',
            read_only: false,
            quota_bytes: null,
            host: 'nas.local',
            port: 2222,
            root: '/kho chung',
            username: 'nas',
            password: ' p w ',
            known_hosts: 'add',
        });
    });

    it('sends only the key path for an SFTP disk that signs in with a key', async () => {
        await openKind('sftp');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'nas.local' } });
        fireEvent.change(screen.getByLabelText('Tên tài khoản'), { target: { value: 'nas' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'typed first' } });
        fireEvent.change(screen.getByLabelText('Cách đăng nhập'), { target: { value: 'key' } });
        expect(screen.queryByLabelText('Mật khẩu')).toBeNull();
        fireEvent.change(screen.getByLabelText('Đường dẫn tệp khóa'), { target: { value: '/etc/laranas/id' } });
        fireEvent.change(screen.getByLabelText('Kiểm tra khóa máy chủ'), { target: { value: 'accept' } });
        screen.getByText(/máy khác có thể giả làm máy chủ/);

        const body = await submitted();
        expect(body).toMatchObject({ host: 'nas.local', key_path: '/etc/laranas/id', known_hosts: 'accept' });
        expect(body).not.toHaveProperty('password');
        expect(body).not.toHaveProperty('port');
    });

    it('splits a pasted FTP address, warns that it is not encrypted and sends the account', async () => {
        await openKind('ftp');
        expect(screen.queryByText(/FTP gửi mật khẩu/)).toBeNull();
        fireEvent.change(screen.getByLabelText('Máy chủ'), {
            target: { value: 'ftp://nas@nas.local:2121/kho%20chung' },
        });
        screen.getByText(/FTP gửi mật khẩu và dữ liệu không mã hóa/);
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: ' p w ' } });

        expect(await submitted()).toEqual({
            kind: 'ftp',
            name: 'NAS',
            read_only: false,
            quota_bytes: null,
            host: 'nas.local',
            port: 2121,
            tls: false,
            root: '/kho chung',
            timeout_secs: 30,
            username: 'nas',
            password: ' p w ',
        });
    });

    it('uses FTPS by default and sends no account for an anonymous FTP disk', async () => {
        await openKind('ftp');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'nas.local' } });
        fireEvent.click(screen.getByLabelText('Ẩn danh (không cần tài khoản)'));

        const body = await submitted();
        expect(body).toMatchObject({ host: 'nas.local', tls: true, root: '' });
        expect(body).not.toHaveProperty('port');
        expect(body).not.toHaveProperty('username');
        expect(body).not.toHaveProperty('password');
    });
});

describe('AdminDisks tier', () => {
    it('turns a non-default disk into the cold tier and back', async () => {
        render(<AdminDisks />);
        await screen.findByText('Archive');
        expect(screen.getAllByRole('button', { name: 'Dùng làm tầng lạnh' })).toHaveLength(1);

        fireEvent.click(screen.getByRole('button', { name: 'Dùng làm tầng lạnh' }));
        await screen.findByText('Tầng lạnh');
        expect(calls.find((c) => c.path === '/api/v1/admin/disks/tier')?.body).toEqual({ disk_id: 2, tier: 'cold' });

        fireEvent.click(screen.getByRole('button', { name: 'Chuyển sang tầng nóng' }));
        await waitFor(() => expect(screen.queryByText('Tầng lạnh')).toBeNull());
        expect(calls.filter((c) => c.path === '/api/v1/admin/disks/tier').at(-1)?.body).toEqual({
            disk_id: 2,
            tier: 'hot',
        });
    });
});
