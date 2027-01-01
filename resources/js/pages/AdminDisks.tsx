import { CloudServerOutlined, DatabaseOutlined, HddOutlined, PlusOutlined } from '@ant-design/icons';
import {
    Alert,
    Button,
    Card,
    Checkbox,
    Empty,
    Input,
    Progress,
    Radio,
    Select,
    Statistic,
    Tabs,
    Tag,
    Typography,
} from 'antd';
import { useCallback, useEffect, useState } from 'react';
import MigrationProgress from '../components/disks/MigrationProgress';
import DiskFolders from '../components/disks/DiskFolders';
import DiskIndexes from '../components/disks/DiskIndexes';
import PlacementRules from '../components/disks/PlacementRules';
import StoragePicker from '../components/disks/StoragePicker';
import Spinner from '../components/Spinner';
import AdminShell from '../components/AdminShell';
import { useAccess } from '../lib/access';
import { apiPost, convertBytes } from '../lib/api';
import type {
    DiskDriver,
    DiskHealthStatus,
    DiskRescanReport,
    DiskUsageInfo,
    DiskUsageLevel,
    StorageDisk,
} from '../types/models';

/** `storage_disks.tier`: the chunk tier job moves old version chunks to a `cold` disk. */
type DiskTier = 'hot' | 'cold';

function tierOf(disk: StorageDisk): DiskTier {
    return (disk as StorageDisk & { tier?: DiskTier }).tier === 'cold' ? 'cold' : 'hot';
}

const HTTP_MESSAGES: Record<string, string> = {
    'HTTP 400': 'Dữ liệu không hợp lệ.',
    'HTTP 409': 'Thao tác xung đột với trạng thái hiện tại của ổ đĩa.',
    'HTTP 503': 'Ổ đĩa tạm thời không khả dụng.',
    'HTTP 507': 'Ổ đĩa không đủ dung lượng.',
};

function errorText(err: unknown, fallback: string): string {
    if (err instanceof Error) return HTTP_MESSAGES[err.message] ?? err.message;
    return fallback;
}

/** Giong `disk_usage::classify`: red khi free < 5%, yellow khi free < 10%. */
function classifyUsage(total: number, free: number): DiskUsageLevel {
    if (total === 0) return 'ok';
    const f = Math.min(free, total) * 100;
    if (f < total * 5) return 'red';
    if (f < total * 10) return 'yellow';
    return 'ok';
}

const HEALTH_LABEL: Record<DiskHealthStatus, { text: string; tone: string }> = {
    online: { text: 'Hoạt động', tone: 'success' },
    degraded: { text: 'Suy giảm', tone: 'warning' },
    offline: { text: 'Ngoại tuyến', tone: 'danger' },
};

function UsageBar({ disk }: { disk: StorageDisk }) {
    const usage: DiskUsageInfo | undefined = disk.usage;
    if (!usage || usage.total === null || usage.free === null || usage.total === 0) {
        return (
            <Typography.Text type="secondary">
                {usage
                    ? `Đã dùng ${convertBytes(usage.used)} · Chưa rõ tổng dung lượng`
                    : 'Chưa có dữ liệu dung lượng.'}
            </Typography.Text>
        );
    }
    const usedBytes = Math.max(usage.total - usage.free, 0);
    const percent = Math.min(100, Math.round((usedBytes / usage.total) * 100));
    const level = disk.driver === 'local' ? classifyUsage(usage.total, usage.free) : 'ok';
    const color = level === 'red' ? '#ff4d4f' : level === 'yellow' ? '#faad14' : '#1677ff';
    return (
        <div>
            <Progress percent={percent} showInfo={false} strokeColor={color} aria-label={`Dung lượng ${disk.name}`} />
            <p className="mt-1 text-xs text-gray-600">
                {percent}% đã dùng — {convertBytes(usedBytes)} / {convertBytes(usage.total)} ({usage.files_count} tệp)
            </p>
            {level === 'red' && (
                <p className="mt-1 rounded bg-red-50 px-2 py-1 text-xs text-red-700">
                    Cảnh báo đỏ: dung lượng trống dưới 5%.
                </p>
            )}
            {level === 'yellow' && (
                <p className="mt-1 rounded bg-yellow-50 px-2 py-1 text-xs text-yellow-800">
                    Cảnh báo vàng: dung lượng trống dưới 10%.
                </p>
            )}
        </div>
    );
}

/** Nguon o dia khai bao trong cau hinh he thong (`DISK_SOURCES`, `AWS_*`); khong co khoa bi mat. */
export interface DiskSource {
    key: string;
    label: string;
    kind: string;
    driver: DiskDriver;
    endpoint: string | null;
    bucket: string | null;
    region: string;
    mount_path: string | null;
    host?: string | null;
    root?: string | null;
    capacity_api: boolean;
}

export const SOURCE_KIND_LABEL: Record<string, string> = {
    local: 'Local',
    amazon_s3: 'Amazon S3',
    s3_compatible: 'S3 Compatible',
    r2: 'Cloudflare R2',
    idrive_e2: 'iDrive e2',
    minio: 'MinIO',
    rustfs: 'RustFS',
    webdav: 'NAS - WebDAV',
    sftp: 'NAS - SFTP',
    ftp: 'NAS - FTP',
};

/** Goi y endpoint theo loai, de nguoi dung biet can nhap gi. */
const ENDPOINT_HINT: Record<string, string> = {
    s3_compatible: 'https://s3.example.com',
    r2: 'Để trống nếu đã nhập Account ID',
    idrive_e2: 'https://xxxx.yy.idrivee2-N.com (endpoint riêng của tài khoản)',
    rustfs: 'http://127.0.0.1:9000',
};

