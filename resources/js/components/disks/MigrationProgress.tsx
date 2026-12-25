import { Button, Select } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import type { FormEvent } from 'react';
import { apiPost, convertBytes } from '../../lib/api';
import type { DiskMigration, StorageDisk } from '../../types/models';

interface MigrationProgressProps {
    disks: StorageDisk[];
}

export const MIGRATION_POLL_MS = 3000;

const STATUS_LABELS: Record<string, string> = {
    queued: 'Đang chờ',
    running: 'Đang chạy',
    completed: 'Hoàn tất',
    failed: 'Thất bại',
    cancelled: 'Đã hủy',
};

export function isActiveMigration(m: DiskMigration): boolean {
    return m.status === 'queued' || m.status === 'running';
}

export function migrationPercent(m: DiskMigration): number {
    if (m.total_files <= 0) return m.status === 'completed' ? 100 : 0;
    return Math.min(100, Math.round(((m.moved_files + m.failed_files) / m.total_files) * 100));
}

export default function MigrationProgress({ disks }: MigrationProgressProps) {
    const [migrations, setMigrations] = useState<DiskMigration[]>([]);
    const [source, setSource] = useState('');
    const [target, setTarget] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');

    const refresh = useCallback(async () => {
        try {
            const res = await apiPost<{ migrations: DiskMigration[] }>('/api/v1/admin/disks/migrations/list');
            if (res.success) setMigrations(res.data?.migrations ?? []);
            else setError(res.message ?? 'Không tải được danh sách tác vụ di chuyển.');
        } catch (e) {
            setError(e instanceof Error ? e.message : 'Không tải được danh sách tác vụ di chuyển.');
        }
    }, []);

    useEffect(() => {
        void refresh();
    }, [refresh]);

    const hasActive = migrations.some(isActiveMigration);

    useEffect(() => {
        if (!hasActive) return;
        const timer = setInterval(() => void refresh(), MIGRATION_POLL_MS);
        return () => clearInterval(timer);
    }, [hasActive, refresh]);

    async function start(e: FormEvent) {
        e.preventDefault();
        setBusy(true);
        setError('');
        try {
            const res = await apiPost('/api/v1/admin/disks/migrate', {
                source_disk_id: Number(source),
                target_disk_id: Number(target),
            });
            if (!res.success) setError(res.message ?? 'Không tạo được tác vụ di chuyển.');
            await refresh();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tạo được tác vụ di chuyển.');
        } finally {
            setBusy(false);
        }
    }

    async function cancel(m: DiskMigration) {
        setError('');
        try {
            const res = await apiPost('/api/v1/admin/disks/migrations/cancel', { migration_id: m.id });
            if (!res.success) setError(res.message ?? 'Không hủy được tác vụ di chuyển.');
            await refresh();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không hủy được tác vụ di chuyển.');
        }
    }

    const diskName = (id: number) => disks.find((d) => d.id === id)?.name ?? `#${id}`;

    return (
        <section className="mt-6 space-y-3" aria-label="Di chuyển dữ liệu">
            <h2 className="text-lg font-semibold">Di chuyển dữ liệu giữa các ổ đĩa</h2>
            {error && (
                <p role="alert" className="rounded bg-red-50 px-3 py-2 text-sm text-red-700">
                    {error}
                </p>
            )}
            <form
                onSubmit={start}
                className="flex flex-wrap items-end gap-2 rounded-lg border border-gray-200 bg-white p-4"
            >
                <label className="min-w-40 flex-1 text-sm">
                    Ổ nguồn
                    <Select value={source} onChange={(value: string) => setSource(value)} style={{ minWidth: 160 }}>
                        <Select.Option value="">Chọn ổ nguồn</Select.Option>
                        {disks.map((d) => (
                            <Select.Option key={d.id} value={String(d.id)}>
                                {d.name}
                            </Select.Option>
                        ))}
                    </Select>
                </label>
                <label className="min-w-40 flex-1 text-sm">
                    Ổ đích
                    <Select value={target} onChange={(value: string) => setTarget(value)} style={{ minWidth: 160 }}>
                        <Select.Option value="">Chọn ổ đích</Select.Option>
                        {disks.map((d) => (
                            <Select.Option key={d.id} value={String(d.id)}>
                                {d.name}
                            </Select.Option>
                        ))}
                    </Select>
                </label>
                <Button type="primary" htmlType="submit" disabled={busy || !source || !target}>
                    Bắt đầu di chuyển
                </Button>
            </form>

            {migrations.length === 0 ? (
                <p className="text-sm text-gray-500">Chưa có tác vụ di chuyển nào.</p>
            ) : (
                <ul className="space-y-2">
                    {migrations.map((m) => {
                        const percent = migrationPercent(m);
                        return (
                            <li key={m.id} className="rounded-lg border border-gray-200 bg-white p-3">
                                <div className="flex items-center justify-between gap-2 text-sm">
                                    <span className="font-medium">
                                        #{m.id}: {diskName(m.source_disk_id)} → {diskName(m.target_disk_id)}
                                    </span>
                                    <span>{STATUS_LABELS[m.status] ?? m.status}</span>
                                </div>
                                <div
                                    role="progressbar"
                                    aria-valuemin={0}
                                    aria-valuemax={100}
                                    aria-valuenow={percent}
                                    aria-label={`Tiến trình tác vụ #${m.id}`}
                                    className="mt-2 h-2 overflow-hidden rounded bg-gray-200"
                                >
                                    <div className="h-full bg-blue-600" style={{ width: `${percent}%` }} />
                                </div>
                                <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-xs text-gray-600">
                                    <span>
                                        {percent}% · Đã chuyển {m.moved_files}/{m.total_files} · Lỗi {m.failed_files} ·{' '}
                                        {convertBytes(m.bytes_moved)}
                                    </span>
                                    {isActiveMigration(m) && (
                                        <Button danger onClick={() => void cancel(m)}>
                                            Hủy
                                        </Button>
                                    )}
                                </div>
                            </li>
                        );
                    })}
                </ul>
            )}
        </section>
    );
}
