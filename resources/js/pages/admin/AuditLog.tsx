import { Button } from 'antd';
import { useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { formatTime } from '../../components/AreaListing';
import Spinner from '../../components/Spinner';
import { apiPost } from '../../lib/api';

export interface AuditEntry {
    id: number;
    action: string;
    subject_type: 'file' | 'folder' | null;
    subject_model: string | null;
    subject_id: number | null;
    causer: { id: number; name: string | null; username: string | null } | null;
    properties: unknown;
    created_at: string;
}

interface AuditPage {
    activities: AuditEntry[];
    page: number;
    per_page: number;
    has_more: boolean;
}

interface UserOption {
    id: number;
    name: string;
    username: string;
}

/** Tên tiếng Việt của các hành động đang được ghi vào nhật ký. */
export const ACTION_LABELS: Record<string, string> = {
    created: 'Tạo mới',
    renamed: 'Đổi tên',
    moved: 'Di chuyển',
    deleted: 'Xóa',
    restored: 'Khôi phục',
    updated: 'Ghi đè nội dung',
    shared: 'Chia sẻ',
    share_revoked: 'Thu hồi chia sẻ',
    downloaded: 'Tải xuống',
    role_changed: 'Đổi vai trò',
    user_locked: 'Khóa tài khoản',
    user_unlocked: 'Mở khóa tài khoản',
    suspicious_login: 'Đăng nhập đáng ngờ',
    login_attempts_viewed: 'Xem lượt đăng nhập',
    disk_low_space: 'Ổ đĩa sắp đầy',
    disk_indexed: 'Index ổ đĩa',
    disk_migration_failed: 'Chuyển ổ đĩa lỗi',
};

/** Đối tượng của một dòng nhật ký, dạng dễ đọc. */
export function subjectLabel(entry: AuditEntry): string {
    if (entry.subject_id === null) return '—';
    if (entry.subject_type === 'file') return `Tệp #${entry.subject_id}`;
    if (entry.subject_type === 'folder') return `Thư mục #${entry.subject_id}`;
    const model = entry.subject_model?.split('\\').pop() ?? '';
    if (model === 'User') return `Người dùng #${entry.subject_id}`;
    if (model === 'StorageDisk') return `Ổ đĩa #${entry.subject_id}`;
    return `${model} #${entry.subject_id}`;
}

function propertiesText(value: unknown): string {
    if (value === null || value === undefined) return '';
    if (Array.isArray(value) && value.length === 0) return '';
    if (typeof value === 'object' && Object.keys(value as object).length === 0) return '';
    return JSON.stringify(value);
}

/** Ngày `YYYY-MM-DD` từ ô chọn ngày thành RFC 3339 theo giờ máy; `end` lấy hết ngày đó. */
function dayBound(day: string, end: boolean): string | undefined {
    if (!day) return undefined;
    const date = new Date(`${day}T${end ? '23:59:59' : '00:00:00'}`);
    return Number.isNaN(date.getTime()) ? undefined : date.toISOString();
}

/** Nhật ký kiểm toán toàn hệ thống: ai làm gì, lúc nào (chỉ admin). */
export default function AuditLog() {
    const [users, setUsers] = useState<UserOption[]>([]);
    const [actorId, setActorId] = useState('');
    const [action, setAction] = useState('');
    const [subjectType, setSubjectType] = useState('');
    const [from, setFrom] = useState('');
    const [to, setTo] = useState('');
    const [page, setPage] = useState(1);
    const [result, setResult] = useState<AuditPage | null>(null);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');

    useEffect(() => {
        void apiPost<{ users: UserOption[] }>('/api/v1/admin/list-user', { get_all: true })
            .then((res) => {
                if (res.success) setUsers(res.data?.users ?? []);
            })
            .catch(() => undefined);
    }, []);

    useEffect(() => {
        setPage(1);
    }, [actorId, action, subjectType, from, to]);

    useEffect(() => {
        let cancelled = false;
        setLoading(true);
        setError('');
        const body: Record<string, unknown> = { page, per_page: 50 };
        if (actorId) body.actor_id = Number(actorId);
        if (action) body.action = action;
        if (subjectType) body.subject_type = subjectType;
        const fromBound = dayBound(from, false);
        const toBound = dayBound(to, true);
        if (fromBound) body.from = fromBound;
        if (toBound) body.to = toBound;
        apiPost<AuditPage>('/api/v1/admin/audit-log', body)
            .then((res) => {
                if (cancelled) return;
                if (res.success && res.data) {
                    setResult(res.data);
                } else {
                    setResult(null);
                    setError(res.message ?? 'Không tải được nhật ký.');
                }
            })
            .catch((err: unknown) => {
                if (!cancelled) setError(err instanceof Error ? err.message : 'Không tải được nhật ký.');
            })
            .finally(() => {
                if (!cancelled) setLoading(false);
            });
        return () => {
            cancelled = true;
        };
    }, [actorId, action, subjectType, from, to, page]);

    const entries = result?.activities ?? [];

    return (
        <AdminShell title="Nhật ký kiểm toán" description="Mọi thao tác được ghi lại, mới nhất trước.">
            <div className="toolbar">
                <select
                    aria-label="Người thực hiện"
                    value={actorId}
                    onChange={(e) => setActorId(e.target.value)}
                    className="soft-input"
                >
                    <option value="">Mọi người</option>
                    {users.map((u) => (
                        <option key={u.id} value={u.id}>
                            {u.name} ({u.username})
                        </option>
                    ))}
                </select>
                <select
                    aria-label="Hành động"
                    value={action}
                    onChange={(e) => setAction(e.target.value)}
                    className="soft-input"
                >
                    <option value="">Mọi hành động</option>
                    {Object.entries(ACTION_LABELS).map(([key, label]) => (
                        <option key={key} value={key}>
                            {label}
                        </option>
                    ))}
                </select>
                <select
                    aria-label="Loại đối tượng"
                    value={subjectType}
                    onChange={(e) => setSubjectType(e.target.value)}
                    className="soft-input"
                >
                    <option value="">Mọi đối tượng</option>
                    <option value="file">Tệp</option>
                    <option value="folder">Thư mục</option>
                </select>
                <input
                    type="date"
                    aria-label="Từ ngày"
                    value={from}
                    onChange={(e) => setFrom(e.target.value)}
                    className="soft-input"
                />
                <input
                    type="date"
                    aria-label="Đến ngày"
                    value={to}
                    onChange={(e) => setTo(e.target.value)}
                    className="soft-input"
                />
            </div>
            {error && (
                <p role="alert" className="notice" data-tone="danger">
                    {error}
                </p>
            )}
            {loading ? (
                <Spinner />
            ) : (
                <div className="table-shell">
                    <table className="data-table">
                        <thead>
                            <tr>
                                <th>Lúc</th>
                                <th>Người thực hiện</th>
                                <th>Hành động</th>
                                <th>Đối tượng</th>
                                <th>Chi tiết</th>
                            </tr>
                        </thead>
                        <tbody>
                            {entries.map((entry) => (
                                <tr key={entry.id}>
                                    <td>{formatTime(entry.created_at)}</td>
                                    <td>
                                        {entry.causer
                                            ? `${entry.causer.name ?? ''} (${entry.causer.username ?? entry.causer.id})`
                                            : 'Hệ thống'}
                                    </td>
                                    <td>{ACTION_LABELS[entry.action] ?? entry.action}</td>
                                    <td>{subjectLabel(entry)}</td>
                                    <td className="text-xs break-all">{propertiesText(entry.properties)}</td>
                                </tr>
                            ))}
                            {entries.length === 0 && (
                                <tr>
                                    <td colSpan={5}>Không có dòng nhật ký nào.</td>
                                </tr>
                            )}
                        </tbody>
                    </table>
                </div>
            )}
            <div className="toolbar">
                <Button disabled={page <= 1 || loading} onClick={() => setPage((p) => p - 1)}>
                    Trang trước
                </Button>
                <span className="text-sm">Trang {page}</span>
                <Button disabled={!result?.has_more || loading} onClick={() => setPage((p) => p + 1)}>
                    Trang sau
                </Button>
            </div>
        </AdminShell>
    );
}