const GIB = 1024 * 1024 * 1024;

interface DiskForm {
    id: number | null;
    name: string;
    driver: DiskDriver;
    /** `manual` nhap thong tin ket noi; `source` chon nguon da khai bao trong cau hinh he thong. */
    mode: 'manual' | 'source';
    kind: string;
    source: string;
    read_only: boolean;
    is_enabled: boolean;
    mount_path: string;
    endpoint: string;
    bucket: string;
    region: string;
    path_style: boolean;
    access_key: string;
    secret_key: string;
    account_id: string;
    api_token: string;
    /** WebDAV, SFTP, FTP: dia chi tach thanh giao thuc, may chu, cong va duong dan. */
    https: boolean;
    host: string;
    port: string;
    root: string;
    username: string;
    password: string;
    anonymous: boolean;
    timeout_secs: string;
    /** WebDAV: rong = tu chon. */
    tls_version: '' | '1.2' | '1.3';
    /** Van tay SHA-256 cua chung chi tu ky; rong = chung chi phai hop le. */
    cert_sha256: string;
    /** Tin chung chi may chu dua ra luc tao o, thay cho nhap van tay. */
    trust_first_certificate: boolean;
    use_proxy: boolean;
    proxy: string;
    /** FTP: `true` = FTPS (TLS), `false` = FTP khong ma hoa. */
    tls: boolean;
    /** SFTP: dang nhap bang mat khau hoac tep khoa rieng tren may chu LaraNAS. */
    auth: 'password' | 'key';
    key_path: string;
    known_hosts: 'strict' | 'add' | 'accept';
    /** Gioi han upload, GiB; chuoi rong = khong gioi han. */
    quota_gb: string;
}

type SetField = <K extends keyof DiskForm>(key: K, value: DiskForm[K]) => void;

const EMPTY_FORM: DiskForm = {
    id: null,
    name: '',
    driver: 'local',
    mode: 'manual',
    kind: 'amazon_s3',
    source: '',
    read_only: false,
    is_enabled: true,
    mount_path: '',
    endpoint: '',
    bucket: '',
    region: '',
    path_style: false,
    access_key: '',
    secret_key: '',
    account_id: '',
    api_token: '',
    https: true,
    host: '',
    port: '',
    root: '',
    username: '',
    password: '',
    anonymous: false,
    timeout_secs: '30',
    tls_version: '',
    cert_sha256: '',
    trust_first_certificate: false,
    use_proxy: false,
    proxy: '',
    tls: true,
    auth: 'password',
    key_path: '',
    known_hosts: 'add',
    quota_gb: '',
};

/** Tach dia chi day du (dan tu trinh duyet hoac trang cai dat NAS) vao tung o; `null` neu khong phai URL. */
function splitAddress(value: string): Pick<DiskForm, 'https' | 'host' | 'port' | 'root'> | null {
    if (!/^https?:\/\/./i.test(value.trim())) return null;
    try {
        const url = new URL(value.trim());
        return {
            https: url.protocol === 'https:',
            host: url.hostname,
            port: url.port,
            root: url.pathname === '/' ? '' : decodeURIComponent(url.pathname),
        };
    } catch {
        return null;
    }
}

function certificateBody(form: DiskForm): Record<string, unknown> {
    if (!form.https) return {};
    if (form.trust_first_certificate) return { trust_first_certificate: true };
    const fingerprint = form.cert_sha256.trim();
    return fingerprint ? { cert_sha256: fingerprint } : {};
}

function webdavBody(form: DiskForm): Record<string, unknown> {
    const port = form.port.trim();
    return {
        kind: 'webdav',
        endpoint: `${form.https ? 'https' : 'http'}://${form.host.trim()}${port ? `:${port}` : ''}`,
        root: form.root.trim(),
        timeout_secs: Number(form.timeout_secs),
        ...(form.https && form.tls_version ? { tls_version: form.tls_version } : {}),
        ...certificateBody(form),
        ...(form.use_proxy ? { proxy: form.proxy.trim() } : {}),
        ...(form.anonymous ? {} : { username: form.username.trim(), password: form.password }),
    };
}

/** Tach dia chi `giao-thuc://tai-khoan@may-chu:cong/duong-dan`; `null` neu khong phai giao thuc trong `schemes`. */
function splitAccountAddress(
    value: string,
    schemes: string[],
): (Pick<DiskForm, 'host' | 'port' | 'root' | 'username'> & { scheme: string }) | null {
    const scheme = /^(\w+):\/\/./.exec(value.trim())?.[1].toLowerCase();
    if (!scheme || !schemes.includes(scheme)) return null;
    try {
        const url = new URL(value.trim());
        return {
            host: url.hostname,
            port: url.port,
            root: url.pathname === '/' ? '' : decodeURIComponent(url.pathname),
            username: decodeURIComponent(url.username),
            scheme,
        };
    } catch {
        return null;
    }
}

function sftpBody(form: DiskForm): Record<string, unknown> {
    const port = form.port.trim();
    return {
        kind: 'sftp',
        host: form.host.trim(),
        ...(port ? { port: Number(port) } : {}),
        root: form.root.trim(),
        username: form.username.trim(),
        ...(form.auth === 'key' ? { key_path: form.key_path.trim() } : { password: form.password }),
        known_hosts: form.known_hosts,
    };
}

function ftpBody(form: DiskForm): Record<string, unknown> {
    const port = form.port.trim();
    return {
        kind: 'ftp',
        host: form.host.trim(),
        ...(port ? { port: Number(port) } : {}),
        tls: form.tls,
        root: form.root.trim(),
        timeout_secs: Number(form.timeout_secs),
        ...(form.anonymous ? {} : { username: form.username.trim(), password: form.password }),
    };
}

