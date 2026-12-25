import { Button, Card, Checkbox, Input, Select } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import type { FormEvent } from 'react';
import { apiPost } from '../../lib/api';
import type { DiskIndex, StorageDisk, User } from '../../types/models';
import { ROLE_LABEL, pageItems } from './DiskFolders';
import type { FolderRole } from './DiskFolders';

interface Browse {
    path: string;
    directories: string[];
    files: number;
}

export const INDEX_POLL_MS = 3000;

const STATUS_LABEL: Record<string, string> = {
    queued: 'Đang chờ',
    running: 'Đang chạy',
    completed: 'Hoàn tất',
    failed: 'Thất bại',
    cancelled: 'Đã hủy',
};

const inputCls = 'rounded-md border border-gray-300 px-2 py-1 text-sm';

function isActive(run: DiskIndex): boolean {
    return run.status === 'queued' || run.status === 'running';
}

function nameOf(path: string): string {
    return path.split('/').pop() ?? path;
}

function messageOf(err: unknown, fallback: string): string {
    return err instanceof Error ? err.message : fallback;
}

/** Dang ky thu muc, tep da co san tren o dia vao LaraNAS va gan cho mot nguoi dung. */
export default function DiskIndexes({ disk }: { disk: StorageDisk }) {
    const [browse, setBrowse] = useState<Browse | null>(null);
    const [users, setUsers] = useState<User[]>([]);
    const [runs, setRuns] = useState<DiskIndex[]>([]);
    const [userId, setUserId] = useState('');
    const [role, setRole] = useState<FolderRole>('admin');
    const [name, setName] = useState('');
    const [reassign, setReassign] = useState(false);
    const [loading, setLoading] = useState(false);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');

    const open = useCallback(
        async (path: string) => {
            setLoading(true);
            setError('');
            try {
                const res = await apiPost<Browse>('/api/v1/admin/disks/browse', { disk_id: disk.id, path });
                if (res.success && res.data) setBrowse(res.data);
                else setError(res.message ?? 'Không đọc được ổ đĩa.');
            } catch (err) {
                setError(messageOf(err, 'Không đọc được ổ đĩa.'));
            } finally {
                setLoading(false);
            }
        },
        [disk.id],
    );

    const refresh = useCallback(async () => {
        try {
            const res = await apiPost<{ indexes: DiskIndex[] }>('/api/v1/admin/disks/indexes', { disk_id: disk.id });
            if (res.success) setRuns(res.data?.indexes ?? []);
            else setError(res.message ?? 'Không tải được các lượt index.');
        } catch (err) {
            setError(messageOf(err, 'Không tải được các lượt index.'));
        }
    }, [disk.id]);

    useEffect(() => {
        void open('');
        void refresh();
        void (async () => {
            try {
                const res = await apiPost<{ users: unknown }>('/api/v1/admin/list-user', { get_all: true });
                setUsers(pageItems(res.data?.users));
            } catch {
                setUsers([]);
            }
        })();
    }, [open, refresh]);

    const active = runs.some(isActive);

    useEffect(() => {
        if (!active) return;
        const timer = setInterval(() => void refresh(), INDEX_POLL_MS);
        return () => clearInterval(timer);
    }, [active, refresh]);

    async function start(event: FormEvent) {
        event.preventDefault();
        if (!browse || !userId) return;
        setBusy(true);
        setError('');
        try {
            const res = await apiPost('/api/v1/admin/disks/indexes/create', {
                disk_id: disk.id,
                path: browse.path,
                user_id: Number(userId),
                role,
                name: name.trim(),
                reassign,
            });
            if (res.success) setName('');
            else setError(res.message ?? 'Không bắt đầu được lượt index.');
            await refresh();
        } catch (err) {
            setError(messageOf(err, 'Không bắt đầu được lượt index.'));
        } finally {
            setBusy(false);
        }
    }

    async function cancel(run: DiskIndex) {
        setError('');
        try {
            const res = await apiPost('/api/v1/admin/disks/indexes/cancel', { index_id: run.id });
            if (!res.success) setError(res.message ?? 'Không hủy được lượt index.');
            await refresh();
        } catch (err) {
            setError(messageOf(err, 'Không hủy được lượt index.'));
        }
    }

    const segments = browse?.path ? browse.path.split('/') : [];
    const isEmpty = browse !== null && browse.directories.length === 0 && browse.files === 0;

    return (
        <section aria-label={`Index dữ liệu trên ổ ${disk.name}`} className="disk-subpanel">
            <Card size="small" title="Index dữ liệu có sẵn và gán cho người dùng">
                <p className="mb-2 text-xs text-gray-600">
                    Tệp được giữ nguyên chỗ trên ổ, không sao chép.{' '}
                    {disk.read_only
                        ? 'Ổ đang chỉ đọc nên tệp gốc không bị sửa hay xóa từ LaraNAS.'
                        : 'Xóa vĩnh viễn hoặc ghi đè tệp trong LaraNAS sẽ xóa hoặc đổi tệp gốc trên ổ; đặt ổ thành chỉ đọc nếu chỉ muốn xem.'}
                </p>
                {error && (
                    <p role="alert" className="mb-2 text-xs text-red-700">
                        {error}
                    </p>
                )}
                <nav aria-label="Đường dẫn trên ổ" className="mb-1 flex flex-wrap items-center gap-1 text-xs">
                    <Button type="link" onClick={() => void open('')}>
                        {disk.name}
                    </Button>
                    {segments.map((segment, i) => {
                        const path = segments.slice(0, i + 1).join('/');
                        return (
                            <span key={path}>
                                /{' '}
                                <Button type="link" onClick={() => void open(path)}>
                                    {segment}
                                </Button>
                            </span>
                        );
                    })}
                </nav>
                <div
                    className="mb-3 max-h-48 overflow-auto rounded border border-gray-200 bg-white p-2"
                    aria-busy={loading}
                >
                    {loading && <p className="text-xs text-gray-500">Đang đọc ổ đĩa…</p>}
                    {!loading && isEmpty && <p className="text-xs text-gray-500">Thư mục trống.</p>}
                    {!loading && browse && (
                        <ul className="space-y-1">
                            {browse.directories.map((path) => (
                                <li key={path}>
                                    <Button type="link" onClick={() => void open(path)}>
                                        📁 {nameOf(path)}
                                    </Button>
                                </li>
                            ))}
                            {browse.files > 0 && (
                                <li className="text-xs text-gray-500">
                                    {browse.files} tệp nằm trực tiếp trong thư mục này
                                </li>
                            )}
                        </ul>
                    )}
                </div>
                <form onSubmit={start} className="space-y-2">
                    <p className="text-xs">
                        Sẽ index: <strong>{browse?.path || 'toàn bộ ổ đĩa'}</strong> (gồm mọi thư mục con)
                    </p>
                    <div className="flex flex-wrap gap-2">
                        <Select
                            aria-label="Người dùng nhận dữ liệu"
                            value={userId}
                            onChange={(value: string) => setUserId(value)}
                            style={{ minWidth: 160 }}
                        >
                            <Select.Option value="">Chọn người dùng</Select.Option>
                            {users.map((u) => (
                                <Select.Option key={u.id} value={String(u.id)}>
                                    {u.name} ({u.username})
                                </Select.Option>
                            ))}
                        </Select>
                        <Select
                            aria-label="Vai trò trên thư mục"
                            value={role}
                            onChange={(value: string) => setRole(value as FolderRole)}
                            style={{ minWidth: 160 }}
                        >
                            {(Object.keys(ROLE_LABEL) as FolderRole[]).map((r) => (
                                <Select.Option key={r} value={r}>
                                    {ROLE_LABEL[r]}
                                </Select.Option>
                            ))}
                        </Select>
                        <Input
                            value={name}
                            onChange={(e) => setName(e.target.value)}
                            placeholder={browse?.path ? nameOf(browse.path) : disk.name}
                            aria-label="Tên thư mục trong LaraNAS"
                            className={`${inputCls} flex-1`}
                        />
                    </div>
                    <Checkbox checked={reassign} onChange={(e) => setReassign(e.target.checked)}>
                        Chuyển cả tệp đã index trước đó trong thư mục này sang người dùng đã chọn
                    </Checkbox>
                    <Button
                        type="primary"
                        htmlType="submit"
                        disabled={busy || loading || active || !userId || !browse || isEmpty}
                    >
                        Bắt đầu index
                    </Button>
                </form>
                {runs.length > 0 && (
                    <ul aria-label="Các lượt index" className="mt-3 space-y-2">
                        {runs.map((run) => (
                            <li key={run.id} className="rounded border border-gray-200 bg-white p-2 text-xs">
                                <div className="flex items-center justify-between gap-2">
                                    <span className="font-medium">
                                        {run.path || 'Toàn bộ ổ đĩa'} → {run.user?.name ?? 'người dùng đã xóa'}
                                        {run.folder && ` (thư mục “${run.folder.name}”)`}
                                    </span>
                                    <span>{STATUS_LABEL[run.status] ?? run.status}</span>
                                </div>
                                <div className="flex items-center justify-between gap-2 text-gray-600">
                                    <span>
                                        {run.status === 'running' && run.total_files === 0
                                            ? 'Đang quét thư mục…'
                                            : `${run.total_files} tệp · Mới ${run.indexed_files} · Đã có ${run.known_files} · Đổi chủ ${run.reassigned_files} · Lỗi ${run.failed_files}`}
                                    </span>
                                    {isActive(run) && (
                                        <Button type="link" danger onClick={() => void cancel(run)}>
                                            Hủy
                                        </Button>
                                    )}
                                </div>
                                {run.error && <p className="text-red-700">{run.error}</p>}
                            </li>
                        ))}
                    </ul>
                )}
            </Card>
        </section>
    );
}
