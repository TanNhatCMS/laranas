import { useCallback, useEffect, useState } from 'react';
import MigrationProgress from '../components/disks/MigrationProgress';
import PlacementRules from '../components/disks/PlacementRules';
import Spinner from '../components/Spinner';
import TopMenu from '../components/TopMenu';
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

const HEALTH_LABEL: Record<DiskHealthStatus, { text: string; cls: string }> = {
    online: { text: 'Hoạt động', cls: 'bg-green-100 text-green-700' },
    degraded: { text: 'Suy giảm', cls: 'bg-yellow-100 text-yellow-800' },
    offline: { text: 'Ngoại tuyến', cls: 'bg-red-100 text-red-700' },
};

function UsageBar({ disk }: { disk: StorageDisk }) {
    const usage: DiskUsageInfo | undefined = disk.usage;
    if (!usage || usage.total === null || usage.free === null || usage.total === 0) {
        return <p className="text-xs text-gray-500">Đã dùng {convertBytes(usage?.used ?? 0)} (chưa rõ dung lượng).</p>;
    }
    const usedBytes = Math.max(usage.total - usage.free, 0);
    const percent = Math.min(100, Math.round((usedBytes / usage.total) * 100));
    const level = disk.driver === 'local' ? classifyUsage(usage.total, usage.free) : 'ok';
    const barCls = level === 'red' ? 'bg-red-500' : level === 'yellow' ? 'bg-yellow-400' : 'bg-blue-500';
    return (
        <div>
            <div
                className="h-2 w-full overflow-hidden rounded bg-gray-200"
                role="progressbar"
                aria-valuenow={percent}
                aria-valuemin={0}
                aria-valuemax={100}
            >
                <div className={`h-full ${barCls}`} style={{ width: `${percent}%` }} />
            </div>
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

interface DiskForm {
    id: number | null;
    name: string;
    driver: DiskDriver;
    read_only: boolean;
    is_enabled: boolean;
    mount_path: string;
    bucket: string;
    region: string;
    endpoint: string;
    path_style: boolean;
    access_key: string;
    secret_key: string;
}

const EMPTY_FORM: DiskForm = {
    id: null,
    name: '',
    driver: 'local',
    read_only: false,
    is_enabled: true,
    mount_path: '',
    bucket: '',
    region: 'us-east-1',
    endpoint: '',
    path_style: false,
    access_key: '',
    secret_key: '',
};

const inputCls = 'w-full rounded-md border border-gray-300 px-3 py-2 text-sm';

export default function AdminDisks() {
    const [disks, setDisks] = useState<StorageDisk[]>([]);
    const [isLoading, setIsLoading] = useState(true);
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');
    const [form, setForm] = useState<DiskForm | null>(null);
    const [reports, setReports] = useState<Record<number, DiskRescanReport>>({});

    const load = useCallback(async () => {
        try {
            const res = await apiPost<{ disks: StorageDisk[] }>('/api/v1/admin/disks');
            if (res.success) setDisks(res.data?.disks ?? []);
            else setError(res.message ?? 'Không tải được danh sách ổ đĩa.');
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
        });
    }

    async function submit(event: React.FormEvent) {
        event.preventDefault();
        if (!form) return;
        let done: unknown;
        if (form.id === null) {
            const body: Record<string, unknown> = {
                name: form.name,
                driver: form.driver,
                read_only: form.read_only,
            };
            if (form.driver === 'local') {
                body.mount_path = form.mount_path;
            } else {
                body.bucket = form.bucket;
                body.region = form.region;
                body.endpoint = form.endpoint;
                body.path_style = form.path_style;
                body.access_key = form.access_key;
                body.secret_key = form.secret_key;
            }
            done = await run('/api/v1/admin/disks/create', body, 'Đã thêm ổ đĩa.', 'Không thêm được ổ đĩa.');
        } else {
            const body: Record<string, unknown> = {
                disk_id: form.id,
                name: form.name,
                is_enabled: form.is_enabled,
                read_only: form.read_only,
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

    const set = <K extends keyof DiskForm>(key: K, value: DiskForm[K]) =>
        setForm((prev) => (prev ? { ...prev, [key]: value } : prev));

    return (
        <div className="min-h-screen bg-gray-50 pt-16">
            <TopMenu />
            <main className="mx-auto max-w-5xl px-4 py-4">
                <div className="mb-4 flex items-center justify-between">
                    <h1 className="text-xl font-semibold">Quản lý ổ đĩa</h1>
                    <button
                        type="button"
                        onClick={() => setForm({ ...EMPTY_FORM })}
                        className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                    >
                        Thêm ổ đĩa
                    </button>
                </div>
                {message && <p className="mb-3 rounded bg-green-50 px-3 py-2 text-sm text-green-700">{message}</p>}
                {error && (
                    <p role="alert" className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">
                        {error}
                    </p>
                )}

                {form && (
                    <form onSubmit={submit} className="mb-4 space-y-3 rounded-lg border border-gray-200 bg-white p-4">
                        <h2 className="font-semibold">{form.id === null ? 'Thêm ổ đĩa' : `Sửa ổ đĩa #${form.id}`}</h2>
                        <input
                            value={form.name}
                            onChange={(e) => set('name', e.target.value)}
                            placeholder="Tên ổ đĩa"
                            required
                            className={inputCls}
                        />
                        {form.id === null && (
                            <select
                                aria-label="Loại ổ đĩa"
                                value={form.driver}
                                onChange={(e) => set('driver', e.target.value as DiskDriver)}
                                className={inputCls}
                            >
                                <option value="local">Local</option>
                                <option value="s3">S3</option>
                            </select>
                        )}
                        {form.driver === 'local' ? (
                            <input
                                value={form.mount_path}
                                onChange={(e) => set('mount_path', e.target.value)}
                                placeholder="Đường dẫn mount"
                                required={form.id === null}
                                className={inputCls}
                            />
                        ) : (
                            form.id === null && (
                                <>
                                    <input
                                        value={form.bucket}
                                        onChange={(e) => set('bucket', e.target.value)}
                                        placeholder="Bucket"
                                        required
                                        className={inputCls}
                                    />
                                    <input
                                        value={form.region}
                                        onChange={(e) => set('region', e.target.value)}
                                        placeholder="Region"
                                        className={inputCls}
                                    />
                                    <input
                                        value={form.endpoint}
                                        onChange={(e) => set('endpoint', e.target.value)}
                                        placeholder="Endpoint (tùy chọn)"
                                        className={inputCls}
                                    />
                                    <input
                                        value={form.access_key}
                                        onChange={(e) => set('access_key', e.target.value)}
                                        placeholder="Access key (tùy chọn)"
                                        autoComplete="off"
                                        className={inputCls}
                                    />
                                    <input
                                        value={form.secret_key}
                                        onChange={(e) => set('secret_key', e.target.value)}
                                        placeholder="Secret key (tùy chọn)"
                                        type="password"
                                        autoComplete="new-password"
                                        className={inputCls}
                                    />
                                    <label className="flex items-center gap-2 text-sm">
                                        <input
                                            type="checkbox"
                                            checked={form.path_style}
                                            onChange={(e) => set('path_style', e.target.checked)}
                                        />
                                        Path-style
                                    </label>
                                </>
                            )
                        )}
                        <label className="flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={form.read_only}
                                onChange={(e) => set('read_only', e.target.checked)}
                            />
                            Chỉ đọc
                        </label>
                        {form.id !== null && (
                            <label className="flex items-center gap-2 text-sm">
                                <input
                                    type="checkbox"
                                    checked={form.is_enabled}
                                    onChange={(e) => set('is_enabled', e.target.checked)}
                                />
                                Đang bật
                            </label>
                        )}
                        <div className="flex gap-2">
                            <button
                                type="submit"
                                className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                            >
                                Lưu
                            </button>
                            <button
                                type="button"
                                onClick={() => setForm(null)}
                                className="rounded-md bg-gray-200 px-3 py-1.5 text-sm"
                            >
                                Hủy
                            </button>
                        </div>
                    </form>
                )}

                {isLoading ? (
                    <Spinner />
                ) : (
                    <ul className="space-y-3">
                        {disks.map((disk) => {
                            const health = HEALTH_LABEL[disk.health.status] ?? HEALTH_LABEL.online;
                            const report = reports[disk.id];
                            return (
                                <li key={disk.id} className="rounded-lg border border-gray-200 bg-white p-4">
                                    <div className="mb-2 flex flex-wrap items-center gap-2">
                                        <h2 className="font-semibold">{disk.name}</h2>
                                        <span className="rounded bg-gray-100 px-2 py-0.5 text-xs uppercase">
                                            {disk.driver}
                                        </span>
                                        <span className={`rounded px-2 py-0.5 text-xs ${health.cls}`}>
                                            {health.text}
                                        </span>
                                        {disk.is_default && (
                                            <span className="rounded bg-blue-100 px-2 py-0.5 text-xs text-blue-700">
                                                Mặc định
                                            </span>
                                        )}
                                        {!disk.is_enabled && (
                                            <span className="rounded bg-gray-200 px-2 py-0.5 text-xs">Đã tắt</span>
                                        )}
                                        {disk.read_only && (
                                            <span className="rounded bg-gray-200 px-2 py-0.5 text-xs">Chỉ đọc</span>
                                        )}
                                        {tierOf(disk) === 'cold' && (
                                            <span
                                                className="rounded bg-cyan-100 px-2 py-0.5 text-xs text-cyan-800"
                                                title="Chunk của phiên bản cũ ít được đọc sẽ được chuyển sang đây."
                                            >
                                                Tầng lạnh
                                            </span>
                                        )}
                                    </div>
                                    {disk.health.message && (
                                        <p className="mb-2 text-xs text-gray-500">{disk.health.message}</p>
                                    )}
                                    <UsageBar disk={disk} />
                                    <div className="mt-3 flex flex-wrap gap-3 text-sm">
                                        <button
                                            type="button"
                                            onClick={() => startEdit(disk)}
                                            className="text-gray-600 hover:underline"
                                        >
                                            Sửa
                                        </button>
                                        {!disk.is_default && (
                                            <button
                                                type="button"
                                                onClick={() => void makeDefault(disk)}
                                                className="text-blue-600 hover:underline"
                                            >
                                                Đặt mặc định
                                            </button>
                                        )}
                                        {!disk.is_default && (
                                            <button
                                                type="button"
                                                onClick={() => void toggleTier(disk)}
                                                className="text-blue-600 hover:underline"
                                            >
                                                {tierOf(disk) === 'cold'
                                                    ? 'Chuyển sang tầng nóng'
                                                    : 'Dùng làm tầng lạnh'}
                                            </button>
                                        )}
                                        <button
                                            type="button"
                                            onClick={() => void rescan(disk)}
                                            className="text-blue-600 hover:underline"
                                        >
                                            Quét lại
                                        </button>
                                        <button
                                            type="button"
                                            onClick={() => void remove(disk)}
                                            className="text-red-600 hover:underline"
                                        >
                                            Xóa
                                        </button>
                                    </div>
                                    {report && (
                                        <div className="mt-3 rounded bg-gray-50 p-3 text-xs">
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
                                </li>
                            );
                        })}
                        {disks.length === 0 && <li className="py-6 text-center text-gray-500">Chưa có ổ đĩa nào.</li>}
                    </ul>
                )}

                <PlacementRules disks={disks} />
                <MigrationProgress disks={disks} />
            </main>
        </div>
    );
}