/** Than yeu cau tao o dia theo che do dang chon; truong rong duoc bo de backend dung mac dinh theo loai. */
function createBody(form: DiskForm): Record<string, unknown> {
    const base: Record<string, unknown> = {
        name: form.name,
        read_only: form.read_only,
        quota_bytes: quotaBytes(form.quota_gb),
    };
    if (form.mode === 'source') return { ...base, source: form.source };
    if (form.kind === 'local') return { ...base, kind: 'local', mount_path: form.mount_path };
    if (form.kind === 'webdav') return { ...base, ...webdavBody(form) };
    if (form.kind === 'sftp') return { ...base, ...sftpBody(form) };
    if (form.kind === 'ftp') return { ...base, ...ftpBody(form) };
    const fields: Record<string, unknown> = {
        endpoint: form.endpoint,
        bucket: form.bucket,
        region: form.region,
        access_key: form.access_key,
        secret_key: form.secret_key,
        account_id: form.account_id,
        api_token: form.api_token,
    };
    const filled = Object.fromEntries(Object.entries(fields).filter(([, v]) => v !== ''));
    return { ...base, kind: form.kind, path_style: form.path_style, ...filled };
}

function quotaBytes(quotaGb: string): number | null {
    const value = Number.parseFloat(quotaGb);
    return Number.isFinite(value) && value > 0 ? Math.round(value * GIB) : null;
}

function quotaOf(disk: StorageDisk): number | null {
    return (disk as StorageDisk & { quota_bytes?: number | null }).quota_bytes ?? null;
}

function QuotaLine({ disk }: { disk: StorageDisk }) {
    const quota = quotaOf(disk);
    if (!quota) return null;
    const stored = (disk as StorageDisk & { stored_bytes?: number }).stored_bytes ?? 0;
    const over = stored >= quota;
    return (
        <p className={`mt-1 text-xs ${over ? 'text-red-700' : 'text-gray-600'}`}>
            Giới hạn upload: {convertBytes(stored)} / {convertBytes(quota)}
            {over && ' (đã đạt giới hạn)'}
        </p>
    );
}

const inputCls = 'soft-input';

/** Van tay SHA-256 trong thong bao loi khi may chu dung chung chi khong duoc tin cay. */
function reportedFingerprint(error: string): string | null {
    return /(?:[0-9A-F]{2}:){31}[0-9A-F]{2}/.exec(error)?.[0] ?? null;
}

function sourceAddress(source: DiskSource): string {
    if (source.driver === 'local') return `Thư mục: ${source.mount_path ?? '—'}`;
    if (['webdav', 'sftp', 'ftp'].includes(source.driver)) {
        return `Máy chủ ${source.endpoint ?? source.host ?? '—'}${source.root ? ` · Đường dẫn ${source.root}` : ''}`;
    }
    return `Bucket ${source.bucket ?? '—'} tại ${source.endpoint ?? 'Amazon S3'} (${source.region})`;
}

function SourcePicker({
    sources,
    value,
    onChange,
}: {
    sources: DiskSource[];
    value: string;
    onChange: (key: string) => void;
}) {
    if (sources.length === 0) {
        return (
            <p className="rounded bg-yellow-50 px-3 py-2 text-sm text-yellow-800">
                Chưa có nguồn ổ đĩa nào trong cấu hình hệ thống. Khai báo <code>DISK_SOURCES</code> (hoặc{' '}
                <code>AWS_*</code>) trong <code>.env</code> rồi khởi động lại.
            </p>
        );
    }
    const selected = sources.find((s) => s.key === value);
    return (
        <div className="space-y-1">
            <Select
                aria-label="Nguồn ổ đĩa"
                value={value}
                onChange={(value: string) => onChange(value)}
                style={{ minWidth: 160 }}
            >
                {sources.map((s) => (
                    <Select.Option key={s.key} value={s.key}>
                        {s.label} ({SOURCE_KIND_LABEL[s.kind] ?? s.kind})
                    </Select.Option>
                ))}
            </Select>
            {selected && (
                <p className="text-xs text-gray-500">
                    {sourceAddress(selected)}
                    {selected.capacity_api ? ' · Đọc được dung lượng từ nhà cung cấp.' : ''}
                </p>
            )}
        </div>
    );
}

/** O may chu va cong, dung chung cho WebDAV, SFTP va FTP. */
function HostFields({
    form,
    set,
    setHost,
    defaultPort,
}: {
    form: DiskForm;
    set: SetField;
    setHost: (value: string) => void;
    defaultPort: string;
}) {
    return (
        <div className="flex gap-2">
            <Input
                value={form.host}
                onChange={(e) => setHost(e.target.value)}
                placeholder="Máy chủ — nas.example.com, hoặc dán cả địa chỉ"
                aria-label="Máy chủ"
                required
                className={inputCls}
            />
            <Input
                type="number"
                min="1"
                max="65535"
                value={form.port}
                onChange={(e) => set('port', e.target.value)}
                placeholder={defaultPort}
                aria-label="Cổng"
                className={inputCls}
                style={{ maxWidth: 120 }}
            />
        </div>
    );
}

function UsernameField({ form, set }: { form: DiskForm; set: SetField }) {
    return (
        <Input
            value={form.username}
            onChange={(e) => set('username', e.target.value)}
            placeholder="Tên tài khoản"
            aria-label="Tên tài khoản"
            autoComplete="off"
            required
            className={inputCls}
        />
    );
}

function PasswordField({ form, set }: { form: DiskForm; set: SetField }) {
    return (
        <Input
            value={form.password}
            onChange={(e) => set('password', e.target.value)}
            placeholder="Mật khẩu"
            aria-label="Mật khẩu"
            type="password"
            autoComplete="new-password"
            required
            className={inputCls}
        />
    );
}

