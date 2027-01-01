import { Alert, Button, Input, InputNumber, Modal, Popconfirm, Select, Space, Table } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import Spinner from '../../components/Spinner';
import { useAccess } from '../../lib/access';
import { apiPost, convertBytes } from '../../lib/api';

interface Drive {
    id: number;
    name: string;
    root_folder_id: number;
    used_bytes: number;
    quota_bytes: number;
    file_count: number;
}

interface Person {
    id: number;
    name: string;
    username: string;
}

type DriveRole = 'admin' | 'editor' | 'viewer';

interface Members {
    admin: Person[];
    editors: Person[];
    viewers: Person[];
}

const GIB = 1024 ** 3;

const ROLE_OPTIONS: { value: DriveRole; label: string }[] = [
    { value: 'admin', label: 'Quản trị drive' },
    { value: 'editor', label: 'Chỉnh sửa' },
    { value: 'viewer', label: 'Chỉ xem' },
];

/** Thành viên theo thứ tự quyền, mỗi người kèm vai trò của họ trong drive. */
export function memberRows(members: Members): (Person & { role: DriveRole })[] {
    return [
        ...members.admin.map((p) => ({ ...p, role: 'admin' as const })),
        ...members.editors.map((p) => ({ ...p, role: 'editor' as const })),
        ...members.viewers.map((p) => ({ ...p, role: 'viewer' as const })),
    ];
}

