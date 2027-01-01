// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vite-plus/test';
import AdminDisks from '@/pages/AdminDisks';
import { stubAntdBrowserApis } from '../antdEnv';

// `auth` mặc định là admin; test quyền đổi nó trước khi render.
const page = vi.hoisted(() => ({ auth: { role: 'admin', permissions: [] as string[] } }));
vi.mock('@inertiajs/react', () => ({ usePage: () => ({ props: { auth: page.auth }, url: '/admin/disks' }) }));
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
    stubAntdBrowserApis();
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
    page.auth = { role: 'admin', permissions: [] };
    cleanup();
    vi.unstubAllGlobals();
});

describe('AdminDisks add disk', () => {
    it('lists every connection kind and sends the typed connection details', async () => {
        render(<AdminDisks />);
        await screen.findByText('Archive');
        fireEvent.click(screen.getByRole('button', { name: 'Thêm ổ đĩa' }));

        const picker = () => within(screen.getByRole('radiogroup', { name: 'Lưu trữ' }));
        const labels = () =>
            picker()
                .getAllByRole('radio')
                .map((radio) => radio.closest('label')?.textContent?.trim());
        await screen.findByRole('radio', { name: 'Amazon S3' });
        expect(labels()).toEqual(['Amazon S3', 'S3 Compatible', 'Cloudflare R2', 'IDrive e2', 'RustFS']);
        fireEvent.click(screen.getByRole('button', { name: 'NAS' }));
        expect(labels()).toEqual(['WebDAV', 'SFTP', 'FTP']);
        expect(screen.getByLabelText('Máy chủ')).toBeTruthy();
        expect(screen.queryByLabelText('Bucket')).toBeNull();
        fireEvent.click(screen.getByRole('button', { name: 'Máy chủ' }));
        expect(labels()).toEqual(['Thư mục trên máy chủ']);

        fireEvent.click(screen.getByRole('button', { name: 'Cloud' }));
        fireEvent.click(screen.getByRole('radio', { name: 'RustFS' }));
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

    async function openStorage(label: string) {
        render(<AdminDisks />);
        await screen.findByText('Archive');
        fireEvent.click(screen.getByRole('button', { name: 'Thêm ổ đĩa' }));
        fireEvent.click(await screen.findByRole('button', { name: 'NAS' }));
        fireEvent.click(screen.getByRole('radio', { name: label }));
        fireEvent.change(screen.getByPlaceholderText('Tên ổ đĩa'), { target: { value: 'NAS' } });
    }

    async function submitted() {
        fireEvent.click(screen.getByRole('button', { name: 'Lưu' }));
        await waitFor(() => expect(calls.some((c) => c.path === '/api/v1/admin/disks/create')).toBe(true));
        return calls.find((c) => c.path === '/api/v1/admin/disks/create')?.body;
    }

    it('splits a pasted WebDAV address and sends the account', async () => {
        await openStorage('WebDAV');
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
        await openStorage('WebDAV');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'nas.example.com' } });
        fireEvent.click(screen.getByLabelText('Ẩn danh (không cần tài khoản)'));
        expect(document.querySelector('input[aria-label="Mật khẩu"]')).toBeNull();

        const body = await submitted();
        expect(body).toMatchObject({ endpoint: 'https://nas.example.com', root: '' });
        expect(body).not.toHaveProperty('username');
        expect(body).not.toHaveProperty('password');
    });

    it('sends the TLS version and proxy', async () => {
        await openStorage('WebDAV');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'cloud.example.com' } });
        fireEvent.change(screen.getByLabelText('Tên tài khoản'), { target: { value: 'lan' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'pw' } });
        fireEvent.mouseDown(screen.getByLabelText('TLS/SSL'));
        fireEvent.click(await screen.findByText('Chỉ TLS 1.3'));
        fireEvent.click(screen.getByLabelText('Kết nối qua proxy'));
        fireEvent.change(screen.getByLabelText('Địa chỉ proxy'), { target: { value: 'http://proxy.local:3128' } });

        expect(await submitted()).toMatchObject({
            endpoint: 'https://cloud.example.com',
            tls_version: '1.3',
            proxy: 'http://proxy.local:3128',
        });
    });

    it('offers the fingerprint of an untrusted certificate and sends it only once accepted', async () => {
        const fingerprint = Array.from({ length: 32 }, () => 'AB').join(':');
        const answer = globalThis.fetch;
        vi.stubGlobal('fetch', async (path: string, init: RequestInit) => {
            const response = await answer(path, init);
            const pinned = calls.at(-1)?.body.cert_sha256 === fingerprint;
            if (path !== '/api/v1/admin/disks/create' || pinned) return response;
            const json = { success: false, message: `Chứng chỉ không được tin cậy: ${fingerprint}` };
            return { ok: false, status: 400, json: async () => json } as Response;
        });
        await openStorage('WebDAV');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'nas.local' } });
        fireEvent.click(screen.getByLabelText('Ẩn danh (không cần tài khoản)'));

        expect(await submitted()).not.toHaveProperty('cert_sha256');
        fireEvent.click(await screen.findByRole('button', { name: 'Tôi đã so với NAS, dùng vân tay này' }));
        expect((screen.getByLabelText('Vân tay chứng chỉ (SHA-256)') as HTMLInputElement).value).toBe(fingerprint);

        calls = [];
        expect(await submitted()).toMatchObject({ cert_sha256: fingerprint });
    });

    it('asks the server to remember the certificate instead of a typed fingerprint', async () => {
        await openStorage('WebDAV');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'nas.local' } });
        fireEvent.click(screen.getByLabelText('Ẩn danh (không cần tài khoản)'));
        fireEvent.change(screen.getByLabelText('Vân tay chứng chỉ (SHA-256)'), { target: { value: 'old' } });
        fireEvent.click(screen.getByLabelText('Tự ghi nhớ chứng chỉ ở lần kết nối đầu'));
        expect(screen.queryByLabelText('Vân tay chứng chỉ (SHA-256)')).toBeNull();

        const body = await submitted();
        expect(body).toMatchObject({ trust_first_certificate: true });
        expect(body).not.toHaveProperty('cert_sha256');
    });

    it('splits a pasted SFTP address and signs in with a password', async () => {
        await openStorage('SFTP');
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
        await openStorage('SFTP');
        fireEvent.change(screen.getByLabelText('Máy chủ'), { target: { value: 'nas.local' } });
        fireEvent.change(screen.getByLabelText('Tên tài khoản'), { target: { value: 'nas' } });
        fireEvent.change(screen.getByLabelText('Mật khẩu'), { target: { value: 'typed first' } });
        fireEvent.mouseDown(screen.getByLabelText('Cách đăng nhập'));
        fireEvent.click(await screen.findByText('Khóa riêng SSH'));
        expect(document.querySelector('input[aria-label="Mật khẩu"]')).toBeNull();
        fireEvent.change(screen.getByLabelText('Đường dẫn tệp khóa'), { target: { value: '/etc/laranas/id' } });
        fireEvent.mouseDown(screen.getByLabelText('Kiểm tra khóa máy chủ'));
        fireEvent.click(await screen.findByText('Không kiểm tra'));
        screen.getByText(/máy khác có thể giả làm máy chủ/);

        const body = await submitted();
        expect(body).toMatchObject({ host: 'nas.local', key_path: '/etc/laranas/id', known_hosts: 'accept' });
        expect(body).not.toHaveProperty('password');
        expect(body).not.toHaveProperty('port');
    });

    it('splits a pasted FTP address, warns that it is not encrypted and sends the account', async () => {
        await openStorage('FTP');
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
        await openStorage('FTP');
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

it('shows disks read-only to a disks.view holder', async () => {
    page.auth = { role: 'member', permissions: ['disks.view'] };
    render(<AdminDisks />);
    expect(await screen.findByText('Archive')).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.queryByText('Quản lý dữ liệu')).toBeNull();
});