/** Tai khoan hoac an danh, dung chung cho WebDAV va FTP. */
function AccountFields({ form, set }: { form: DiskForm; set: SetField }) {
    return (
        <>
            <Checkbox checked={form.anonymous} onChange={(e) => set('anonymous', e.target.checked)}>
                Ẩn danh (không cần tài khoản)
            </Checkbox>
            {!form.anonymous && (
                <>
                    <UsernameField form={form} set={set} />
                    <PasswordField form={form} set={set} />
                </>
            )}
        </>
    );
}

function TimeoutField({ form, set }: { form: DiskForm; set: SetField }) {
    return (
        <label className="block text-sm">
            Thời gian chờ (giây)
            <Input
                type="number"
                min="1"
                max="600"
                required
                aria-label="Thời gian chờ (giây)"
                value={form.timeout_secs}
                onChange={(e) => set('timeout_secs', e.target.value)}
                className={`${inputCls} mt-1`}
            />
        </label>
    );
}

/** Dia chi, tai khoan va thoi gian cho cua may chu WebDAV. */
function WebdavFields({ form, set, reportedCert }: { form: DiskForm; set: SetField; reportedCert: string | null }) {
    function setHost(value: string) {
        const address = splitAddress(value);
        if (!address) {
            set('host', value);
            return;
        }
        set('https', address.https);
        set('host', address.host);
        set('port', address.port);
        set('root', address.root);
    }
    return (
        <>
            <Checkbox checked={form.https} onChange={(e) => set('https', e.target.checked)}>
                Kết nối bảo mật (HTTPS)
            </Checkbox>
            {!form.https && (
                <p className="rounded bg-yellow-50 px-3 py-2 text-sm text-yellow-800">
                    HTTP gửi mật khẩu và dữ liệu không mã hóa. Chỉ dùng trong mạng nội bộ tin cậy.
                </p>
            )}
            <HostFields form={form} set={set} setHost={setHost} defaultPort={form.https ? '443' : '80'} />
            <Input
                value={form.root}
                onChange={(e) => set('root', e.target.value)}
                placeholder="Đường dẫn — /thư-mục-chia-sẻ/laranas (Synology cần có)"
                aria-label="Đường dẫn"
                className={inputCls}
            />
            <AccountFields form={form} set={set} />
            {form.https && (
                <label className="block text-sm">
                    TLS/SSL
                    <Select
                        aria-label="TLS/SSL"
                        value={form.tls_version}
                        onChange={(value: string) => set('tls_version', value as DiskForm['tls_version'])}
                        style={{ minWidth: 160 }}
                    >
                        <Select.Option value="">Tự động (TLS 1.2 trở lên)</Select.Option>
                        <Select.Option value="1.3">Chỉ TLS 1.3</Select.Option>
                        <Select.Option value="1.2">Chỉ TLS 1.2</Select.Option>
                    </Select>
                </label>
            )}
            {form.https && (
                <Checkbox
                    checked={form.trust_first_certificate}
                    onChange={(e) => set('trust_first_certificate', e.target.checked)}
                >
                    Tự ghi nhớ chứng chỉ ở lần kết nối đầu
                </Checkbox>
            )}
            {form.https && form.trust_first_certificate && (
                <p className="text-xs text-gray-500">
                    LaraNAS tin chứng chỉ máy chủ đưa ra khi bấm Lưu và từ chối nếu sau này nó đổi. Nên thêm ổ khi đang
                    ở mạng tin cậy, vì máy giả mạo ở đúng lần đầu sẽ không bị phát hiện.
                </p>
            )}
            {form.https && !form.trust_first_certificate && (
                <Input
                    value={form.cert_sha256}
                    onChange={(e) => set('cert_sha256', e.target.value)}
                    placeholder="Vân tay chứng chỉ SHA-256 (chỉ cần khi NAS dùng chứng chỉ tự ký)"
                    aria-label="Vân tay chứng chỉ (SHA-256)"
                    autoComplete="off"
                    spellCheck={false}
                    className={inputCls}
                />
            )}
            {form.https && !form.trust_first_certificate && reportedCert && reportedCert !== form.cert_sha256 && (
                <Button onClick={() => set('cert_sha256', reportedCert)}>Tôi đã so với NAS, dùng vân tay này</Button>
            )}
            <TimeoutField form={form} set={set} />
            <Checkbox checked={form.use_proxy} onChange={(e) => set('use_proxy', e.target.checked)}>
                Kết nối qua proxy
            </Checkbox>
            {form.use_proxy && (
                <Input
                    value={form.proxy}
                    onChange={(e) => set('proxy', e.target.value)}
                    placeholder="http://proxy.local:3128 (proxy HTTP, không kèm tài khoản)"
                    aria-label="Địa chỉ proxy"
                    required
                    className={inputCls}
                />
            )}
        </>
    );
}