/** Drive dùng chung: tạo drive, đặt hạn mức, quản lý thành viên (cần quyền `drives.manage` để sửa). */
export default function SharedDrives() {
    const canManage = useAccess().can('drives.manage');
    const [drives, setDrives] = useState<Drive[]>([]);
    const [loading, setLoading] = useState(true);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');
    const [newName, setNewName] = useState('');
    const [creating, setCreating] = useState(false);

    const [quotaDrive, setQuotaDrive] = useState<Drive | null>(null);
    const [quotaGib, setQuotaGib] = useState<number | null>(null);
    const [quotaError, setQuotaError] = useState('');

    const [membersDrive, setMembersDrive] = useState<Drive | null>(null);
    const [members, setMembers] = useState<Members | null>(null);
    const [people, setPeople] = useState<Person[]>([]);
    const [addUserId, setAddUserId] = useState<number | null>(null);
    const [addRole, setAddRole] = useState<DriveRole>('viewer');
    const [memberError, setMemberError] = useState('');

    const loadDrives = useCallback(async () => {
        setLoading(true);
        try {
            const res = await apiPost<{ shared_drives: Drive[] }>('/api/v1/admin/shared-drives/list');
            if (res.success) {
                setDrives(res.data?.shared_drives ?? []);
            } else {
                setError(res.message ?? 'Không tải được danh sách drive.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được danh sách drive.');
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void loadDrives();
    }, [loadDrives]);

    async function createDrive() {
        const name = newName.trim();
        if (!name) return;
        setNotice('');
        setError('');
        setCreating(true);
        try {
            const res = await apiPost('/api/v1/admin/shared-drives/create', { name });
            if (res.success) {
                setNewName('');
                setNotice(`Đã tạo drive "${name}".`);
                await loadDrives();
            } else {
                setError(res.message ?? 'Không tạo được drive.');
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tạo được drive.');
        } finally {
            setCreating(false);
        }
    }

    function openQuota(drive: Drive) {
        setQuotaDrive(drive);
        setQuotaGib(Math.round((drive.quota_bytes / GIB) * 100) / 100);
        setQuotaError('');
    }

    async function saveQuota() {
        if (!quotaDrive || quotaGib === null) return;
        setQuotaError('');
        try {
            const res = await apiPost('/api/v1/admin/shared-drives/quota/set', {
                drive_id: quotaDrive.id,
                quota_bytes: Math.round(quotaGib * GIB),
            });
            if (res.success) {
                setQuotaDrive(null);
                setNotice('Đã cập nhật hạn mức drive.');
                await loadDrives();
            } else {
                setQuotaError(res.message ?? 'Không lưu được hạn mức.');
            }
        } catch (err) {
            setQuotaError(err instanceof Error ? err.message : 'Không lưu được hạn mức.');
        }
    }

    async function loadMembers(drive: Drive) {
        const res = await apiPost<Members>('/api/v1/admin/shared-drives/members', { drive_id: drive.id });
        if (res.success && res.data) {
            setMembers(res.data);
        } else {
            setMemberError(res.message ?? 'Không tải được thành viên.');
        }
    }

    async function openMembers(drive: Drive) {
        setMembersDrive(drive);
        setMembers(null);
        setMemberError('');
        setAddUserId(null);
        setAddRole('viewer');
        try {
            await loadMembers(drive);
            if (canManage && people.length === 0) {
                const res = await apiPost<{ users: Person[] }>('/api/v1/admin/list-user', { get_all: true });
                if (res.success) setPeople(res.data?.users ?? []);
            }
        } catch (err) {
            setMemberError(err instanceof Error ? err.message : 'Không tải được thành viên.');
        }
    }

    async function changeMember(path: string, body: Record<string, unknown>, fallback: string) {
        if (!membersDrive) return;
        setMemberError('');
        try {
            const res = await apiPost(path, { drive_id: membersDrive.id, ...body });
            if (res.success) {
                await loadMembers(membersDrive);
            } else {
                setMemberError(res.message ?? fallback);
            }
        } catch (err) {
            setMemberError(err instanceof Error ? err.message : fallback);
        }
    }

    async function addMember() {
        if (addUserId === null) return;
        await changeMember(
            '/api/v1/admin/shared-drives/add-member',
            { user_id: addUserId, role: addRole },
            'Không thêm được thành viên.',
        );
        setAddUserId(null);
    }

    const rows = members ? memberRows(members) : [];
    const memberIds = new Set(rows.map((r) => r.id));

    return (
        <AdminShell title="Drive dùng chung" description="Drive của nhóm: thành viên và hạn mức dung lượng riêng.">
            <div className="toolbar">
                {canManage && (
                    <>
                        <Input
                            aria-label="Tên drive mới"
                            placeholder="Tên drive mới…"
                            value={newName}
                            onChange={(e) => setNewName(e.target.value)}
                            onPressEnter={() => void createDrive()}
                            style={{ maxWidth: 280 }}
                        />
                        <Button
                            type="primary"
                            loading={creating}
                            disabled={!newName.trim()}
                            onClick={() => void createDrive()}
                        >
                            Tạo drive
                        </Button>
                    </>
                )}
                {notice && (
                    <span role="status" className="notice" data-tone="success">
                        {notice}
                    </span>
                )}
            </div>
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            <Table<Drive>
                rowKey="id"
                loading={loading}
                dataSource={drives}
                pagination={false}
                scroll={{ x: 'max-content' }}
                locale={{ emptyText: 'Chưa có drive dùng chung nào.' }}
                columns={[
                    { title: 'Tên', dataIndex: 'name', key: 'name' },
                    {
                        title: 'Đã dùng',
                        dataIndex: 'used_bytes',
                        key: 'used',
                        render: (value: number) => convertBytes(value),
                    },
                    {
                        title: 'Hạn mức',
                        dataIndex: 'quota_bytes',
                        key: 'quota',
                        render: (value: number) => convertBytes(value),
                    },
                    { title: 'Số tệp', dataIndex: 'file_count', key: 'files' },
                    {
                        title: 'Thao tác',
                        key: 'actions',
                        render: (_, drive) => (
                            <Space size="small">
                                <Button size="small" onClick={() => void openMembers(drive)}>
                                    Thành viên
                                </Button>
                                {canManage && (
                                    <Button size="small" onClick={() => openQuota(drive)}>
                                        Hạn mức
                                    </Button>
                                )}
                            </Space>
                        ),
                    },
                ]}
            />

            <Modal
                open={quotaDrive !== null}
                title={quotaDrive ? `Hạn mức của "${quotaDrive.name}"` : 'Hạn mức'}
                okText="Lưu hạn mức"
                cancelText="Hủy"
                okButtonProps={{ disabled: quotaGib === null }}
                onOk={() => void saveQuota()}
                onCancel={() => setQuotaDrive(null)}
                destroyOnHidden
            >
                {quotaError && <Alert type="error" showIcon title={quotaError} className="mb-3" />}
                <label className="text-sm" htmlFor="drive-quota-gib">
                    Hạn mức (GiB)
                </label>
                <InputNumber
                    id="drive-quota-gib"
                    min={0}
                    value={quotaGib}
                    onChange={(value) => setQuotaGib(value)}
                    style={{ width: '100%' }}
                />
            </Modal>

            <Modal
                open={membersDrive !== null}
                title={membersDrive ? `Thành viên của "${membersDrive.name}"` : 'Thành viên'}
                footer={null}
                onCancel={() => setMembersDrive(null)}
                destroyOnHidden
                width={640}
            >
                {memberError && <Alert type="error" showIcon title={memberError} className="mb-3" />}
                {members === null ? (
                    !memberError && <Spinner />
                ) : (
                    <div className="stack">
                        <ul className="divide-y divide-gray-200">
                            {rows.map((m) => (
                                <li key={m.id} className="flex items-center justify-between gap-2 py-2 text-sm">
                                    <span>
                                        {m.name} ({m.username})
                                    </span>
                                    <Space size="small">
                                        <Select<DriveRole>
                                            size="small"
                                            aria-label={`Vai trò của ${m.username}`}
                                            value={m.role}
                                            options={ROLE_OPTIONS}
                                            disabled={!canManage}
                                            style={{ minWidth: 140 }}
                                            onChange={(role) =>
                                                void changeMember(
                                                    '/api/v1/admin/shared-drives/change-role',
                                                    { user_id: m.id, role },
                                                    'Không đổi được vai trò.',
                                                )
                                            }
                                        />
                                        {canManage && (
                                            <Popconfirm
                                                title={`Gỡ ${m.username} khỏi drive? Tệp của drive vẫn giữ nguyên.`}
                                                okText="Gỡ"
                                                cancelText="Hủy"
                                                okButtonProps={{ danger: true }}
                                                onConfirm={() =>
                                                    void changeMember(
                                                        '/api/v1/admin/shared-drives/remove-member',
                                                        { user_id: m.id },
                                                        'Không gỡ được thành viên.',
                                                    )
                                                }
                                            >
                                                <Button size="small" danger>
                                                    Gỡ
                                                </Button>
                                            </Popconfirm>
                                        )}
                                    </Space>
                                </li>
                            ))}
                            {rows.length === 0 && <li className="py-2 text-sm">Chưa có thành viên.</li>}
                        </ul>
                        {canManage && (
                            <Space size="small" wrap>
                                <Select<number>
                                    showSearch
                                    aria-label="Người dùng cần thêm"
                                    placeholder="Chọn người dùng…"
                                    value={addUserId ?? undefined}
                                    onChange={(value) => setAddUserId(value)}
                                    optionFilterProp="label"
                                    style={{ minWidth: 240 }}
                                    options={people
                                        .filter((p) => !memberIds.has(p.id))
                                        .map((p) => ({ value: p.id, label: `${p.name} (${p.username})` }))}
                                />
                                <Select<DriveRole>
                                    aria-label="Vai trò khi thêm"
                                    value={addRole}
                                    options={ROLE_OPTIONS}
                                    onChange={(role) => setAddRole(role)}
                                    style={{ minWidth: 140 }}
                                />
                                <Button type="primary" disabled={addUserId === null} onClick={() => void addMember()}>
                                    Thêm
                                </Button>
                            </Space>
                        )}
                    </div>
                )}
            </Modal>
        </AdminShell>
    );
}
