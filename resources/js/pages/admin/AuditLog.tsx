import { Alert, Button, Input, Select, Table } from 'antd';
import { useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { formatTime } from '../../components/AreaListing';
import { apiPost } from '../../lib/api';

export interface AuditEntry {
    id: number;
    action: string;
    subject_type: 'file' | 'folder' | null;
    subject_model: string | null;
    subject_id: number | null;
    causer: { id: number; name: string | null; username: string | null } | null;
    properties: unknown;
    /** Chỉ có ở các thay đổi về quyền. */
    ip?: string | null;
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
    access_restricted: 'Đổi giới hạn truy cập',
    downloaded: 'Tải xuống',
    role_changed: 'Đổi vai trò',
    account_created: 'Tạo tài khoản',
    account_updated: 'Sửa tài khoản',
    drive_created: 'Tạo drive',
    drive_member_added: 'Thêm thành viên drive',
    drive_member_role_changed: 'Đổi vai trò trong drive',
    drive_member_removed: 'Gỡ thành viên drive',
    user_locked: 'Khóa tài khoản',
    user_unlocked: 'Mở khóa tài khoản',
    role_created: 'Tạo vai trò',
    role_renamed: 'Đổi tên vai trò',
    role_permissions_synced: 'Gán quyền cho vai trò',
    role_deleted: 'Xóa vai trò',
    user_access_changed: 'Đổi vai trò/quyền hệ thống của người dùng',
    user_access_expired: 'Vai trò/quyền hệ thống hết hạn',
    permission_created: 'Tạo quyền',
    permission_renamed: 'Đổi tên quyền',
    permission_deleted: 'Xóa quyền',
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
    if (model === 'Role') return `Vai trò #${entry.subject_id}`;
    if (model === 'Permission') return `Quyền #${entry.subject_id}`;
    return `${model} #${entry.subject_id}`;
}

function valueText(value: unknown): string {
    if (value === null || value === undefined) return '—';
    if (typeof value === 'boolean') return value ? 'có' : 'không';
    if (Array.isArray(value)) return value.length === 0 ? '—' : value.map(valueText).join(', ');
    if (typeof value !== 'object') return typeof value === 'string' ? value : JSON.stringify(value);
    const parts = Object.entries(value).map(([key, part]) => `${PROPERTY_LABELS[key] ?? key}: ${valueText(part)}`);
    return parts.length === 0 ? '—' : parts.join('; ');
}

const PROPERTY_LABELS: Record<string, string> = {
    roles: 'vai trò',
    permissions: 'quyền',
    expires_at: 'hạn',
};

/** Chi tiết một dòng; thay đổi có `old`/`new` thì hiện dạng "trước → sau". */
export function propertiesText(value: unknown): string {
    if (value === null || value === undefined) return '';
    if (typeof value === 'object' && Object.keys(value).length === 0) return '';
    if (typeof value !== 'object' || Array.isArray(value) || !('old' in value && 'new' in value)) {
        return JSON.stringify(value);
    }
    const { old, new: next, user_id, user_name, ...rest } = value as Record<string, unknown>;
    const who = user_name ? `${valueText(user_name)}: ` : user_id ? `Người dùng #${valueText(user_id)}: ` : '';
    const kept = Object.fromEntries(Object.entries(rest).filter(([, part]) => part !== null));
    const more = Object.keys(kept).length > 0 ? ` (${valueText(kept)})` : '';
    return `${who}${valueText(old)} → ${valueText(next)}${more}`;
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
                <Select
                    aria-label="Người thực hiện"
                    value={actorId}
                    onChange={setActorId}
                    style={{ minWidth: 180 }}
                    options={[
                        { value: '', label: 'Mọi người' },
                        ...users.map((u) => ({ value: String(u.id), label: `${u.name} (${u.username})` })),
                    ]}
                />
                <Select
                    aria-label="Hành động"
                    value={action}
                    onChange={setAction}
                    style={{ minWidth: 180 }}
                    options={[
                        { value: '', label: 'Mọi hành động' },
                        ...Object.entries(ACTION_LABELS).map(([value, label]) => ({ value, label })),
                    ]}
                />
                <Select
                    aria-label="Loại đối tượng"
                    value={subjectType}
                    onChange={setSubjectType}
                    style={{ minWidth: 160 }}
                    options={[
                        { value: '', label: 'Mọi đối tượng' },
                        { value: 'file', label: 'Tệp' },
                        { value: 'folder', label: 'Thư mục' },
                    ]}
                />
                <Input
                    type="date"
                    aria-label="Từ ngày"
                    value={from}
                    onChange={(e) => setFrom(e.target.value)}
                    style={{ width: 160 }}
                />
                <Input
                    type="date"
                    aria-label="Đến ngày"
                    value={to}
                    onChange={(e) => setTo(e.target.value)}
                    style={{ width: 160 }}
                />
            </div>
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            {!error && (
                <Table<AuditEntry>
                    rowKey="id"
                    dataSource={entries}
                    loading={loading}
                    pagination={false}
                    scroll={{ x: 'max-content' }}
                    locale={{ emptyText: 'Không có dòng nhật ký nào.' }}
                    columns={[
                        {
                            title: 'Lúc',
                            dataIndex: 'created_at',
                            key: 'time',
                            render: (value: string) => formatTime(value),
                        },
                        {
                            title: 'Người thực hiện',
                            key: 'actor',
                            render: (_, entry) =>
                                entry.causer
                                    ? `${entry.causer.name ?? ''} (${entry.causer.username ?? entry.causer.id})`
                                    : 'Hệ thống',
                        },
                        {
                            title: 'Hành động',
                            key: 'action',
                            render: (_, entry) => ACTION_LABELS[entry.action] ?? entry.action,
                        },
                        { title: 'Đối tượng', key: 'subject', render: (_, entry) => subjectLabel(entry) },
                        { title: 'Chi tiết', key: 'details', render: (_, entry) => propertiesText(entry.properties) },
                        { title: 'Địa chỉ IP', key: 'ip', render: (_, entry) => entry.ip ?? '—' },
                    ]}
                />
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