/** Dia chi, cach dang nhap va cach kiem tra khoa may chu cua SFTP. */
function SftpFields({ form, set }: { form: DiskForm; set: SetField }) {
    function setHost(value: string) {
        const address = splitAccountAddress(value, ['sftp']);
        if (!address) {
            set('host', value);
            return;
        }
        set('host', address.host);
        set('port', address.port);
        set('root', address.root);
        if (address.username) set('username', address.username);
    }
    return (
        <>
            <HostFields form={form} set={set} setHost={setHost} defaultPort="22" />
            <Input
                value={form.root}
                onChange={(e) => set('root', e.target.value)}
                placeholder="Đường dẫn — /volume1/laranas (trống = thư mục của tài khoản)"
                aria-label="Đường dẫn"
                className={inputCls}
            />
            <UsernameField form={form} set={set} />
            <label className="block text-sm">
                Cách đăng nhập
                <Select
                    aria-label="Cách đăng nhập"
                    value={form.auth}
                    onChange={(value: string) => set('auth', value as DiskForm['auth'])}
                    style={{ minWidth: 160 }}
                >
                    <Select.Option value="password">Mật khẩu</Select.Option>
                    <Select.Option value="key">Khóa riêng SSH</Select.Option>
                </Select>
            </label>
            {form.auth === 'password' ? (
                <PasswordField form={form} set={set} />
            ) : (
                <div>
                    <Input
                        value={form.key_path}
                        onChange={(e) => set('key_path', e.target.value)}
                        placeholder="Đường dẫn tệp khóa — /etc/laranas/id_ed25519"
                        aria-label="Đường dẫn tệp khóa"
                        autoComplete="off"
                        required
                        className={inputCls}
                    />
                    <p className="mt-1 text-xs text-gray-500">
                        Tệp nằm trên máy chủ chạy LaraNAS và không được đặt mật khẩu bảo vệ (passphrase).
                    </p>
                </div>
            )}
            <label className="block text-sm">
                Kiểm tra khóa máy chủ
                <Select
                    aria-label="Kiểm tra khóa máy chủ"
                    value={form.known_hosts}
                    onChange={(value: string) => set('known_hosts', value as DiskForm['known_hosts'])}
                    style={{ minWidth: 160 }}
                >
                    <Select.Option value="add">Ghi nhớ ở lần kết nối đầu, từ chối nếu khóa đổi</Select.Option>
                    <Select.Option value="strict">Chỉ chấp nhận máy chủ đã có trong known_hosts</Select.Option>
                    <Select.Option value="accept">Không kiểm tra</Select.Option>
                </Select>
            </label>
            {form.known_hosts === 'accept' && (
                <p className="rounded bg-yellow-50 px-3 py-2 text-sm text-yellow-800">
                    Không kiểm tra khóa thì máy khác có thể giả làm máy chủ và lấy mật khẩu. Chỉ dùng để thử.
                </p>
            )}
        </>
    );
}

/** Dia chi, ma hoa, tai khoan va thoi gian cho cua may chu FTP. */
function FtpFields({ form, set }: { form: DiskForm; set: SetField }) {
    function setHost(value: string) {
        const address = splitAccountAddress(value, ['ftp', 'ftps']);
        if (!address) {
            set('host', value);
            return;
        }
        set('tls', address.scheme === 'ftps');
        set('host', address.host);
        set('port', address.port);
        set('root', address.root);
        if (address.username) set('username', address.username);
    }
    return (
        <>
            <Checkbox checked={form.tls} onChange={(e) => set('tls', e.target.checked)}>
                Kết nối bảo mật (FTPS)
            </Checkbox>
            {!form.tls && (
                <p className="rounded bg-yellow-50 px-3 py-2 text-sm text-yellow-800">
                    FTP gửi mật khẩu và dữ liệu không mã hóa. Chỉ dùng trong mạng nội bộ tin cậy.
                </p>
            )}
            <HostFields form={form} set={set} setHost={setHost} defaultPort="21" />
            <Input
                value={form.root}
                onChange={(e) => set('root', e.target.value)}
                placeholder="Đường dẫn — /volume1/laranas (trống = thư mục gốc của máy chủ FTP)"
                aria-label="Đường dẫn"
                className={inputCls}
            />
            <AccountFields form={form} set={set} />
            <TimeoutField form={form} set={set} />
        </>
    );
}

/** Chon loai ket noi va nhap thong tin cho mot o dia moi (moi o dia co bo thong tin rieng). */
function ConnectionFields({ form, set, reportedCert }: { form: DiskForm; set: SetField; reportedCert: string | null }) {
    const isLocal = form.kind === 'local';
    const isWebdav = form.kind === 'webdav';
    const isSftp = form.kind === 'sftp';
    const isFtp = form.kind === 'ftp';
    return (
        <div className="disk-connection-fields">
            <StoragePicker
                value={form.kind}
                onChange={(kind) => {
                    set('kind', kind);
                    set('path_style', ['r2', 'idrive_e2', 'rustfs'].includes(kind));
                }}
            />
            {isLocal && (
                <Input
                    value={form.mount_path}
                    onChange={(e) => set('mount_path', e.target.value)}
                    placeholder="Đường dẫn mount (thư mục trên máy chủ)"
                    required
                    className={inputCls}
                />
            )}
            {isWebdav && <WebdavFields form={form} set={set} reportedCert={reportedCert} />}
            {isSftp && <SftpFields form={form} set={set} />}
            {isFtp && <FtpFields form={form} set={set} />}
            {!isLocal && !isWebdav && !isSftp && !isFtp && (
                <>
                    {form.kind !== 'amazon_s3' && (
                        <Input
                            value={form.endpoint}
                            onChange={(e) => set('endpoint', e.target.value)}
                            placeholder={`Endpoint — ${ENDPOINT_HINT[form.kind]}`}
                            aria-label="Endpoint"
                            required={form.kind !== 'r2'}
                            className={inputCls}
                        />
                    )}
                    {form.kind === 'r2' && (
                        <>
                            <Input
                                value={form.account_id}
                                onChange={(e) => set('account_id', e.target.value)}
                                placeholder="Account ID (tự suy ra endpoint và đọc dung lượng)"
                                aria-label="Account ID"
                                className={inputCls}
                            />
                            <Input
                                value={form.api_token}
                                onChange={(e) => set('api_token', e.target.value)}
                                placeholder="API token quyền Analytics Read (tùy chọn)"
                                aria-label="API token"
                                type="password"
                                autoComplete="new-password"
                                className={inputCls}
                            />
                        </>
                    )}
                    <Input
                        value={form.bucket}
                        onChange={(e) => set('bucket', e.target.value)}
                        placeholder="Bucket"
                        aria-label="Bucket"
                        required
                        className={inputCls}
                    />
                    <Input
                        value={form.region}
                        onChange={(e) => set('region', e.target.value)}
                        placeholder={form.kind === 'r2' ? 'Region (mặc định auto)' : 'Region (mặc định us-east-1)'}
                        aria-label="Region"
                        className={inputCls}
                    />
                    <Input
                        value={form.access_key}
                        onChange={(e) => set('access_key', e.target.value)}
                        placeholder="Access key"
                        aria-label="Access key"
                        autoComplete="off"
                        required
                        className={inputCls}
                    />
                    <Input
                        value={form.secret_key}
                        onChange={(e) => set('secret_key', e.target.value)}
                        placeholder="Secret key"
                        aria-label="Secret key"
                        type="password"
                        autoComplete="new-password"
                        required
                        className={inputCls}
                    />
                    <Checkbox checked={form.path_style} onChange={(e) => set('path_style', e.target.checked)}>
                        Path-style (bật cho MinIO, RustFS, R2, IDrive e2)
                    </Checkbox>
                </>
            )}
        </div>
    );
}

/** Ổ đĩa. Người có quyền `disks.view` chỉ xem; mọi thao tác quản lý thuộc admin. */
export default function AdminDisks() {
    const { isAdmin } = useAccess();
    const [disks, setDisks] = useState<StorageDisk[]>([]);
    const [isLoading, setIsLoading] = useState(true);
    const [loaded, setLoaded] = useState(false);
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');
    const [form, setForm] = useState<DiskForm | null>(null);
    const [reports, setReports] = useState<Record<number, DiskRescanReport>>({});
    const [sources, setSources] = useState<DiskSource[]>([]);
    const [folderDisk, setFolderDisk] = useState<StorageDisk | null>(null);
    const [indexDiskId, setIndexDiskId] = useState<number | null>(null);

    async function openCreate() {
        setForm({ ...EMPTY_FORM });
        try {
            const res = await apiPost<{ sources: DiskSource[] }>('/api/v1/admin/disk-sources');
            const list = res.data?.sources ?? [];
            setSources(list);
            if (list.length > 0) setForm((prev) => (prev ? { ...prev, source: list[0].key } : prev));
        } catch (err) {
            setError(errorText(err, 'Không tải được nguồn ổ đĩa.'));
        }
    }

    const load = useCallback(async () => {
        try {
            const res = await apiPost<{ disks: StorageDisk[] }>('/api/v1/admin/disks');
            if (res.success) {
                setDisks(res.data?.disks ?? []);
                setLoaded(true);
            } else setError(res.message ?? 'Không tải được danh sách ổ đĩa.');
        } catch (err) {
            setError(errorText(err, 'Không tải được danh sách ổ đĩa.'));
        } finally {
            setIsLoading(false);
        }
    }, []);

    useEffect(() => {
        void load();
    }, [load]);

    /** Chay mot lenh API: hien thong bao tieng Viet tu API khi that bai. */
    async function run<T>(path: string, body: Record<string, unknown>, ok: string, fail: string): Promise<T | null> {
        setError('');
        setMessage('');
        try {
            const res = await apiPost<T>(path, body);
            if (res.success) {
                setMessage(res.message ?? ok);
                return (res.data ?? ({} as T)) as T;
            }
            setError(res.message ?? fail);
        } catch (err) {
            setError(errorText(err, fail));
        }
        return null;
    }

    function startEdit(disk: StorageDisk) {
        setForm({
            ...EMPTY_FORM,
            id: disk.id,
            name: disk.name,
            driver: disk.driver,
            read_only: disk.read_only,
            is_enabled: disk.is_enabled,
            mount_path: disk.config?.mount_path ?? '',
            quota_gb: quotaOf(disk) ? String(Math.round(((quotaOf(disk) ?? 0) / GIB) * 100) / 100) : '',
        });
    }

    async function submit(event: React.FormEvent) {
        event.preventDefault();
        if (!form) return;
        let done: unknown;
        if (form.id === null) {
            const body = createBody(form);
            done = await run('/api/v1/admin/disks/create', body, 'Đã thêm ổ đĩa.', 'Không thêm được ổ đĩa.');
        } else {
            const body: Record<string, unknown> = {
                disk_id: form.id,
                name: form.name,
                is_enabled: form.is_enabled,
                read_only: form.read_only,
                quota_bytes: quotaBytes(form.quota_gb),
            };
            if (form.driver === 'local' && form.mount_path) body.mount_path = form.mount_path;
            done = await run('/api/v1/admin/disks/update', body, 'Đã cập nhật ổ đĩa.', 'Không cập nhật được ổ đĩa.');
        }
        if (done) {
            setForm(null);
            await load();
        }
    }

    async function remove(disk: StorageDisk) {
        if (!window.confirm(`Xóa ổ đĩa "${disk.name}"?`)) return;
        const done = await run(
            '/api/v1/admin/disks/delete',
            { disk_id: disk.id },
            'Đã xóa ổ đĩa.',
            'Không xóa được ổ đĩa.',
        );
        if (done) await load();
    }

    async function makeDefault(disk: StorageDisk) {
        const done = await run(
            '/api/v1/admin/disks/default',
            { disk_id: disk.id },
            'Đã đặt ổ đĩa mặc định.',
            'Không đặt được ổ đĩa mặc định.',
        );
        if (done) await load();
    }

    async function toggleTier(disk: StorageDisk) {
        const tier: DiskTier = tierOf(disk) === 'cold' ? 'hot' : 'cold';
        const done = await run(
            '/api/v1/admin/disks/tier',
            { disk_id: disk.id, tier },
            tier === 'cold' ? 'Đã chuyển ổ đĩa sang tầng lạnh.' : 'Đã chuyển ổ đĩa sang tầng nóng.',
            'Không đổi được tầng của ổ đĩa.',
        );
        if (done) await load();
    }

    async function rescan(disk: StorageDisk) {
        const done = await run<{ report: DiskRescanReport }>(
            '/api/v1/admin/disks/rescan',
            { disk_id: disk.id },
            'Đã quét lại ổ đĩa.',
            'Không quét lại được ổ đĩa.',
        );
        if (done?.report) setReports((prev) => ({ ...prev, [disk.id]: done.report }));
    }

    const set: SetField = (key, value) => setForm((prev) => (prev ? { ...prev, [key]: value } : prev));

    return (
        <AdminShell
            title="Quản lý ổ đĩa"
            description="Ổ lưu trữ, quy tắc phân bổ và di chuyển dữ liệu."
            actions={
                isAdmin && (
                    <Button onClick={() => void openCreate()} type="primary" icon={<PlusOutlined aria-hidden="true" />}>
                        Thêm ổ đĩa
                    </Button>
                )
            }
        >
            <div className="disks-page">
                {message && <Alert type="success" showIcon title={message} style={{ marginBottom: 16 }} />}
                {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}

                {form && (
                    <Card className="disks-editor" title={form.id === null ? 'Thêm ổ đĩa' : `Sửa ổ đĩa #${form.id}`}>
                        <form onSubmit={submit} className="form-stack">
                            {form.id === null && (
                                <>
                                    <div className="flex gap-4 text-sm" role="radiogroup" aria-label="Cách thêm">
                                        <Radio
                                            name="mode"
                                            checked={form.mode === 'manual'}
                                            onChange={() => set('mode', 'manual')}
                                        >
                                            Nhập thông tin kết nối
                                        </Radio>
                                        <Radio
                                            name="mode"
                                            checked={form.mode === 'source'}
                                            onChange={() => set('mode', 'source')}
                                        >
                                            Dùng nguồn trong cấu hình hệ thống
                                        </Radio>
                                    </div>
                                    {form.mode === 'source' ? (
                                        <SourcePicker
                                            sources={sources}
                                            value={form.source}
                                            onChange={(key) => set('source', key)}
                                        />
                                    ) : (
                                        <ConnectionFields
                                            form={form}
                                            set={set}
                                            reportedCert={reportedFingerprint(error)}
                                        />
                                    )}
                                </>
                            )}
                            <Input
                                value={form.name}
                                onChange={(e) => set('name', e.target.value)}
                                placeholder={
                                    form.id === null && form.mode === 'source'
                                        ? 'Tên ổ đĩa (để trống = tên nguồn)'
                                        : 'Tên ổ đĩa'
                                }
                                required={form.id !== null || form.mode === 'manual'}
                                className={inputCls}
                            />
                            {form.id !== null && form.driver === 'local' && (
                                <Input
                                    value={form.mount_path}
                                    onChange={(e) => set('mount_path', e.target.value)}
                                    placeholder="Đường dẫn mount"
                                    className={inputCls}
                                />
                            )}
                            <label className="block text-sm">
                                Giới hạn upload (GB, để trống = không giới hạn)
                                <Input
                                    type="number"
                                    min="0"
                                    step="any"
                                    aria-label="Giới hạn upload (GB)"
                                    value={form.quota_gb}
                                    onChange={(e) => set('quota_gb', e.target.value)}
                                    className={`${inputCls} mt-1`}
                                />
                            </label>
                            <Checkbox checked={form.read_only} onChange={(e) => set('read_only', e.target.checked)}>
                                Chỉ đọc
                            </Checkbox>
                            {form.id !== null && (
                                <Checkbox
                                    checked={form.is_enabled}
                                    onChange={(e) => set('is_enabled', e.target.checked)}
                                >
                                    Đang bật
                                </Checkbox>
                            )}
                            <div className="flex gap-2">
                                <Button
                                    htmlType="submit"
                                    disabled={form.id === null && form.mode === 'source' && !form.source}
                                    type="primary"
                                >
                                    Lưu
                                </Button>
                                <Button onClick={() => setForm(null)}>Hủy</Button>
                            </div>
                        </form>
                    </Card>
                )}

                {(isLoading || loaded) && (
                    <div className="disks-overview" aria-label="Tổng quan lưu trữ">
                        <Card loading={isLoading}>
                            <Statistic
                                title="Tổng ổ đĩa"
                                value={disks.length}
                                prefix={<DatabaseOutlined aria-hidden="true" />}
                            />
                        </Card>
                        <Card loading={isLoading}>
                            <Statistic
                                title="Đang hoạt động"
                                value={
                                    disks.filter((disk) => disk.is_enabled && disk.health.status === 'online').length
                                }
                                prefix={<CloudServerOutlined aria-hidden="true" />}
                            />
                        </Card>
                        <Card loading={isLoading}>
                            <Statistic
                                title="Ổ mặc định"
                                value={disks.find((disk) => disk.is_default)?.name ?? 'Chưa thiết lập'}
                                prefix={<HddOutlined aria-hidden="true" />}
                            />
                        </Card>
                    </div>
                )}
                <div className="disks-section-heading">
                    <div>
                        <Typography.Title level={4}>Ổ lưu trữ</Typography.Title>
                        <Typography.Text type="secondary">Theo dõi dung lượng và quản lý từng ổ đĩa.</Typography.Text>
                    </div>
                    <Tag>{disks.length} ổ đĩa</Tag>
                </div>
                {isLoading ? (
                    <Spinner />
                ) : loaded ? (
                    <ul className="disks-list">
                        {disks.map((disk) => {
                            const health = HEALTH_LABEL[disk.health.status] ?? HEALTH_LABEL.online;
                            const report = reports[disk.id];
                            return (
                                <li key={disk.id}>
                                    <Card className="disk-card">
                                        <div className="disk-card-heading">
                                            <span className="disk-card-icon" aria-hidden="true">
                                                <HddOutlined />
                                            </span>
                                            <div className="disk-card-name">
                                                <Typography.Title level={5}>{disk.name}</Typography.Title>
                                                <Typography.Text type="secondary">
                                                    {disk.driver.toUpperCase()}
                                                </Typography.Text>
                                            </div>
                                            <div className="disk-card-tags">
                                                <Tag color={health.tone === 'danger' ? 'error' : health.tone}>
                                                    {health.text}
                                                </Tag>
                                                {disk.is_default && <Tag color="blue">Mặc định</Tag>}
                                                {!disk.is_enabled && <Tag>Đã tắt</Tag>}
                                                {disk.read_only && <Tag>Chỉ đọc</Tag>}
                                                {tierOf(disk) === 'cold' && (
                                                    <Tag
                                                        color="purple"
                                                        title="Chunk của phiên bản cũ ít được đọc sẽ được chuyển sang đây."
                                                    >
                                                        Tầng lạnh
                                                    </Tag>
                                                )}
                                            </div>
                                        </div>
                                        {disk.health.message && (
                                            <p className="mb-2 text-xs text-gray-500">{disk.health.message}</p>
                                        )}
                                        <div className="disk-card-usage">
                                            <Typography.Text strong>Dung lượng</Typography.Text>
                                            <UsageBar disk={disk} />
                                            <QuotaLine disk={disk} />
                                        </div>
                                        {isAdmin && (
                                            <div className="row-actions disk-card-actions">
                                                <Button
                                                    onClick={() =>
                                                        setFolderDisk(folderDisk?.id === disk.id ? null : disk)
                                                    }
                                                    aria-pressed={folderDisk?.id === disk.id}
                                                    size="small"
                                                >
                                                    Thư mục
                                                </Button>
                                                <Button
                                                    onClick={() =>
                                                        setIndexDiskId(indexDiskId === disk.id ? null : disk.id)
                                                    }
                                                    aria-pressed={indexDiskId === disk.id}
                                                    size="small"
                                                >
                                                    Index dữ liệu
                                                </Button>
                                                <Button onClick={() => startEdit(disk)} size="small">
                                                    Sửa
                                                </Button>
                                                {!disk.is_default && (
                                                    <Button onClick={() => void makeDefault(disk)} size="small">
                                                        Đặt mặc định
                                                    </Button>
                                                )}
                                                {!disk.is_default && (
                                                    <Button onClick={() => void toggleTier(disk)} size="small">
                                                        {tierOf(disk) === 'cold'
                                                            ? 'Chuyển sang tầng nóng'
                                                            : 'Dùng làm tầng lạnh'}
                                                    </Button>
                                                )}
                                                <Button onClick={() => void rescan(disk)} size="small">
                                                    Quét lại
                                                </Button>
                                                <Button onClick={() => void remove(disk)} size="small" danger>
                                                    Xóa
                                                </Button>
                                            </div>
                                        )}
                                        {folderDisk?.id === disk.id && <DiskFolders disk={disk} />}
                                        {indexDiskId === disk.id && <DiskIndexes disk={disk} />}
                                        {report && (
                                            <div className="well" style={{ marginTop: 14, padding: 12, fontSize: 12 }}>
                                                <p className="font-medium">
                                                    Orphan DB: {report.orphan_db.length} — Orphan disk:{' '}
                                                    {report.orphan_disk.length}
                                                </p>
                                                {report.orphan_db.length > 0 && (
                                                    <ul className="mt-1 list-disc pl-5">
                                                        {report.orphan_db.map((o) => (
                                                            <li key={o.id}>
                                                                #{o.id} {o.path}
                                                            </li>
                                                        ))}
                                                    </ul>
                                                )}
                                                {report.orphan_disk.length > 0 && (
                                                    <ul className="mt-1 list-disc pl-5">
                                                        {report.orphan_disk.map((p) => (
                                                            <li key={p}>{p}</li>
                                                        ))}
                                                    </ul>
                                                )}
                                            </div>
                                        )}
                                    </Card>
                                </li>
                            );
                        })}
                        {disks.length === 0 && (
                            <li>
                                <Card>
                                    <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="Chưa có ổ đĩa nào." />
                                </Card>
                            </li>
                        )}
                    </ul>
                ) : null}

                {isAdmin && (
                    <Card
                        className="disks-tools"
                        title="Quản lý dữ liệu"
                        extra={<Typography.Text type="secondary">Quy tắc và di chuyển</Typography.Text>}
                    >
                        <Tabs
                            items={[
                                {
                                    key: 'rules',
                                    label: 'Quy tắc đặt tệp',
                                    children: <PlacementRules disks={disks} />,
                                    forceRender: true,
                                },
                                {
                                    key: 'migrations',
                                    label: 'Di chuyển dữ liệu',
                                    children: <MigrationProgress disks={disks} />,
                                    forceRender: true,
                                },
                            ]}
                        />
                    </Card>
                )}
            </div>
        </AdminShell>
    );
}
